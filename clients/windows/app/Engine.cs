// bin\freefall-windows.exe engine: its process, one JSON object per line each
// way (APP.md), and starting it again when it stops.

using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Threading;
using System.Windows.Threading;

namespace Freefall.App
{
    enum EngineState
    {
        /// <summary>Not started yet, or quitting.</summary>
        Off,
        /// <summary>The process runs and has not said `ready`.</summary>
        Starting,
        Running,
        /// <summary>It stopped by itself; the next start is a moment away.</summary>
        Restarting,
        /// <summary>It kept stopping, or could not start. Retry is up to the user.</summary>
        Failed,
        /// <summary>The program file is not there.</summary>
        Missing
    }

    sealed class Engine : IDisposable
    {
        /// <summary>Seconds before each new start after a stop, then it gives up.</summary>
        static readonly double[] Delays = { 0.5, 1, 2, 4, 8 };
        const int HealthyAfterSeconds = 60, ReadyWithinSeconds = 45, QuitWithinMs = 3000;
        const int LineCap = 16 * 1024 * 1024;

        readonly Dispatcher ui;
        readonly DispatcherTimer retry, patience;
        readonly CappedFile errors;
        IntPtr job = IntPtr.Zero;
        Run run;
        bool quitting;
        DateTime readyAt = DateTime.MaxValue;

        public EngineState State { get; private set; }
        /// <summary>Starts since the last healthy run.</summary>
        public int Attempt { get; private set; }
        /// <summary>Why it could not start, in plain words; empty when it just stopped.</summary>
        public string Problem { get; private set; }

        /// <summary>The first line of every run: `configure`.</summary>
        public Func<Dictionary<string, object>> Hello;
        /// <summary>One event of the engine, on the UI thread.</summary>
        public event Action<Dictionary<string, object>> Message;
        public event Action StateChanged;

        public Engine(Dispatcher ui)
        {
            this.ui = ui;
            Problem = "";
            errors = new CappedFile(Path.Combine(Paths.Logs, "engine.log"), 1024 * 1024);
            retry = new DispatcherTimer(DispatcherPriority.Background, ui);
            retry.Tick += delegate { retry.Stop(); Launch(); };
            patience = new DispatcherTimer(DispatcherPriority.Background, ui);
            patience.Interval = TimeSpan.FromSeconds(ReadyWithinSeconds);
            patience.Tick += delegate
            {
                patience.Stop();
                if (State != EngineState.Starting || run == null) return;
                Log.Line("the engine did not answer in time; starting it again");
                run.Kill();
            };
        }

        // ---- the command ----

        /// <summary>FREEFALL_ENGINE (a whole command line, for tests), else bin\freefall-windows.exe engine.</summary>
        static bool Command(out string file, out string arguments)
        {
            string line = Environment.GetEnvironmentVariable("FREEFALL_ENGINE");
            if (!string.IsNullOrEmpty(line))
            {
                line = line.Trim();
                int end;
                if (line.StartsWith("\""))
                {
                    end = line.IndexOf('"', 1);
                    if (end < 0) end = line.Length;
                    file = line.Substring(1, end - 1);
                    arguments = end + 1 < line.Length ? line.Substring(end + 1).Trim() : "";
                    return true;
                }
                end = line.IndexOf(' ');
                file = end < 0 ? line : line.Substring(0, end);
                arguments = end < 0 ? "" : line.Substring(end + 1).Trim();
                return true;
            }
            file = ProgramFile;
            arguments = "engine";
            return File.Exists(file);
        }

        public static string ProgramFile { get { return Path.Combine(Path.Combine(Paths.App, "bin"), "freefall-windows.exe"); } }

        public static bool IsOverridden
        {
            get { return !string.IsNullOrEmpty(Environment.GetEnvironmentVariable("FREEFALL_ENGINE")); }
        }

        // ---- starting and stopping ----

        public void Start()
        {
            if (run != null || quitting) return;
            retry.Stop();
            Attempt = 0;
            Launch();
        }

        /// <summary>Retry, from the user: from scratch, whatever happened before.</summary>
        public void Restart()
        {
            if (quitting) return;
            retry.Stop();
            Attempt = 0;
            Run old = run;
            run = null;
            if (old != null) old.Kill();
            Launch();
        }

        void Launch()
        {
            if (quitting) return;
            string file, arguments;
            if (!Command(out file, out arguments))
            {
                Problem = "bin\\freefall-windows.exe is not next to Freefall.exe.";
                Go(EngineState.Missing);
                return;
            }
            readyAt = DateTime.MaxValue;
            Run next = new Run(this, file, arguments);
            run = next;
            Problem = "";
            Go(EngineState.Starting);
            patience.Stop();
            patience.Start();
            Dictionary<string, object> hello = Hello != null ? Hello() : null;
            if (hello != null) next.Write(Json.Write(hello)); // waits in the queue until the process is up
            ThreadPool.QueueUserWorkItem(delegate { next.Begin(); });
        }

        void Go(EngineState state)
        {
            State = state;
            Action changed = StateChanged;
            if (changed != null) changed();
        }

        /// <summary>Queues one line; false when there is no engine to take it.</summary>
        public bool Send(Dictionary<string, object> message)
        {
            return run != null && !quitting && run.Write(Json.Write(message));
        }

        /// <summary>Says quit, waits a moment, then ends it. Nothing outlives this call.</summary>
        public void Quit()
        {
            if (quitting) return;
            quitting = true;
            retry.Stop();
            patience.Stop();
            Run last = run;
            run = null;
            State = EngineState.Off;
            if (last != null) last.Quit(QuitWithinMs);
            if (job != IntPtr.Zero)
            {
                Native.CloseHandle(job);
                job = IntPtr.Zero;
            }
        }

        public void Dispose() { Quit(); }

        // ---- what a run reports, on the UI thread ----

        void Received(Run from, Dictionary<string, object> message)
        {
            if (from != run) return;
            if (State == EngineState.Starting && J.Str(message, "ev") == "ready")
            {
                patience.Stop();
                readyAt = DateTime.UtcNow;
                Go(EngineState.Running);
            }
            Action<Dictionary<string, object>> handler = Message;
            if (handler != null) handler(message);
        }

        void Ended(Run from, string problem, bool missing, int code)
        {
            if (from != run || quitting) return;
            run = null;
            patience.Stop();
            Log.Line("the engine stopped, code " + code + (problem.Length > 0 ? " (could not start)" : ""));
            Problem = problem;
            if (missing) { Go(EngineState.Missing); return; }
            if (readyAt != DateTime.MaxValue && (DateTime.UtcNow - readyAt).TotalSeconds >= HealthyAfterSeconds) Attempt = 0;
            if (Attempt >= Delays.Length) { Go(EngineState.Failed); return; }
            retry.Interval = TimeSpan.FromSeconds(Delays[Attempt]);
            Attempt++;
            retry.Start();
            Go(EngineState.Restarting);
        }

        IntPtr Job()
        {
            lock (this)
            {
                if (job == IntPtr.Zero && !quitting) job = Native.KillOnCloseJob();
                return job;
            }
        }

        /// <summary>One process and its three pipes.</summary>
        sealed class Run
        {
            readonly Engine owner;
            readonly string file, arguments;
            readonly BlockingCollection<string> outbox = new BlockingCollection<string>();
            readonly ConcurrentQueue<Dictionary<string, object>> inbox = new ConcurrentQueue<Dictionary<string, object>>();
            readonly object gate = new object();
            int draining, ignored, ended;
            Process process;
            Thread reader, writer;
            bool killed;

            public Run(Engine owner, string file, string arguments)
            {
                this.owner = owner;
                this.file = file;
                this.arguments = arguments;
            }

            // Off the UI thread: starting a program can take a while (disk, virus scan).
            public void Begin()
            {
                try
                {
                    ProcessStartInfo info = new ProcessStartInfo(file, arguments);
                    info.UseShellExecute = false;
                    info.CreateNoWindow = true;
                    info.RedirectStandardInput = info.RedirectStandardOutput = info.RedirectStandardError = true;
                    info.WorkingDirectory = Paths.App;
                    Process p = new Process();
                    p.StartInfo = info;
                    p.EnableRaisingEvents = true;
                    p.Exited += delegate { Over(p); };
                    lock (gate)
                    {
                        if (killed) return;
                        p.Start();
                        process = p;
                    }
                    IntPtr job = owner.Job();
                    if (job != IntPtr.Zero && !Native.AssignProcessToJobObject(job, p.Handle))
                        Log.Line("the engine is not in the app's job; it still stops when its input closes");
                    reader = Background("engine output", delegate { Read(p.StandardOutput.BaseStream); });
                    Background("engine errors", delegate { ReadErrors(p.StandardError.BaseStream); });
                    writer = Background("engine input", delegate { WriteAll(p.StandardInput.BaseStream); });
                }
                catch (Win32Exception e)
                {
                    Log.Error("start the engine", e);
                    bool missing = e.NativeErrorCode == 2 || e.NativeErrorCode == 3;
                    string why = missing ? "The engine's program file is not there."
                        : e.NativeErrorCode == 5 ? "Windows or a security program did not let the engine start."
                        : e.NativeErrorCode == 1260 || e.NativeErrorCode == 4551 ? "A policy on this PC blocks the engine."
                        : e.NativeErrorCode == 193 || e.NativeErrorCode == 216 ? "The engine's program file does not fit this version of Windows."
                        : "The engine could not start (Windows error " + e.NativeErrorCode + ").";
                    End(why, missing, -1);
                }
                catch (Exception e)
                {
                    Log.Error("start the engine", e);
                    End("The engine could not start.", false, -1);
                }
            }

            static Thread Background(string name, Action work)
            {
                Thread t = new Thread(delegate()
                {
                    try { work(); }
                    catch (IOException) { }                 // the pipe closed
                    catch (ObjectDisposedException) { }
                    catch (InvalidOperationException) { }
                    catch (Exception e) { Log.Error(name, e); }
                });
                t.IsBackground = true;
                t.Name = name;
                t.Start();
                return t;
            }

            void Over(Process p)
            {
                try
                {
                    Thread r = reader;
                    if (r != null) r.Join(500); // the last lines first
                    int code = -1;
                    try { code = p.ExitCode; } catch (InvalidOperationException) { }
                    End("", false, code);
                }
                catch (Exception e) { Log.Error("engine exit", e); }
            }

            void End(string problem, bool missing, int code)
            {
                if (Interlocked.Exchange(ref ended, 1) != 0) return;
                if (!outbox.IsAddingCompleted) outbox.CompleteAdding();
                owner.ui.BeginInvoke(DispatcherPriority.Background, (Action)delegate
                {
                    for (int i = 0; i < 100 && !inbox.IsEmpty; i++) Drain(); // what it said last still counts
                    owner.Ended(this, problem, missing, code);
                });
            }

            // ---- lines in ----

            void Read(Stream stream)
            {
                byte[] chunk = new byte[16 * 1024];
                MemoryStream line = new MemoryStream();
                bool skipping = false;
                int n;
                while ((n = stream.Read(chunk, 0, chunk.Length)) > 0)
                {
                    int from = 0;
                    for (int i = 0; i < n; i++)
                    {
                        if (chunk[i] != (byte)'\n') continue;
                        if (!skipping) line.Write(chunk, from, i - from);
                        if (!skipping) Take(line);
                        line.SetLength(0);
                        skipping = false;
                        from = i + 1;
                    }
                    if (from < n && !skipping) line.Write(chunk, from, n - from);
                    if (line.Length > LineCap)
                    {
                        Ignore("too long");
                        line = new MemoryStream();
                        skipping = true;
                    }
                }
            }

            void Take(MemoryStream line)
            {
                string text = Encoding.UTF8.GetString(line.GetBuffer(), 0, (int)line.Length).Trim('\r', ' ', '\t', '\uFEFF');
                if (text.Length == 0) return;
                Dictionary<string, object> message = Json.Parse(text);
                if (message == null || J.Str(message, "ev").Length == 0) { Ignore("not an event"); return; }
                inbox.Enqueue(message);
                if (Interlocked.Exchange(ref draining, 1) == 0)
                    owner.ui.BeginInvoke(DispatcherPriority.Normal, (Action)Drain);
            }

            void Ignore(string why)
            {
                int n = Interlocked.Increment(ref ignored);
                if (n <= 20) Log.Line("a line of the engine was ignored: " + why);
            }

            // On the UI thread. A flood is taken in portions, so the window stays alive.
            void Drain()
            {
                Interlocked.Exchange(ref draining, 0);
                Dictionary<string, object> message, next;
                for (int i = 0; i < 100 && inbox.TryDequeue(out message); i++)
                {
                    // Of several waiting microphone levels only the last one matters.
                    if (J.Str(message, "ev") == "level" && inbox.TryPeek(out next) && J.Str(next, "ev") == "level") continue;
                    try { owner.Received(this, message); }
                    catch (Exception e) { Log.Error("event " + Known(J.Str(message, "ev")), e); }
                }
                if (!inbox.IsEmpty && Interlocked.Exchange(ref draining, 1) == 0)
                    owner.ui.BeginInvoke(DispatcherPriority.Background, (Action)Drain);
            }

            static string Known(string ev)
            {
                foreach (char c in ev) if (!(c >= 'a' && c <= 'z' || c == '_')) return "(unknown)";
                return ev.Length < 20 ? ev : "(unknown)";
            }

            void ReadErrors(Stream stream)
            {
                byte[] chunk = new byte[4096];
                int n;
                while ((n = stream.Read(chunk, 0, chunk.Length)) > 0)
                    owner.errors.Append(Encoding.UTF8.GetString(chunk, 0, n));
            }

            // ---- lines out ----

            public bool Write(string line)
            {
                try
                {
                    if (outbox.IsAddingCompleted) return false;
                    outbox.Add(line);
                    return true;
                }
                catch (InvalidOperationException) { return false; }
            }

            void WriteAll(Stream stream)
            {
                // The base stream, with no byte order mark: the engine reads plain UTF-8 lines.
                using (stream)
                {
                    foreach (string line in outbox.GetConsumingEnumerable())
                    {
                        byte[] bytes = Encoding.UTF8.GetBytes(line + "\n");
                        stream.Write(bytes, 0, bytes.Length);
                        stream.Flush();
                    }
                }
            }

            // ---- the end ----

            public void Quit(int withinMs)
            {
                Process p;
                lock (gate)
                {
                    killed = true; // a start that has not happened yet never will
                    p = process;
                }
                if (p == null) return;
                Write(Json.Write(Json.Do("quit")));
                if (!outbox.IsAddingCompleted) outbox.CompleteAdding(); // then its input closes
                try
                {
                    if (!p.WaitForExit(withinMs))
                    {
                        Log.Line("the engine did not quit in time and was ended");
                        p.Kill();
                        p.WaitForExit(2000);
                    }
                }
                catch (InvalidOperationException) { }
                catch (Win32Exception e) { Log.Error("end the engine", e); }
            }

            public void Kill()
            {
                Process p;
                lock (gate)
                {
                    killed = true;
                    p = process;
                }
                if (p == null) { End("", false, -1); return; }
                try { p.Kill(); }
                catch (InvalidOperationException) { }
                catch (Win32Exception e) { Log.Error("end the engine", e); }
            }
        }
    }
}

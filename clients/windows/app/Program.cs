// Freefall.exe: one instance, the launcher behaviour of a copy without its
// folder, and the object that opens the windows and ties them to the engine.
//
//   Freefall.exe             the panel (or the welcome pages on the first run)
//   Freefall.exe --tray      start hidden, by the clock (open at login)
//   Freefall.exe --shots DIR [NAME]   every window as PNG, dark and light, nothing on screen (Shots.cs)
//   Freefall.exe --check FILE         the rules that need no window, checked; results into FILE (Check.cs)
//   Freefall.exe --test      windows far off every screen, no tray icon, nothing of the user's touched

using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime;
using System.Threading;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Threading;
using Microsoft.Win32;

namespace Freefall.App
{
    static class Program
    {
        const string InstanceName = "Local\\Freefall.App", ShowName = "Local\\Freefall.App.Show";
        const string InstallValue = "InstallDir";
        static readonly string[] InstallKeys = { "HKEY_CURRENT_USER\\Software\\Freefall", "HKEY_LOCAL_MACHINE\\Software\\Freefall" };

        public static string Version
        {
            get { return typeof(Program).Assembly.GetName().Version.ToString(3); }
        }

        [STAThread]
        static int Main(string[] args)
        {
            AppDomain.CurrentDomain.UnhandledException += delegate(object s, UnhandledExceptionEventArgs e)
            {
                Log.Error("a background thread", e.ExceptionObject as Exception ?? new Exception());
            };
            System.Threading.Tasks.TaskScheduler.UnobservedTaskException += delegate(object s, System.Threading.Tasks.UnobservedTaskExceptionEventArgs e)
            {
                Log.Error("a task", e.Exception);
                e.SetObserved();
            };
            try
            {
                int at = Array.IndexOf(args, "--shots");
                if (at >= 0) return Shots.Run(Value(args, at + 1), Value(args, at + 2));
                at = Array.IndexOf(args, "--check");
                if (at >= 0) return Check.Run(Value(args, at + 1));
                bool test = Array.IndexOf(args, "--test") >= 0, tray = Array.IndexOf(args, "--tray") >= 0;
                if (test) return Start(tray, true);
                int launched = Launch(args);
                if (launched >= 0) return launched;
                bool first;
                using (Mutex one = new Mutex(false, InstanceName))
                using (EventWaitHandle show = new EventWaitHandle(false, EventResetMode.AutoReset, ShowName))
                {
                    try { first = one.WaitOne(0); }
                    catch (AbandonedMutexException) { first = true; } // the last one was ended by force
                    if (!first)
                    {
                        Native.AllowSetForegroundWindow(-1); // so the running one can come to the front
                        if (!tray) show.Set();
                        return 0;
                    }
                    try { return Start(tray, false, show); }
                    finally { one.ReleaseMutex(); }
                }
            }
            catch (Exception e)
            {
                Log.Error("start", e);
                if (Array.IndexOf(args, "--test") < 0 && Array.IndexOf(args, "--shots") < 0 && Array.IndexOf(args, "--check") < 0)
                    MessageBox.Show("Freefall could not start. What went wrong is in\n" + Path.Combine(Paths.Logs, "app.log"), "Freefall",
                        MessageBoxButton.OK, MessageBoxImage.Error);
                return 1;
            }
        }

        static string Value(string[] args, int at) { return at < args.Length && !args[at].StartsWith("--") ? args[at] : ""; }

        // ---- a copy without its folder ----

        /// <summary>-1: go on here. Else the exit code: the installed Freefall was started, or the user was told what to do.</summary>
        static int Launch(string[] args)
        {
            if (Engine.IsOverridden || File.Exists(Engine.ProgramFile)) return -1;
            string here = Process.GetCurrentProcess().MainModule.FileName;
            string folder = "";
            // The one this copy was built for, then the folder an installer noted.
            foreach (string known in new[] { BuiltFor(), Noted(0), Noted(1) })
            {
                if (string.IsNullOrEmpty(known)) continue;
                if (folder.Length == 0) folder = known;
                string there = "";
                try { there = Path.GetFullPath(Path.Combine(known, "Freefall.exe")); }
                catch (ArgumentException) { }
                catch (NotSupportedException) { }
                // In the right folder but without its engine: the panel says what is missing.
                if (string.Equals(there, here, StringComparison.OrdinalIgnoreCase)) return -1;
                if (there.Length == 0 || !File.Exists(there)) continue;
                ProcessStartInfo i = new ProcessStartInfo(there, Quote(args));
                i.UseShellExecute = false;
                i.WorkingDirectory = known;
                Native.AllowSetForegroundWindow(-1);
                using (Process.Start(i)) { }
                return 0;
            }
            MessageBox.Show("This icon starts Freefall from the folder it was installed to, and Freefall is not there"
                + (folder.Length > 0 ? " any more:\n" + folder : ".")
                + "\n\nInstall Freefall again. If you moved its folder, open Freefall.exe inside that folder.", "Freefall",
                MessageBoxButton.OK, MessageBoxImage.Information);
            return 2;
        }

        static string Noted(int where)
        {
            try { return Registry.GetValue(InstallKeys[where], InstallValue, null) as string ?? ""; }
            catch (System.Security.SecurityException) { return ""; }
            catch (IOException) { return ""; }
        }

        /// <summary>The folder named when this copy was built (build.ps1 -Home), or "".</summary>
        static string BuiltFor()
        {
            using (Stream s = typeof(Program).Assembly.GetManifestResourceStream("Freefall.home"))
            {
                if (s == null) return "";
                using (StreamReader r = new StreamReader(s)) return r.ReadToEnd().Trim();
            }
        }

        /// <summary>Arguments as one command line that Windows splits into the same arguments again.</summary>
        internal static string Quote(string[] args)
        {
            List<string> all = new List<string>();
            foreach (string a in args)
            {
                if (a.Length > 0 && a.IndexOfAny(new[] { ' ', '\t', '"' }) < 0) { all.Add(a); continue; }
                System.Text.StringBuilder b = new System.Text.StringBuilder("\"");
                int slashes = 0;
                foreach (char c in a)
                {
                    if (c == '\\') { slashes++; continue; }
                    b.Append('\\', c == '"' ? slashes * 2 + 1 : slashes).Append(c);
                    slashes = 0;
                }
                all.Add(b.Append('\\', slashes * 2).Append('"').ToString());
            }
            return string.Join(" ", all.ToArray());
        }

        // ---- running ----

        static int Start(bool tray, bool test, EventWaitHandle show = null)
        {
            if (test)
            {
                if (Paths.Override.Length == 0) Paths.Override = Path.Combine(Path.GetTempPath(), "freefall-test-" + Process.GetCurrentProcess().Id);
                Pretend();
            }
            else
            {
                // Remembers what the last start had to compile, and does it on the second core next time.
                try
                {
                    string jit = Path.Combine(Paths.Local, "jit");
                    Directory.CreateDirectory(jit);
                    ProfileOptimization.SetProfileRoot(jit);
                    ProfileOptimization.StartProfile("start-" + Version);
                }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }
            }
            Application app = new Application();
            app.ShutdownMode = ShutdownMode.OnExplicitShutdown;
            int errors = 0;
            app.DispatcherUnhandledException += delegate(object s, DispatcherUnhandledExceptionEventArgs e)
            {
                e.Handled = true; // a broken part must not take the rest with it
                if (++errors <= 200) Log.Error("the window", e.Exception);
            };
            Shell shell = new Shell(app, tray);
            app.SessionEnding += delegate { shell.Quit(); };
            RegisteredWaitHandle wait = show == null ? null : ThreadPool.RegisterWaitForSingleObject(show, delegate
            {
                app.Dispatcher.BeginInvoke((Action)shell.OpenPanel);
            }, null, -1, false);
            app.Startup += delegate { shell.Start(); };
            try { return app.Run(); }
            finally
            {
                if (wait != null) wait.Unregister(null);
                shell.Quit();
            }
        }

        /// <summary>For tests: nothing of the user's is read, changed, shown or heard.</summary>
        internal static void Pretend()
        {
            ShellWindow.Testing = true;
            ShortcutBox.WatchKeyboard = false;
            Credentials.Pretend = new Dictionary<string, bool>();
            Copying.Pretend = true;
            LoginItem.Pretend = false;
        }
    }

    /// <summary>Open at login: the Run key of this user.</summary>
    static class LoginItem
    {
        const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run", Name = "Freefall";
        const string ApprovedKey = @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

        /// <summary>Tests: a value in memory instead of the registry.</summary>
        public static bool? Pretend;

        static string Command { get { return "\"" + Process.GetCurrentProcess().MainModule.FileName + "\" --tray"; } }

        public static bool On
        {
            get
            {
                if (Pretend.HasValue) return Pretend.Value;
                try
                {
                    using (RegistryKey run = Registry.CurrentUser.OpenSubKey(RunKey))
                        if (run == null || !(run.GetValue(Name) is string)) return false;
                    // Task Manager turns an entry off here and leaves it in Run.
                    using (RegistryKey approved = Registry.CurrentUser.OpenSubKey(ApprovedKey))
                    {
                        byte[] flags = approved != null ? approved.GetValue(Name) as byte[] : null;
                        return flags == null || flags.Length == 0 || (flags[0] & 1) == 0;
                    }
                }
                catch (Exception e) { Log.Error("read open at login", e); return false; }
            }
            set
            {
                if (Pretend.HasValue) { Pretend = value; return; }
                try
                {
                    using (RegistryKey run = Registry.CurrentUser.CreateSubKey(RunKey))
                    {
                        if (value) run.SetValue(Name, Command);
                        else run.DeleteValue(Name, false);
                    }
                    using (RegistryKey approved = Registry.CurrentUser.OpenSubKey(ApprovedKey, true))
                        if (approved != null) approved.DeleteValue(Name, false);
                }
                catch (Exception e) { Log.Error("change open at login", e); }
            }
        }

        /// <summary>The folder was moved: the entry follows the program that runs now.</summary>
        public static void Repair()
        {
            if (Pretend.HasValue) return;
            try
            {
                using (RegistryKey run = Registry.CurrentUser.OpenSubKey(RunKey, true))
                {
                    string now = run != null ? run.GetValue(Name) as string : null;
                    if (now != null && now != Command) run.SetValue(Name, Command);
                }
            }
            catch (Exception e) { Log.Error("repair open at login", e); }
        }
    }

    /// <summary>The app: its engine, its windows, its icon by the clock.</summary>
    sealed class Shell : IPanelHost, ISettingsHost, IWelcomeHost, ITrayHost
    {
        const double TrimAfterSeconds = 10;
        readonly Application app;
        readonly bool hidden;
        readonly Settings settings;
        readonly Engine engine;
        readonly Voice voice;
        readonly AppState state;
        readonly DispatcherTimer trim, daily, recolour;
        IOverlay overlay;
        Tray tray;
        HwndSource hub;
        PanelWindow panel;
        SettingsWindow settingsWindow;
        HistoryWindow history;
        HelpWindow help;
        WelcomeWindow welcome;
        ToastWindow toast;
        DateTime panelLeft = DateTime.MinValue;
        bool quitting;

        public Shell(Application app, bool hidden)
        {
            this.app = app;
            this.hidden = hidden;
            settings = new Settings(Paths.Settings);
            settings.Load();
            Theme.Start(app, ShellWindow.Testing ? (bool?)true : null);
            engine = new Engine(app.Dispatcher);
            voice = new Voice(settings, ShellWindow.Testing);
            state = new AppState(settings, engine, null, voice);
            state.OpenRequested += delegate
            {
                // The same key puts it away again.
                if (panel != null && panel.IsVisible && panel.IsActive) HidePanel();
                else OpenPanel();
            };
            state.ConsentRequested += delegate { if (welcome == null) Panel().Open(false); };
            state.TimerOver += TimerOver;
            trim = Once(TrimAfterSeconds, delegate { if (!AnyWindow()) Native.TrimMemory(); });
            daily = Once(60, CheckDaily);
            recolour = Once(0.3, Theme.Refresh);
            ShellWindow.GuardPopups(state);
        }

        static DispatcherTimer Once(double seconds, Action then)
        {
            DispatcherTimer t = new DispatcherTimer(DispatcherPriority.Background);
            t.Interval = TimeSpan.FromSeconds(seconds);
            t.Tick += delegate { t.Stop(); then(); };
            return t;
        }

        public void Start()
        {
            engine.Start(); // its process starts on another thread while the window is built
            if (settings.Damaged)
            {
                NoticeInfo n = new NoticeInfo();
                n.Kind = "warn";
                n.Full = "Your settings file could not be read, so Freefall started with the defaults. The old file is kept as settings.json.bad.";
                n.Short = n.Action = "";
                state.Notice = n;
            }
            if (!hidden)
            {
                if (settings.B("onboarded")) Panel().Open(true);
                else OpenWelcome();
            }
            app.Dispatcher.BeginInvoke(DispatcherPriority.ApplicationIdle, (Action)Later);
        }

        /// <summary>What can wait until the window is up.</summary>
        void Later()
        {
            if (quitting) return;
            if (!ShellWindow.Testing)
            {
                tray = new Tray(state, this);
                overlay = NullOverlay.Find();
                overlay.Answered += state.Answered;
                overlay.StopClicked += state.Stop;
                overlay.DrawEvent += state.DrawEvent;
                overlay.Clicked += OpenPanel;
                state.PanelOpen = delegate { return panel != null && panel.IsVisible && panel.WindowState != WindowState.Minimized; };
                state.Attach(overlay);
                LoginItem.Repair();
                Watch();
                CheckDaily();
            }
            if (hidden) trim.Start();
        }

        /// <summary>A hidden window that hears when Windows changes its colours.</summary>
        void Watch()
        {
            HwndSourceParameters p = new HwndSourceParameters("Freefall");
            p.WindowStyle = unchecked((int)0x80000000); // WS_POPUP, not visible
            p.ExtendedWindowStyle = (int)(Native.ExToolWindow | Native.ExNoActivate);
            p.Width = p.Height = 0;
            hub = new HwndSource(p);
            hub.AddHook(delegate(IntPtr hwnd, int msg, IntPtr w, IntPtr l, ref bool handled)
            {
                if (msg == Native.WmSettingChange || msg == Native.WmSysColorChange)
                {
                    recolour.Stop();
                    recolour.Start();
                }
                return IntPtr.Zero;
            });
        }

        // ---- windows ----

        PanelWindow Panel()
        {
            if (panel != null) return panel;
            PanelView view = new PanelView(state, this);
            panel = new PanelWindow(state, view);
            panel.CloseAsked += HidePanel;
            panel.Deactivated += delegate { panelLeft = DateTime.UtcNow; };
            panel.IsVisibleChanged += delegate { if (panel.IsVisible) state.HideAnswer(); else TrimSoon(); };
            return panel;
        }

        bool AnyWindow()
        {
            foreach (Window w in app.Windows) if (w is ShellWindow && w.IsVisible) return true; // the companion does not count
            return false;
        }

        void TrimSoon()
        {
            trim.Stop();
            trim.Start();
        }

        public void OpenPanel()
        {
            if (quitting) return;
            if (welcome != null) { welcome.Present(); return; }
            Panel().Open(true);
        }

        public void TogglePanel()
        {
            // The click on the icon took the focus a moment ago: it was in front, so it goes away.
            bool front = panel != null && panel.IsVisible && panel.WindowState != WindowState.Minimized
                && (panel.IsActive || (DateTime.UtcNow - panelLeft).TotalMilliseconds < 600);
            if (front) HidePanel();
            else OpenPanel();
        }

        public void HidePanel()
        {
            if (panel == null || !panel.IsVisible) return;
            panel.Hide();
            if (settings.B("tray_hint_shown") || tray == null) return;
            state.Set("tray_hint_shown", true);
            string talk = settings.S("talk_key");
            tray.Hint("Freefall is still here", (talk.Length > 0 ? "Hold " + Keys.Words(talk) + " to talk, or click" : "Click")
                + " the orange drop by the clock. Quit is in its menu.");
        }

        public void InsertAnswer()
        {
            // Without the panel Windows puts the app the user was in back in front; then its field has the focus.
            panel.Hide();
            DispatcherTimer t = null;
            t = Once(0.35, state.Insert);
            t.Start();
        }

        public void OpenSettings(string pane)
        {
            if (settingsWindow == null)
            {
                settingsWindow = new SettingsWindow(state, this);
                settingsWindow.Closed += delegate { settingsWindow = null; TrimSoon(); };
            }
            settingsWindow.Select(pane);
            settingsWindow.Present();
        }

        public void OpenHistory()
        {
            if (history == null)
            {
                history = new HistoryWindow(state);
                history.Closed += delegate { history = null; TrimSoon(); };
            }
            history.Present();
        }

        public void OpenHelp()
        {
            if (help == null)
            {
                help = new HelpWindow(state, delegate(string words)
                {
                    help.Close();
                    state.Fill(words);
                    OpenPanel();
                });
                help.Closed += delegate { help = null; TrimSoon(); };
            }
            help.Present();
        }

        public void OpenWelcome()
        {
            if (welcome == null)
            {
                welcome = new WelcomeWindow(state, this, settings.B("onboarded") ? 0 : settings.I("welcome_step"));
                welcome.Closed += delegate { welcome = null; TrimSoon(); };
            }
            welcome.Present();
        }

        public void WelcomeDone()
        {
            WelcomeWindow done = welcome;
            welcome = null;
            if (done != null) done.Close();
            state.SaveNow();
            state.Connect();
            Panel().Open(true);
        }

        public void ResetPanel() { Panel().Reset(); }

        public void TestVoice()
        {
            voice.Stop();
            string talk = settings.S("talk_key");
            voice.Speak("Hi, I am Freefall. " + (talk.Length > 0 ? "Hold " + string.Join(" and ", Spoken(talk)) + ", and tell me what to do." : "Tell me what to do."));
        }

        static string[] Spoken(string chord)
        {
            string[] names = Keys.Names(chord);
            for (int i = 0; i < names.Length; i++)
                names[i] = names[i] == "Ctrl" ? "Control" : names[i] == "Win" ? "the Windows key" : names[i];
            return names;
        }

        public List<string> VoiceNames() { return voice.Names(); }

        void TimerOver(string label, double seconds)
        {
            if (toast != null) toast.Close();
            toast = new ToastWindow(state, label, seconds, panel);
            toast.Closed += delegate(object sender, EventArgs e) { if (sender == toast) toast = null; };
            toast.Show();
            ToastWindow.Sound();
        }

        // ---- updates ----

        public void CheckUpdates(Action<Updates.Answer> done)
        {
            if (ShellWindow.Testing) // no test talks to the network
            {
                done(Updates.Read("{\"tag_name\":\"v999.0.0\"}", Program.Version));
                return;
            }
            Updates.Check(app.Dispatcher, delegate(Updates.Answer a)
            {
                state.Set("update_checked", Unix());
                if (a.Newer != null) state.UpdatePage = a.Page;
                done(a);
            });
        }

        static double Unix() { return Math.Floor((DateTime.UtcNow - new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc)).TotalSeconds); }

        /// <summary>Only when the user turned it on: asks once a day, and only tells.</summary>
        void CheckDaily()
        {
            double wait = 24 * 3600;
            if (settings.B("update_daily"))
            {
                double since = Unix() - settings.D("update_checked");
                if (since >= wait || since < 0)
                    Updates.Check(app.Dispatcher, delegate(Updates.Answer a)
                    {
                        state.Set("update_checked", Unix());
                        if (a.Newer != null) state.Updated(a.Text, a.Page);
                    });
                else wait -= since;
            }
            daily.Interval = TimeSpan.FromSeconds(Math.Max(600, wait));
            daily.Stop();
            daily.Start();
        }

        // ---- the end ----

        public void Quit()
        {
            if (quitting) return;
            quitting = true;
            trim.Stop();
            daily.Stop();
            if (tray != null) tray.Dispose();
            if (panel != null) panel.ReallyClose = true;
            foreach (Window w in new List<Window>(Windows())) w.Hide(); // gone at once; the engine may take a moment
            voice.Dispose();
            if (overlay != null)
            {
                try { overlay.Dispose(); }
                catch (Exception e) { Log.Error("close the overlay", e); }
            }
            state.SaveNow();
            engine.Quit();
            if (hub != null) hub.Dispose();
            app.Shutdown();
        }

        IEnumerable<Window> Windows()
        {
            foreach (Window w in app.Windows) yield return w;
        }
    }
}

// What the app knows, in one place: the engine's events come in (Take), the
// user's wishes go out (Ask, Talk, Stop, ...), and the windows show the rest.
// Everything here runs on the UI thread.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Windows.Threading;

namespace Freefall.App
{
    /// <summary>What changed. A window repaints only the parts that show it.</summary>
    [Flags]
    enum Topic
    {
        Connection = 1, Activity = 2, Front = 4, Tasks = 8, Answer = 16, Confirm = 32, Consent = 64, Notice = 128, Live = 256,
        Level = 512, Settings = 1024, Apps = 2048, Mics = 4096, Models = 8192, Speech = 16384, Memory = 32768, History = 65536,
        Notes = 131072, Update = 262144, Draft = 524288, Keys = 1048576, All = 0x1FFFFF
    }

    sealed class StepInfo
    {
        public string Id, Text, State;
        public double Ms;
    }

    sealed class TaskInfo
    {
        public string Id, Title, State, Origin, Note, Mode;
        public DateTime Started;
        public readonly List<StepInfo> Steps = new List<StepInfo>();
        public double Ms;
        readonly Stopwatch since = Stopwatch.StartNew();

        public bool Active { get { return State == "active"; } }
        public bool Over { get { return State == "done" || State == "stopped"; } }
        /// <summary>Time so far, or how long it took.</summary>
        public double Elapsed { get { return Active ? Ms + since.ElapsedMilliseconds : Ms; } }
        public void Reported(double ms) { Ms = ms; since.Restart(); }
    }

    sealed class AppInfo
    {
        public string App, Exe, Title;
        public long Pid, Started;
        public bool Pinned;
        public string Id { get { return Pid + ":" + Started; } }
        /// <summary>The name Private mode is saved under: the program's file name without .exe.</summary>
        public string Program { get { return Exe.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? Exe.Substring(0, Exe.Length - 4) : Exe; } }
    }

    sealed class ModelInfo
    {
        public string Name;
        public double Size;
        public bool Vision, Loaded;
    }

    sealed class SpeechInfo
    {
        public string Id, Name, Note, State, Error;
        public double SizeMb, Progress;
    }

    sealed class PullInfo
    {
        public string Name, State, Error;
        public double Progress;
    }

    sealed class ConfirmInfo
    {
        public string Id, Text, Detail;
        public double Seconds;
        readonly Stopwatch since = Stopwatch.StartNew();
        public double Left { get { return Math.Max(0, Seconds - since.Elapsed.TotalSeconds); } }
    }

    sealed class ConsentInfo
    {
        public List<string> Recipients, New;
        public string Text;
    }

    sealed class NoticeInfo
    {
        public string Kind, Short, Full, Action;
    }

    sealed class HistoryItem
    {
        public string Title, Origin, Note, Mode;
        public DateTime At;
        public double Ms;
        public bool Ok;
    }

    sealed class MemoryItem
    {
        public string Kind, Text;
        public DateTime At;
    }

    sealed class AppNotes
    {
        public string App;
        public List<string> Lines;
    }

    /// <summary>Something is wrong with the connection: what, and what the user can do.</summary>
    sealed class Trouble
    {
        public string Text;
        /// <summary>Freefall is on it by itself.</summary>
        public bool Busy;
        public bool Report;
    }

    sealed class AppState
    {
        const double ActivityRestSeconds = 4, ReportWithinSeconds = 6;

        public readonly Settings Settings;
        readonly Engine engine;
        readonly Voice voice;
        IOverlay overlay;
        readonly DispatcherTimer rest, configure, save, report;
        readonly List<Dictionary<string, object>> waiting = new List<Dictionary<string, object>>();
        bool dirty, unsaved, keysPaused, listened;
        Action<string> reportWanted;

        /// <summary>Some of what the windows show changed.</summary>
        public event Action<Topic> Changed;
        /// <summary>The open key was pressed.</summary>
        public event Action OpenRequested;
        /// <summary>Data goes to someone new, and the user wanted something: they have to be asked.</summary>
        public event Action ConsentRequested;
        /// <summary>A timer is over: its label and length.</summary>
        public event Action<string, double> TimerOver;

        // ---- the connection ----
        public string EngineVersion = "";
        public string BrainState = "off", BrainNote = "", Provider = "", Stt = "", Decider = "";
        public List<string> Recipients = new List<string>();
        public bool VoiceLocal = true;

        // ---- now ----
        public string Activity = "idle", ActivityText = "";
        public double MicLevel;
        public AppInfo Front;
        public readonly List<TaskInfo> Tasks = new List<TaskInfo>(); // newest first, this session
        public string Answer, AnswerNote = "";
        public bool AnswerIsProblem, AnswerPartial; // partial: the model is still writing
        bool readAloud; // the user asked to have this one read
        /// <summary>Set by the program: is the panel where the user sees it?</summary>
        public Func<bool> PanelOpen;
        bool answerOnScreen;
        string lastSaid = "";
        public readonly List<ConfirmInfo> Confirms = new List<ConfirmInfo>();
        public ConsentInfo Consent;
        public NoticeInfo Notice;
        public bool Live, LiveWanted, Talking;
        public string LiveDetail = "", LiveError = "", Heard = "", Said = "";
        public string Draft = "";
        public readonly List<string> Asked = new List<string>(); // newest first

        // ---- lists ----
        public List<AppInfo> Apps = new List<AppInfo>();
        public readonly List<KeyValuePair<string, string>> Mics = new List<KeyValuePair<string, string>>();
        public List<ModelInfo> Models; // null until the engine answered
        public string ModelsNote = "", SpeechNote = "";
        public List<SpeechInfo> SpeechModels; // null until the engine answered
        public string SpeechWanted; // downloading because the user picked it: use it when it is ready
        public PullInfo Pull;
        public List<MemoryItem> Memory;
        public List<HistoryItem> History;
        public List<AppNotes> Notes;
        public string UpdateNote = "", UpdatePage = "";

        public AppState(Settings settings, Engine engine, IOverlay overlay, Voice voice)
        {
            Settings = settings;
            this.engine = engine;
            this.overlay = overlay;
            this.voice = voice;
            rest = Once(ActivityRestSeconds, delegate { SetActivity("idle", ""); });
            configure = Once(0.2, SendSettings);
            save = Once(0.5, SaveNow);
            report = Once(ReportWithinSeconds, delegate { Reported(""); });
            if (engine != null)
            {
                engine.Hello = Hello;
                engine.Message += Take;
                engine.StateChanged += EngineChanged;
            }
            if (voice != null) voice.SpeakingChanged += delegate(bool on) { Send(Json.Do("speaking", "on", on)); };
            ApplyOverlay();
        }

        /// <summary>The companion arrives after the first window, so that one opens sooner.</summary>
        public void Attach(IOverlay real)
        {
            overlay = real;
            ApplyOverlay();
            if (Activity != "idle") Overlay("activity", delegate(IOverlay o) { o.Activity(Activity, ActivityText); });
            foreach (ConfirmInfo c in Confirms)
            {
                ConfirmInfo q = c;
                Overlay("confirm", delegate(IOverlay o) { o.Confirm(q.Id, q.Text, q.Detail, q.Left); });
            }
        }

        static DispatcherTimer Once(double seconds, Action then)
        {
            DispatcherTimer t = new DispatcherTimer(DispatcherPriority.Background);
            t.Interval = TimeSpan.FromSeconds(seconds);
            t.Tick += delegate { t.Stop(); then(); };
            return t;
        }

        void Raise(Topic topic)
        {
            Action<Topic> changed = Changed;
            if (changed != null) changed(topic);
        }

        // ---- settings ----

        /// <summary>Changes one setting: the windows, the overlay, the engine and the file follow.</summary>
        public void Set(string key, object value)
        {
            if (!Settings.Set(key, value)) return;
            if (key == "drive_allowed" && !Settings.B(key)) Settings.Set("mode", "background");
            unsaved = true;
            save.Stop();
            save.Start();
            if (Settings.ForEngine(key) || key == "speak_replies")
            {
                dirty = true;
                configure.Stop();
                configure.Start();
            }
            if (key == "speak_replies" && !Settings.B(key) && voice != null) voice.Stop();
            ApplyOverlay();
            Raise(Topic.Settings);
        }

        public void SaveNow()
        {
            save.Stop();
            if (!unsaved) return;
            unsaved = !Settings.Save();
        }

        void SaveSoon()
        {
            unsaved = true;
            save.Stop();
            save.Start();
        }

        Dictionary<string, object> Configuration()
        {
            Dictionary<string, object> s = Settings.ForEngine();
            s["speak"] = Settings.B("speak_replies"); // one switch for every voice
            if (keysPaused) s["talk_key"] = s["open_key"] = s["stop_key"] = "";
            return Json.Do("configure", "settings", s);
        }

        Dictionary<string, object> Hello()
        {
            dirty = false;
            configure.Stop();
            return Configuration();
        }

        void SendSettings()
        {
            configure.Stop();
            if (!dirty) return;
            dirty = false;
            if (engine != null) engine.Send(Configuration());
        }

        /// <summary>While a shortcut is recorded, the engine watches no keys.</summary>
        public void PauseKeys(bool paused)
        {
            if (keysPaused == paused) return;
            keysPaused = paused;
            dirty = true;
            SendSettings();
        }

        void ApplyOverlay()
        {
            if (overlay == null) return;
            OverlaySettings s = new OverlaySettings();
            s.ShowBuddy = Settings.B("show_companion");
            s.FollowCursor = Settings.B("follow_cursor");
            s.PointerSpeed = Settings.S("pointer_speed");
            s.Draw = Settings.B("draw");
            s.DrawingsVisible = Settings.B("draw_visible");
            s.LetModelSeeFreefall = Settings.B("see_freefall");
            s.ReduceMotion = !System.Windows.SystemParameters.ClientAreaAnimation;
            Overlay("apply", delegate(IOverlay o) { o.Apply(s); });
        }

        /// <summary>The overlay never takes the app down with it.</summary>
        void Overlay(string what, Action<IOverlay> call)
        {
            if (overlay == null) return;
            try { call(overlay); }
            catch (Exception e) { Log.Error("overlay " + what, e); }
        }

        // ---- to the engine ----

        public bool EngineUp { get { return engine != null && engine.State == EngineState.Running; } }

        /// <summary>--check and --shots have no engine: what would be sent goes here, and its state is what they say.</summary>
        internal Action<Dictionary<string, object>> Tap;
        internal EngineState? Pretend;

        EngineState Power { get { return Pretend ?? (engine != null ? engine.State : EngineState.Running); } }
        int Attempt { get { return engine != null ? engine.Attempt : 1; } }
        string EngineProblem { get { return engine != null ? engine.Problem : ""; } }

        /// <summary>Sends now; settings that changed go first, so the order is the user's.</summary>
        void Send(Dictionary<string, object> message)
        {
            if (Tap != null) Tap(message);
            if (engine == null) return;
            SendSettings();
            engine.Send(message);
        }

        public void List(string what) { Send(Json.Do("list", "what", what)); }

        public void Ask(string text, bool replay = false)
        {
            text = (text ?? "").Replace("\r\n", " ").Replace('\r', ' ').Replace('\n', ' ').Trim();
            if (text.Length == 0) return;
            Asked.Remove(text);
            Asked.Insert(0, text);
            if (Asked.Count > 50) Asked.RemoveAt(50);
            Draft = "";
            Answer = null;
            Notice = null;
            Hush();
            Dictionary<string, object> message = Json.Do("ask", "text", text, "replay", replay);
            if (engine != null && engine.State != EngineState.Running)
            {
                // Sent once it is back. Only the last few: an old wish is rarely still wanted.
                waiting.Add(message);
                if (waiting.Count > 3) waiting.RemoveAt(0);
                if (engine.State == EngineState.Failed || engine.State == EngineState.Missing) engine.Restart();
            }
            else Send(message);
            Raise(Topic.Draft | Topic.Answer | Topic.Notice);
        }

        public void Talk(bool on)
        {
            if (on) Hush();
            if (Talking == on) return;
            Talking = on;
            listened = false;
            Send(Json.Do("talk", "on", on));
            Raise(Topic.Activity);
        }

        /// <summary>Stops everything, like Esc twice.</summary>
        public void Stop()
        {
            Hush();
            waiting.Clear();
            Talking = false;
            Send(Json.Do("stop"));
            Raise(Topic.Activity);
        }

        /// <summary>Silences a spoken reply at once. True when there was one.</summary>
        public bool Hush() { return voice != null && voice.Stop(); }

        public void SetLive(bool on)
        {
            LiveWanted = on;
            LiveError = "";
            if (!on) Heard = "";
            Send(Json.Do("live", "on", on));
            Raise(Topic.Live);
        }

        /// <summary>Work in this app until unpinned; null: the app the user is in.</summary>
        public void Target(AppInfo app)
        {
            Send(Json.Do("target", "pid", app != null ? app.Pid : 0L, "started", app != null ? app.Started : 0L));
            if (app != null)
            {
                app.Pinned = true;
                Front = app;
            }
            else if (Front != null) Front.Pinned = false;
            Raise(Topic.Front);
        }

        /// <summary>The answer to a question. Once: whoever is first, panel or companion.</summary>
        public void Answered(string id, bool approved)
        {
            ConfirmInfo c = Confirms.Find(delegate(ConfirmInfo x) { return x.Id == id; });
            if (c == null) return;
            Confirms.Remove(c);
            Send(Json.Do("confirm", "id", id, "approved", approved));
            Overlay("confirm", delegate(IOverlay o) { o.ConfirmEnd(id); });
            Raise(Topic.Confirm);
        }

        /// <summary>"I understand": these recipients, from now on.</summary>
        public void Accept(IEnumerable<string> recipients)
        {
            List<string> accepted = Settings.Consent != null ? new List<string>(Settings.Consent) : new List<string>();
            List<string> now = new List<string>(recipients);
            foreach (string r in now) if (!accepted.Contains(r)) accepted.Add(r);
            accepted.Sort(StringComparer.Ordinal);
            Settings.Consent = accepted;
            Consent = null;
            SaveSoon();
            SaveNow(); // a yes is written down before anything relies on it
            Send(Json.Do("consent", "accept", now));
            Raise(Topic.Consent | Topic.Settings);
        }

        /// <summary>Accepted once, and it covers everyone who would get data now.</summary>
        public bool ConsentCovers(IList<string> recipients)
        {
            if (Settings.Consent == null) return false;
            foreach (string r in recipients) if (!Settings.Consent.Contains(r)) return false;
            return true;
        }

        public void Connect() { Send(Json.Do("connect")); }

        /// <summary>Retry, from a problem card.</summary>
        public void Retry()
        {
            Notice = null;
            if (engine != null && (engine.State == EngineState.Failed || engine.State == EngineState.Missing || engine.State == EngineState.Off))
                engine.Restart();
            else Connect();
            Raise(Topic.Notice | Topic.Connection);
        }

        /// <summary>An answer that came while the panel was closed is shown on the screen, next to what the user
        /// works on. A reply the companion says in its bubble is not shown twice.</summary>
        void ShowAnswer()
        {
            bool said = Answer == lastSaid;
            if (Answer == null || AnswerIsProblem || PanelOpen == null || PanelOpen() || (said && Answer.Length <= 160)) HideAnswer();
            else
            {
                Dictionary<string, object> shape = new Dictionary<string, object>(), add = new Dictionary<string, object>();
                shape["key"] = AnswerKey;
                shape["kind"] = "answer";
                shape["text"] = Answer;
                shape["keep"] = true;
                shape["partial"] = AnswerPartial;
                add["op"] = "add";
                add["shape"] = shape;
                answerOnScreen = true;
                Overlay("answer", delegate(IOverlay o) { o.Draw(add); });
            }
            if (!AnswerPartial && !AnswerIsProblem && !said && Answer != null && voice != null && (readAloud || Settings.B("speak_replies")))
            {
                if (!voice.Speak(Answer, readAloud) && readAloud) AnswerNote = "Windows has no voice to read this with";
            }
            if (!AnswerPartial) lastSaid = "";
        }

        const string AnswerKey = "the-answer"; // the engine's drawings have numbers

        /// <summary>The panel shows the answer now, or it is gone.</summary>
        public void HideAnswer()
        {
            if (!answerOnScreen) return;
            answerOnScreen = false;
            Dictionary<string, object> erase = new Dictionary<string, object>();
            erase["op"] = "erase";
            erase["key"] = AnswerKey;
            Overlay("answer", delegate(IOverlay o) { o.Draw(erase); });
        }

        public void Insert()
        {
            if (string.IsNullOrEmpty(Answer) || AnswerIsProblem || AnswerPartial) return;
            Send(Json.Do("insert", "text", Answer));
            AnswerNote = "Inserting";
            Raise(Topic.Answer);
        }

        public void Clear(string what)
        {
            if (what == "memory") Memory = new List<MemoryItem>();
            if (what == "history")
            {
                History = new List<HistoryItem>();
                Tasks.RemoveAll(delegate(TaskInfo t) { return t.Over; });
            }
            Send(Json.Do("clear", "what", what));
            Raise(what == "memory" ? Topic.Memory : Topic.History | Topic.Tasks);
        }

        /// <summary>Adds one note for an app; "" removes all of them.</summary>
        public void Note(string app, string text) { Send(Json.Do("note", "app", app, "text", text)); }

        public void SpeechModel(string op, string id)
        {
            if (op == "install") SpeechWanted = id;
            if (op == "cancel" && SpeechWanted == id) SpeechWanted = null;
            SpeechInfo m = SpeechModels != null ? SpeechModels.Find(delegate(SpeechInfo x) { return x.Id == id; }) : null;
            if (m != null && op == "install") { m.State = "installing"; m.Progress = 0; m.Error = ""; }
            if (op == "remove" && Settings.S("stt") == id) Set("stt", "");
            Send(Json.Do("speech", "op", op, "id", id));
            Raise(Topic.Speech);
        }

        public void PullModel(string name)
        {
            name = (name ?? "").Trim();
            if (name.Length > 0)
            {
                Pull = new PullInfo();
                Pull.Name = name;
                Pull.State = "running";
                Pull.Error = "";
            }
            else Pull = null;
            Send(Json.Do("pull", "name", name));
            Raise(Topic.Models);
        }

        public void KeysChanged()
        {
            Send(Json.Do("keys_changed"));
            Raise(Topic.Keys);
        }

        /// <summary>The diagnostic report: the engine's, or a short one of our own when it cannot answer.</summary>
        public void Report(Action<string> done)
        {
            reportWanted = done;
            if (!EngineUp) { Reported(""); return; }
            report.Stop();
            report.Start();
            Send(Json.Do("report"));
        }

        void Reported(string text)
        {
            report.Stop();
            Action<string> done = reportWanted;
            reportWanted = null;
            if (done == null) return;
            if (text.Length == 0)
                text = "Freefall report (no keys, no request text, no screen content)\r\n\r\nApp: " + Program.Version
                    + "\r\nEngine: " + (engine != null ? engine.State.ToString() : "none") + " " + EngineVersion
                    + "\r\nWindows: " + Environment.OSVersion.Version
                    + "\r\nMode: " + Settings.S("mode") + ", capture: " + Settings.S("capture")
                    + "\r\nBrain: " + BrainState + "\r\n\r\n--- app.log ---\r\n" + Log.Tail(60) + "\r\n";
            done(text);
        }

        public void Dismiss(Topic what)
        {
            if ((what & Topic.Answer) != 0) { Answer = null; AnswerNote = ""; HideAnswer(); }
            if ((what & Topic.Notice) != 0) Notice = null;
            if ((what & Topic.Update) != 0) UpdateNote = "";
            Raise(what);
        }

        public void ClearDrawings()
        {
            Overlay("clear", delegate(IOverlay o) { o.ClearDrawings(); });
        }

        public void DrawEvent(string kind, string[] ids) { Send(Json.Do("draw_event", "kind", kind, "ids", ids ?? new string[0])); }

        public void Updated(string note, string page)
        {
            UpdateNote = note;
            UpdatePage = page;
            Raise(Topic.Update);
        }

        /// <summary>What the user is typing, kept here so it survives a closed panel.</summary>
        public void Type(string text) { Draft = text ?? ""; }

        public void Fill(string text)
        {
            Draft = text;
            Raise(Topic.Draft);
        }

        // ---- the engine's process ----

        void EngineChanged()
        {
            if (engine.State == EngineState.Running)
            {
                if (Settings.B("onboarded")) Send(Json.Do("connect"));
                List("models");
                List("history");
                foreach (Dictionary<string, object> m in waiting) Send(m);
                waiting.Clear();
                if (LiveWanted) Send(Json.Do("live", "on", true));
            }
            else if (engine.State != EngineState.Starting)
            {
                // Whatever ran is gone with it.
                bool lost = false;
                foreach (TaskInfo t in Tasks)
                {
                    if (t.Over) continue;
                    t.Ms = t.Elapsed;
                    t.State = "stopped";
                    t.Note = "Freefall's engine stopped before this was finished.";
                    foreach (StepInfo s in t.Steps) if (s.State == "active" || s.State == "waiting") s.State = "failed";
                    lost = true;
                }
                foreach (ConfirmInfo c in Confirms)
                {
                    string id = c.Id;
                    Overlay("confirm", delegate(IOverlay o) { o.ConfirmEnd(id); });
                }
                Confirms.Clear();
                Live = Talking = false;
                BrainState = "off";
                BrainNote = "";
                MicLevel = 0;
                if (Pull != null && Pull.State == "running")
                {
                    Pull.State = "error";
                    Pull.Error = "The download stopped. Try again.";
                }
                ClearDrawings();
                if (lost || Activity != "idle") SetActivity("error", "Freefall stopped");
                Raise(Topic.Tasks | Topic.Confirm | Topic.Live | Topic.Models);
            }
            Raise(Topic.Connection);
        }

        /// <summary>What to say about the connection; null when there is nothing to say.</summary>
        public Trouble Connection()
        {
            Trouble t = new Trouble();
            EngineState e = Power;
            if (e == EngineState.Missing)
            {
                t.Text = "Freefall's engine is missing. " + (EngineProblem.Length > 0 ? EngineProblem + " " : "")
                    + "Put the whole Freefall folder back, or install Freefall again.";
                t.Report = true;
                return t;
            }
            if (e == EngineState.Failed)
            {
                t.Text = EngineProblem.Length > 0 ? EngineProblem + " Restart this PC, or install Freefall again if it stays."
                    : "Freefall's engine keeps stopping. Try again, and if it stays like this copy a report.";
                t.Report = true;
                return t;
            }
            if (e == EngineState.Restarting || e == EngineState.Starting && Attempt > 0)
            {
                t.Text = "Freefall's engine stopped. Starting it again (try " + Math.Max(1, Attempt) + " of 5).";
                t.Busy = true;
                return t;
            }
            if (e != EngineState.Running) return null;
            switch (BrainState)
            {
                case "unreachable":
                    t.Text = BrainNote.Length > 0 ? BrainNote : "Freefall could not start the part that plans. Try again, or copy a report.";
                    t.Report = true;
                    return t;
                case "retrying":
                    t.Text = BrainNote.Length > 0 ? BrainNote : "Freefall lost its connection and is reconnecting by itself.";
                    t.Busy = true;
                    return t;
                case "starting":
                    if (BrainNote.Length == 0) return null;
                    t.Text = BrainNote;
                    t.Busy = true;
                    return t;
                default: return null;
            }
        }

        // ---- events of the engine (APP.md, "Engine to app") ----

        public void Take(Dictionary<string, object> e)
        {
            switch (J.Str(e, "ev"))
            {
                case "ready":
                    EngineVersion = J.Str(e, "version");
                    break;
                case "brain": TakeBrain(e); break;
                case "activity": SetActivity(J.Str(e, "state", "idle"), J.Str(e, "text")); break;
                case "level":
                    MicLevel = J.Num(e, "v");
                    Overlay("level", delegate(IOverlay o) { o.Level(MicLevel); });
                    Raise(Topic.Level);
                    break;
                case "front":
                    Front = App(e);
                    Front.Pinned = J.Bool(e, "pinned");
                    Raise(Topic.Front);
                    break;
                case "task": TakeTask(e); break;
                case "step": TakeStep(e); break;
                case "say":
                    string said = J.Str(e, "text");
                    if (said.Trim().Length == 0) break;
                    lastSaid = said.Trim();
                    Overlay("say", delegate(IOverlay o) { o.Say(said); });
                    if (voice != null && Settings.B("speak_replies")) voice.Speak(said);
                    break;
                case "answer":
                    Answer = J.Str(e, "text").Trim();
                    AnswerNote = "";
                    AnswerIsProblem = J.Bool(e, "problem");
                    AnswerPartial = J.Bool(e, "partial");
                    readAloud = J.Bool(e, "aloud");
                    if (Answer.Length == 0) Answer = null;
                    ShowAnswer();
                    Raise(Topic.Answer);
                    break;
                case "confirm": TakeConfirm(e); break;
                case "confirm_end":
                    string over = J.Str(e, "id");
                    Confirms.RemoveAll(delegate(ConfirmInfo c) { return c.Id == over; });
                    Overlay("confirm", delegate(IOverlay o) { o.ConfirmEnd(over); });
                    Raise(Topic.Confirm);
                    break;
                case "consent":
                    Consent = new ConsentInfo();
                    Consent.Recipients = J.Strings(e, "recipients");
                    Consent.New = J.Strings(e, "new");
                    Consent.Text = J.Str(e, "text");
                    Raise(Topic.Consent);
                    Action asked = ConsentRequested;
                    if (asked != null) asked();
                    break;
                case "notice":
                    Notice = new NoticeInfo();
                    Notice.Kind = J.Str(e, "kind", "info");
                    Notice.Short = J.Str(e, "short");
                    Notice.Full = J.Str(e, "full");
                    Notice.Action = J.Str(e, "action");
                    if (Notice.Full.Length == 0) Notice.Full = Notice.Short;
                    if (Notice.Full.Length == 0) { Notice = null; break; }
                    string bubble = Notice.Kind == "info" && Notice.Short.Length > 0 ? Notice.Short : Notice.Full;
                    Overlay("say", delegate(IOverlay o) { o.Say(bubble); });
                    Raise(Topic.Notice);
                    break;
                case "fly":
                    double x = J.Num(e, "x"), y = J.Num(e, "y");
                    Overlay("fly", delegate(IOverlay o) { o.Fly(x, y, J.Str(e, "label"), J.Str(e, "why", "act")); });
                    break;
                case "home": Overlay("home", delegate(IOverlay o) { o.Home(); }); break;
                case "draw": Overlay("draw", delegate(IOverlay o) { o.Draw(e); }); break;
                case "key":
                    if (J.Str(e, "name") == "open" && OpenRequested != null) OpenRequested();
                    if (J.Str(e, "name") == "escape") Hush(); // Esc, anywhere, silences a spoken reply
                    break;
                case "live":
                    Live = J.Bool(e, "on");
                    LiveWanted = Live;
                    LiveDetail = J.Str(e, "detail");
                    LiveError = J.Str(e, "error");
                    if (!Live) Heard = Said = "";
                    Raise(Topic.Live);
                    break;
                case "transcript":
                    if (J.Str(e, "role") == "agent") Said = J.Str(e, "text");
                    else Heard = J.Str(e, "text");
                    Raise(Topic.Live);
                    break;
                case "list": TakeList(e); break;
                case "speech": TakeSpeech(e); break;
                case "pull": TakePull(e); break;
                case "timer":
                    Action<string, double> timer = TimerOver;
                    if (timer != null) timer(J.Str(e, "label"), J.Num(e, "seconds"));
                    break;
                case "report": Reported(J.Str(e, "text")); break;
            }
        }

        void TakeBrain(Dictionary<string, object> e)
        {
            string before = BrainState;
            BrainState = J.Str(e, "state", "off");
            BrainNote = J.Str(e, "note");
            if (e.ContainsKey("provider")) Provider = J.Str(e, "provider");
            if (e.ContainsKey("stt")) Stt = J.Str(e, "stt");
            if (e.ContainsKey("decider")) Decider = J.Str(e, "decider");
            if (e.ContainsKey("recipients")) Recipients = J.Strings(e, "recipients");
            if (e.ContainsKey("voice_local")) VoiceLocal = J.Bool(e, "voice_local", true);
            if (BrainState == "connected" && before != "connected" && Notice != null && Notice.Action == "retry") Notice = null;
            Raise(Topic.Connection | Topic.Notice);
        }

        void SetActivity(string state, string text)
        {
            rest.Stop();
            Activity = state;
            ActivityText = text;
            if (state == "listening")
            {
                listened = true;
                Hush(); // the talk key: Freefall stops talking and listens
            }
            else
            {
                if (listened || state != "idle" || text.Length > 0) Talking = false;
                MicLevel = 0;
            }
            if (state == "error" || state == "done" || state == "idle" && text.Length > 0) rest.Start(); // "Stopped" too goes away
            Overlay("activity", delegate(IOverlay o) { o.Activity(state, text); });
            Raise(Topic.Activity | Topic.Level);
        }

        static DateTime Time(double unix)
        {
            if (unix > 1e11) unix /= 1000; // milliseconds
            if (unix <= 0 || unix > 4e9) return DateTime.Now;
            return new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc).AddSeconds(unix).ToLocalTime();
        }

        void TakeTask(Dictionary<string, object> e)
        {
            string id = J.Str(e, "id");
            if (id.Length == 0) return;
            TaskInfo t = Tasks.Find(delegate(TaskInfo x) { return x.Id == id; });
            string title = J.Str(e, "title");
            if (t != null && t.Over && J.Str(e, "state") == "active") t = null; // a new run with an old number
            if (t == null)
            {
                t = new TaskInfo();
                t.Id = id;
                t.Title = "";
                t.Started = Time(J.Num(e, "started"));
                t.Mode = Settings.S("mode");
                Tasks.Insert(0, t);
                if (Tasks.Count > 100) Tasks.RemoveAt(100);
            }
            if (title.Length > 0) t.Title = title;
            bool was = t.Over;
            double soFar = t.Elapsed;
            t.State = J.Str(e, "state", "active");
            t.Origin = J.Str(e, "origin");
            if (e.ContainsKey("note")) t.Note = J.Str(e, "note");
            t.Reported(J.Num(e, "ms", soFar));
            if (t.Over)
                foreach (StepInfo s in t.Steps)
                    if (s.State == "active" || s.State == "waiting") s.State = t.State == "done" ? "done" : "failed";
            Raise(t.Over && !was ? Topic.Tasks | Topic.History : Topic.Tasks);
        }

        void TakeStep(Dictionary<string, object> e)
        {
            string task = J.Str(e, "task"), id = J.Str(e, "id");
            TaskInfo t = Tasks.Find(delegate(TaskInfo x) { return x.Id == task; }) ?? Current;
            if (t == null) return;
            StepInfo s = t.Steps.Find(delegate(StepInfo x) { return x.Id == id; });
            if (s == null)
            {
                s = new StepInfo();
                s.Id = id;
                t.Steps.Add(s);
                if (t.Steps.Count > 500) t.Steps.RemoveAt(0);
            }
            string text = J.Str(e, "text");
            if (text.Length > 0 || s.Text == null) s.Text = text;
            s.State = J.Str(e, "state", "active");
            s.Ms = J.Num(e, "ms", s.Ms);
            Raise(Topic.Tasks);
        }

        void TakeConfirm(Dictionary<string, object> e)
        {
            ConfirmInfo c = new ConfirmInfo();
            c.Id = J.Str(e, "id");
            c.Text = J.Str(e, "text");
            c.Detail = J.Str(e, "detail");
            c.Seconds = J.Num(e, "seconds", Settings.I("countdown"));
            if (c.Id.Length == 0) return;
            Confirms.RemoveAll(delegate(ConfirmInfo x) { return x.Id == c.Id; });
            Confirms.Add(c);
            Overlay("confirm", delegate(IOverlay o) { o.Confirm(c.Id, c.Text, c.Detail, c.Seconds); });
            Raise(Topic.Confirm);
        }

        static AppInfo App(Dictionary<string, object> m)
        {
            AppInfo a = new AppInfo();
            a.App = J.Str(m, "app");
            a.Exe = J.Str(m, "exe");
            a.Title = J.Str(m, "title");
            a.Pid = J.Long(m, "pid");
            a.Started = J.Long(m, "started");
            if (a.App.Length == 0) a.App = a.Program;
            return a;
        }

        void TakeList(Dictionary<string, object> e)
        {
            List<Dictionary<string, object>> items = J.Maps(e, "items");
            switch (J.Str(e, "what"))
            {
                case "apps":
                    Apps = new List<AppInfo>();
                    foreach (Dictionary<string, object> m in items) Apps.Add(App(m));
                    Raise(Topic.Apps);
                    break;
                case "mics":
                    Mics.Clear();
                    foreach (Dictionary<string, object> m in items)
                        Mics.Add(new KeyValuePair<string, string>(J.Str(m, "id"), J.Str(m, "name") + (J.Bool(m, "default") ? " (default)" : "")));
                    Raise(Topic.Mics);
                    break;
                case "models":
                    Models = new List<ModelInfo>();
                    ModelsNote = J.Str(e, "note");
                    foreach (Dictionary<string, object> m in items)
                    {
                        ModelInfo i = new ModelInfo();
                        i.Name = J.Str(m, "name");
                        i.Size = J.Num(m, "size");
                        i.Vision = J.Bool(m, "vision");
                        i.Loaded = J.Bool(m, "loaded");
                        Models.Add(i);
                    }
                    Raise(Topic.Models);
                    break;
                case "speech":
                    SpeechModels = new List<SpeechInfo>();
                    SpeechNote = J.Str(e, "note");
                    foreach (Dictionary<string, object> m in items)
                    {
                        SpeechInfo i = new SpeechInfo();
                        i.Id = J.Str(m, "id");
                        i.Name = J.Str(m, "name", i.Id);
                        i.Note = J.Str(m, "note");
                        i.State = J.Str(m, "state", "missing");
                        i.SizeMb = J.Num(m, "size_mb");
                        i.Progress = J.Num(m, "progress");
                        i.Error = J.Str(m, "error");
                        SpeechModels.Add(i);
                    }
                    Raise(Topic.Speech);
                    break;
                case "memory":
                    Memory = new List<MemoryItem>();
                    foreach (Dictionary<string, object> m in items)
                    {
                        MemoryItem i = new MemoryItem();
                        i.Kind = J.Str(m, "kind", "task");
                        i.Text = J.Str(m, "text");
                        i.At = Time(J.Num(m, "at"));
                        Memory.Add(i);
                    }
                    Raise(Topic.Memory);
                    break;
                case "history":
                    History = new List<HistoryItem>();
                    foreach (Dictionary<string, object> m in items)
                    {
                        HistoryItem i = new HistoryItem();
                        i.Title = J.Str(m, "title");
                        i.At = Time(J.Num(m, "at"));
                        i.Ms = J.Num(m, "ms");
                        i.Ok = J.Bool(m, "ok", true);
                        i.Origin = J.Str(m, "origin");
                        i.Note = J.Str(m, "note");
                        i.Mode = J.Str(m, "mode");
                        History.Add(i);
                    }
                    History.Sort(delegate(HistoryItem a, HistoryItem b) { return b.At.CompareTo(a.At); });
                    Raise(Topic.History);
                    break;
                case "notes":
                    Notes = new List<AppNotes>();
                    foreach (Dictionary<string, object> m in items)
                    {
                        AppNotes n = new AppNotes();
                        n.App = J.Str(m, "app");
                        n.Lines = J.Strings(m, "lines");
                        Notes.Add(n);
                    }
                    Raise(Topic.Notes);
                    break;
            }
        }

        void TakeSpeech(Dictionary<string, object> e)
        {
            string id = J.Str(e, "id");
            if (SpeechModels == null) SpeechModels = new List<SpeechInfo>();
            SpeechInfo m = SpeechModels.Find(delegate(SpeechInfo x) { return x.Id == id; });
            if (m == null)
            {
                m = new SpeechInfo();
                m.Id = m.Name = id;
                m.Note = "";
                SpeechModels.Add(m);
            }
            m.State = J.Str(e, "state", m.State);
            if (m.State == "cancelled")
            {
                m.State = "missing";
                if (SpeechWanted == id) SpeechWanted = null;
            }
            m.Progress = J.Num(e, "progress");
            m.Error = J.Str(e, "error");
            if (m.State == "ready" && SpeechWanted == id)
            {
                SpeechWanted = null;
                Set("stt", id); // the user downloaded it to use it
            }
            else if (m.State == "error" && SpeechWanted == id) SpeechWanted = null;
            Raise(Topic.Speech);
        }

        void TakePull(Dictionary<string, object> e)
        {
            PullInfo p = new PullInfo();
            p.Name = J.Str(e, "name", Pull != null ? Pull.Name : "");
            p.State = J.Str(e, "state", "running");
            p.Progress = J.Num(e, "progress");
            p.Error = J.Str(e, "error");
            Pull = p;
            if (p.State == "cancelled") Pull = null;
            if (p.State == "done")
            {
                Pull = null;
                // "" lets the engine pick an installed model; a named one that is not there is replaced.
                string now = Settings.S("provider");
                if (now.Length > 0 && Disclosure.Company(now) == null) Set("provider", "ollama:" + p.Name);
                if (Notice != null && Notice.Action == "model") Notice = null;
                List("models");
                if (Settings.B("onboarded")) Connect();
                Raise(Topic.Notice);
            }
            Raise(Topic.Models);
        }

        // ---- what the windows ask ----

        public TaskInfo Current { get { return Tasks.Find(delegate(TaskInfo t) { return t.Active; }); } }

        /// <summary>The planner the user chose or the brain reported: "ollama:qwen3-vl:4b".</summary>
        public string Planner { get { return Provider.Length > 0 ? Provider : Settings.S("provider"); } }

        public bool Hosted { get { return Disclosure.Company(Settings.S("provider")) != null; } }

        /// <summary>"qwen3-vl:4b on this PC", "gpt-6-luna via OpenAI".</summary>
        public string ModelLine
        {
            get
            {
                string spec = Planner;
                int at = spec.IndexOf(':');
                string name = at >= 0 ? spec.Substring(at + 1) : spec, company = Disclosure.Company(spec);
                if (name.Length == 0) return Models != null && Models.Count == 0 ? "No model yet" : "Model on this PC";
                return company == null ? name + " on this PC" : name + " via " + company;
            }
        }

        /// <summary>No model can plan yet: offer the download.</summary>
        public bool NeedsModel
        {
            get
            {
                if (Hosted) return false;
                if (Pull != null) return true;
                if (Notice != null && Notice.Action == "model") return true;
                return Models != null && Models.Count == 0 && BrainState != "starting";
            }
        }

        public List<HistoryItem> Recent(int count)
        {
            List<HistoryItem> all = AllHistory();
            return all.Count > count ? all.GetRange(0, count) : all;
        }

        /// <summary>The engine's history and this session's tasks that are not in it yet, newest first.</summary>
        public List<HistoryItem> AllHistory()
        {
            List<HistoryItem> all = History != null ? new List<HistoryItem>(History) : new List<HistoryItem>();
            foreach (TaskInfo t in Tasks)
            {
                if (!t.Over || all.Exists(delegate(HistoryItem h) { return Same(h, t); })) continue;
                HistoryItem i = new HistoryItem();
                i.Title = t.Title;
                i.At = t.Started;
                i.Ms = t.Ms;
                i.Ok = t.State == "done";
                i.Origin = t.Origin;
                i.Note = t.Note ?? "";
                i.Mode = t.Mode;
                all.Add(i);
            }
            all.Sort(delegate(HistoryItem a, HistoryItem b) { return b.At.CompareTo(a.At); });
            return all;
        }

        static bool Same(HistoryItem h, TaskInfo t)
        {
            return h.Title == t.Title && Math.Abs((h.At - t.Started).TotalSeconds) <= 10 + t.Ms / 1000;
        }

        /// <summary>The steps of a history line, when it ran in this session.</summary>
        public List<StepInfo> StepsOf(HistoryItem h)
        {
            TaskInfo t = Tasks.Find(delegate(TaskInfo x) { return Same(h, x); });
            return t != null ? t.Steps : new List<StepInfo>();
        }

        /// <summary>The word and the dot in the header and the tray.</summary>
        public string Status(out string dot)
        {
            EngineState e = Power;
            if (e == EngineState.Failed || e == EngineState.Missing) { dot = "Cutaway"; return "Not running"; }
            if (e == EngineState.Restarting || e == EngineState.Starting || e == EngineState.Off) { dot = "Hold"; return "Starting"; }
            switch (Activity)
            {
                case "listening": dot = "Canopy"; return "Listening";
                case "thinking": dot = "Canopy"; return "Thinking";
                case "working": dot = "Canopy"; return "Working";
                case "waiting": dot = "Hold"; return "Waiting for you";
                case "paused": dot = "Hold"; return "Paused";
                case "error": dot = "Cutaway"; return ActivityText.Length > 0 && ActivityText.Length <= 24 ? ActivityText : "Problem";
                case "done": dot = "Landed"; return "Done";
            }
            switch (BrainState)
            {
                case "starting": dot = "Hold"; return "Starting";
                case "retrying": dot = "Hold"; return "Reconnecting";
                case "unreachable": dot = "Cutaway"; return "Not reachable";
                case "connected":
                    if (Activity == "idle" && ActivityText.Length > 0 && ActivityText.Length <= 24) { dot = "Ink3"; return ActivityText; } // "Stopped"
                    dot = "Landed";
                    return "Ready";
                default: dot = "Ink3"; return Settings.Consent == null ? "Not set up" : "Not connected";
            }
        }
    }
}

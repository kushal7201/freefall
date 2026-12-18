// Freefall.exe --shots DIR [NAME]: every window in its important states as PNG,
// dark and light, drawn off screen with made-up data. No engine, no window is
// shown, nothing of the user's is read. NAME keeps the ones that start with it.

using System;
using System.Collections.Generic;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace Freefall.App
{
    sealed class NoHost : IPanelHost, ISettingsHost, IWelcomeHost
    {
        public void OpenSettings(string pane) { }
        public void OpenHistory() { }
        public void OpenHelp() { }
        public void Quit() { }
        public void HidePanel() { }
        public void InsertAnswer() { }
        public void OpenWelcome() { }
        public void ResetPanel() { }
        public void TestVoice() { }
        public List<string> VoiceNames() { return new List<string> { "Microsoft David Desktop", "Microsoft Zira Desktop" }; }
        public void CheckUpdates(Action<Updates.Answer> done) { }
        public void WelcomeDone() { }
    }

    static class Shots
    {
        sealed class Shot
        {
            public string Name;
            public double Width, Height; // 0: as high as its content
            public Func<ViewBase> Make;
            public Action<ViewBase> After;
        }

        static readonly List<Shot> all = new List<Shot>();

        static void Add(string name, double width, double height, Func<ViewBase> make, Action<ViewBase> after = null)
        {
            Shot s = new Shot();
            s.Name = name;
            s.Width = width;
            s.Height = height;
            s.Make = make;
            s.After = after;
            all.Add(s);
        }

        public static int Run(string folder, string only)
        {
            if (folder.Length == 0) return 2;
            Directory.CreateDirectory(folder);
            Paths.Override = Path.Combine(Path.GetTempPath(), "freefall-shots");
            Program.Pretend();
            Application app = new Application();
            app.ShutdownMode = ShutdownMode.OnExplicitShutdown;
            Theme.Start(app, true);
            List();
            foreach (bool dark in new[] { true, false })
            {
                Theme.Use(dark);
                Dictionary<string, List<BitmapSource>> sheets = new Dictionary<string, List<BitmapSource>>();
                foreach (Shot s in all)
                {
                    if (!s.Name.StartsWith(only)) continue;
                    BitmapSource image = Draw(s);
                    Save(image, Path.Combine(folder, s.Name + (dark ? "-dark" : "-light") + ".png"));
                    string group = s.Name.Split('-')[0];
                    if (!sheets.ContainsKey(group)) sheets[group] = new List<BitmapSource>();
                    sheets[group].Add(image);
                }
                foreach (KeyValuePair<string, List<BitmapSource>> g in sheets) Sheets(folder, g.Key + (dark ? "-dark" : "-light"), g.Value);
            }
            return 0;
        }

        // ---- drawing ----

        static BitmapSource Draw(Shot s)
        {
            ViewBase view = s.Make();
            Border edge = new Border();
            edge.BorderThickness = new Thickness(1);
            Ui.Paint(edge, Border.BorderBrushProperty, "HairlineStrong");
            edge.Child = view;
            using (HwndSource source = Host(edge, s.Width, s.Height > 0 ? s.Height : 1600))
            {
                Settle();
                if (s.After != null) { s.After(view); Settle(); }
                double h = s.Height > 0 ? s.Height : Natural(view);
                edge.Measure(new Size(s.Width, h));
                edge.Arrange(new Rect(0, 0, s.Width, h));
                edge.UpdateLayout();
                RenderTargetBitmap b = new RenderTargetBitmap((int)s.Width, (int)Math.Ceiling(h), 96, 96, PixelFormats.Pbgra32);
                b.Render(edge);
                b.Freeze();
                return b;
            }
        }

        /// <summary>A window that is never shown, so layout, styles and Loaded work as in the app.</summary>
        internal static HwndSource Host(Border root, double width, double height)
        {
            HwndSourceParameters p = new HwndSourceParameters("Freefall shot", (int)width, (int)height);
            p.WindowStyle = unchecked((int)0x80000000); // WS_POPUP without WS_VISIBLE
            p.ExtendedWindowStyle = (int)(Native.ExToolWindow | Native.ExNoActivate);
            p.SetPosition(-20000, 0);
            HwndSource source = new HwndSource(p);
            source.RootVisual = root;
            return source;
        }

        internal static void Settle()
        {
            Dispatcher.CurrentDispatcher.Invoke(DispatcherPriority.ApplicationIdle, (Action)delegate { });
        }

        static double Natural(ViewBase view)
        {
            PanelView panel = view as PanelView;
            if (panel != null) return panel.NaturalHeight + 2;
            double most = 0;
            foreach (DependencyObject d in Ui.Tree(view))
            {
                ScrollViewer v = d as ScrollViewer;
                if (v == null || !(v.Content is StackPanel)) continue;
                double top = v.TransformToAncestor(view).Transform(new Point(0, 0)).Y;
                FrameworkElement c = (FrameworkElement)v.Content;
                double below = view.ActualHeight - top - v.ActualHeight;
                most = Math.Max(most, top + c.DesiredSize.Height + below);
            }
            return Math.Max(200, most > 0 ? most + 2 : view.DesiredSize.Height + 2);
        }

        static void Save(BitmapSource image, string path)
        {
            PngBitmapEncoder e = new PngBitmapEncoder();
            e.Frames.Add(BitmapFrame.Create(image));
            using (FileStream f = new FileStream(path, FileMode.Create)) e.Save(f);
        }

        /// <summary>Several shots next to each other, to look at them together.</summary>
        static void Sheets(string folder, string name, List<BitmapSource> images)
        {
            const double gap = 14, most = 1600;
            int page = 1, at = 0;
            while (at < images.Count)
            {
                double w = gap, h = 0;
                int end = at;
                while (end < images.Count && (end == at || w + images[end].Width + gap <= most))
                {
                    w += images[end].Width + gap;
                    h = Math.Max(h, images[end].Height);
                    end++;
                }
                DrawingVisual v = new DrawingVisual();
                using (DrawingContext dc = v.RenderOpen())
                {
                    dc.DrawRectangle(new SolidColorBrush(Palette.Hex(Palette.Dark ? 0x3A4152 : 0xB9C3D6)), null, new Rect(0, 0, w, h + 2 * gap));
                    double x = gap;
                    for (int i = at; i < end; i++)
                    {
                        dc.DrawImage(images[i], new Rect(x, gap, images[i].Width, images[i].Height));
                        x += images[i].Width + gap;
                    }
                }
                RenderTargetBitmap b = new RenderTargetBitmap((int)w, (int)(h + 2 * gap), 96, 96, PixelFormats.Pbgra32);
                b.Render(v);
                Save(b, Path.Combine(folder, "sheet-" + name + "-" + page + ".png"));
                page++;
                at = end;
            }
        }

        // ---- made-up states ----

        internal static AppState State(params string[] lines)
        {
            Settings settings = new Settings(Path.Combine(Paths.Override, "none.json"));
            settings.Set("onboarded", true);
            settings.Consent = new List<string>();
            AppState s = new AppState(settings, null, null, null);
            Feed(s, lines);
            return s;
        }

        internal static AppState Feed(AppState s, params string[] lines)
        {
            long now = (long)(DateTime.UtcNow - new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc)).TotalSeconds;
            foreach (string line in lines)
            {
                string text = line.Replace('\'', '"'); // \' stays a quote inside a text
                for (int i = text.IndexOf("@-", StringComparison.Ordinal); i >= 0; i = text.IndexOf("@-", StringComparison.Ordinal))
                {
                    int end = i + 2;
                    while (end < text.Length && char.IsDigit(text[end])) end++;
                    text = text.Substring(0, i) + (now - long.Parse(text.Substring(i + 2, end - i - 2))) + text.Substring(end);
                }
                Dictionary<string, object> e = Json.Parse(text);
                if (e == null) throw new InvalidOperationException("bad sample: " + text);
                s.Take(e);
            }
            return s;
        }

        const string Ready = "{'ev':'ready','version':'0.3.0','pid':1}";
        const string Brain = "{'ev':'brain','state':'connected','note':'','provider':'ollama:qwen3-vl:4b-instruct','stt':'whisper:small','decider':'local','recipients':[],'voice_local':true}";
        const string Front = "{'ev':'front','app':'Notepad','exe':'notepad.exe','pid':10,'started':1,'pinned':false}";
        const string Models = "{'ev':'list','what':'models','note':'','items':[{'name':'qwen3-vl:4b-instruct','size':3300000000,'vision':true,'loaded':true},{'name':'gemma3:1b','size':815000000,'vision':false,'loaded':false}]}";
        const string History = "{'ev':'list','what':'history','items':["
            + "{'title':'open Notepad','at':@-240,'ms':900,'ok':true,'origin':'voice','note':'','mode':'background'},"
            + "{'title':'set a timer for 5 minutes','at':@-2400,'ms':300,'ok':true,'origin':'text','note':'','mode':'background'},"
            + "{'title':'find the invoice from the electricity company in my downloads','at':@-9000,'ms':41000,'ok':false,'origin':'text','note':'It ran out of steps before finishing. The **Downloads** folder has 214 files; the newest invoice is from March.','mode':'background'},"
            + "{'title':'summarize this','at':@-90000,'ms':12400,'ok':true,'origin':'live','note':'A short summary was shown.','mode':'guide'},"
            + "{'title':'turn the volume down','at':@-91000,'ms':200,'ok':true,'origin':'voice','note':'','mode':'background'},"
            + "{'title':'rename the report to final','at':@-300000,'ms':8200,'ok':true,'origin':'text','note':'','mode':'dry-run'}]}";
        const string Apps = "{'ev':'list','what':'apps','items':["
            + "{'app':'Notepad','exe':'notepad.exe','pid':10,'started':1,'title':'shopping list - Notepad'},"
            + "{'app':'Google Chrome','exe':'chrome.exe','pid':11,'started':1,'title':'Inbox (3) - Gmail'},"
            + "{'app':'File Explorer','exe':'explorer.exe','pid':12,'started':1,'title':'Downloads'},"
            + "{'app':'Excel','exe':'EXCEL.EXE','pid':13,'started':1,'title':'Budget 2026.xlsx'}]}";
        const string Speech = "{'ev':'list','what':'speech','note':'','items':["
            + "{'id':'whisper:small','name':'Whisper Small','size_mb':250,'note':'Recommended here. 99 languages.','state':'ready'},"
            + "{'id':'parakeet:v3','name':'Parakeet v3','size_mb':670,'note':'More accurate, 25 European languages.','state':'missing'},"
            + "{'id':'whisper:turbo','name':'Whisper Turbo','size_mb':1100,'note':'Accurate, but slow on this PC.','state':'missing'}]}";
        const string Mics = "{'ev':'list','what':'mics','items':[{'id':'a','name':'Microphone Array (Realtek)','default':true},{'id':'b','name':'Headset (Jabra)','default':false}]}";
        const string Memory = "{'ev':'list','what':'memory','items':[{'kind':'preference','text':'always reply in English','at':@-9000},"
            + "{'kind':'task','text':'open Notepad','at':@-240},{'kind':'task','text':'set a timer for 5 minutes','at':@-2400}]}";
        const string Notes = "{'ev':'list','what':'notes','items':[{'app':'Outlook','lines':['Sign emails with: Best, Priya','Never send, only draft']}]}";

        static string Task(string title, string state, int ms)
        {
            return "{'ev':'task','id':'1','title':'" + title + "','state':'" + state + "','origin':'text','note':'','started':@-8,'ms':" + ms + "}";
        }

        static string StepOf(int id, string text, string state, int ms)
        {
            return "{'ev':'step','task':'1','id':'" + id + "','text':'" + text + "','state':'" + state + "','ms':" + ms + "}";
        }

        static ViewBase Panel(AppState s) { return new PanelView(s, new NoHost()); }

        static AppState With(AppState s, params object[] pairs)
        {
            for (int i = 0; i + 1 < pairs.Length; i += 2) s.Settings.Set((string)pairs[i], pairs[i + 1]);
            return s;
        }

        static void List()
        {
            const double w = PanelView.Wide + 2;
            Add("panel-first", w, 0, delegate { return Panel(State(Ready, Brain, Front, Models)); });
            Add("panel-ready", w, 0, delegate { return Panel(State(Ready, Brain, Front, Models, History)); });
            Add("panel-working", w, 0, delegate
            {
                return Panel(State(Ready, Brain, Front, Models, History, "{'ev':'activity','state':'working','text':''}", Task("Search this list for Priya", "active", 8200),
                    StepOf(1, "Looked at the window", "done", 900), StepOf(2, "Clicked the search field", "done", 1100), StepOf(3, "Typed \\'Priya\\'", "done", 800),
                    StepOf(4, "Pressing Search", "active", 0)));
            });
            Add("panel-waiting", w, 0, delegate
            {
                return Panel(State(Ready, Brain, Front, Models, History, "{'ev':'activity','state':'waiting','text':''}", Task("Reply that I will be late", "active", 14000),
                    StepOf(1, "Typed the reply", "done", 2100), StepOf(2, "Press Send", "waiting", 0),
                    "{'ev':'confirm','id':'c1','text':'Send the email to Anna?','detail':'Outlook, \\'Running late\\'','seconds':15}"));
            });
            Add("panel-answer", w, 0, delegate
            {
                return Panel(State(Ready, Brain, Front, Models, History,
                    "{'ev':'answer','problem':false,'text':'## Freeze the top row\\n\\nIn Excel, rows above the **selected** one can stay in place:\\n\\n1. Click row 2.\\n2. Open the *View* tab.\\n3. Choose **Freeze Panes**, then `Freeze Top Row`.\\n\\nTo undo it, choose **Unfreeze Panes** in the same place.'}"));
            });
            Add("panel-problem", w, 0, delegate
            {
                return Panel(State(Ready, Brain, Front, Models, History,
                    "{'ev':'answer','problem':true,'text':'The model took too long, so I stopped. Try again, or pick a smaller model in Settings > Model.'}"));
            });
            Add("panel-consent", w, 0, delegate
            {
                AppState s = State(Ready, "{'ev':'brain','state':'off','note':'','provider':'','recipients':[]}", Front, Models);
                s.Settings.Consent = null;
                return Panel(Feed(s, "{'ev':'consent','recipients':[],'new':[],'text':''}"));
            });
            Add("panel-hosted", w, 0, delegate
            {
                AppState s = With(State(Ready, Front, Models, History), "provider", "openrouter:anthropic/claude-haiku-5.5");
                Feed(s, "{'ev':'brain','state':'connected','note':'','provider':'openrouter:anthropic/claude-haiku-5.5','recipients':['OpenRouter (Anthropic model)'],'voice_local':true}");
                return Panel(Feed(s, "{'ev':'consent','recipients':['OpenRouter (Anthropic model)'],'new':['OpenRouter (Anthropic model)'],'text':''}"));
            });
            Add("panel-model", w, 0, delegate
            {
                return Panel(State(Ready, "{'ev':'brain','state':'connected','note':'','provider':'','recipients':[]}", Front, "{'ev':'list','what':'models','items':[],'note':''}"));
            });
            Add("panel-download", w, 0, delegate
            {
                return Panel(State(Ready, "{'ev':'brain','state':'connected','note':'','provider':'','recipients':[]}", Front, "{'ev':'list','what':'models','items':[],'note':''}",
                    "{'ev':'pull','name':'qwen3-vl:4b-instruct','state':'running','progress':0.42,'error':''}"));
            });
            Add("panel-engine", w, 0, delegate
            {
                AppState s = State(Ready, Front, Models, History);
                s.Pretend = EngineState.Failed;
                return Panel(s);
            });
            Add("panel-restart", w, 0, delegate
            {
                AppState s = State(Ready, Front, Models, History);
                s.Pretend = EngineState.Restarting;
                return Panel(s);
            });
            Add("panel-notice", w, 0, delegate
            {
                AppState s = With(State(Ready, Brain, Front, Apps, Models, History), "capture", "app", "private_app", "notepad", "mode", "guide");
                return Panel(Feed(s, "{'ev':'notice','kind':'error','short':'No microphone sound','full':'The microphone gives no sound. Check that Windows lets desktop apps use it.','action':'voice'}"));
            });
            Add("panel-apps", w, 0, delegate { return Panel(State(Ready, Brain, Front, Apps, Models, History)); }, OpenFirstPicker);
            Add("panel-live", w, 0, delegate
            {
                AppState s = State(Ready, Brain, Front, Models, History, "{'ev':'live','on':true,'detail':'','error':''}", "{'ev':'activity','state':'listening','text':''}",
                    "{'ev':'transcript','role':'user','text':'Freefall, scroll down a page','final':true}");
                s.Talking = true;
                Feed(s, "{'ev':'level','v':0.7}");
                return Panel(s);
            });
            Add("panel-long", w, 0, delegate
            {
                AppState s = State(Ready, Brain, "{'ev':'front','app':'Visual Studio Code with a very long name','exe':'code.exe','pid':10,'started':1,'pinned':true}", Models, History,
                    "{'ev':'activity','state':'thinking','text':''}", Task("Find every invoice of last year in my downloads and put them in one folder", "active", 184000));
                for (int i = 1; i <= 11; i++) Feed(s, StepOf(i, i == 10 ? "Opened the folder with the electricity invoices of last year" : "Moved invoice " + i, i == 9 ? "failed" : "done", 1000 * i));
                s.Draft = "and then tell me how many there were, and which one was the most expensive of them all";
                return Panel(s);
            });

            foreach (string name in SettingsView.Names)
            {
                string pane = name;
                Add("settings-" + pane, 800, pane == "general" ? 600 : 0, delegate { return SettingsPane(pane, false); });
            }
            Add("settings-hosted", 800, 0, delegate
            {
                Credentials.Pretend["OPENROUTER_API_KEY"] = true;
                return SettingsPane("model", true);
            });

            Add("history-list", 800, 580, delegate { return new HistoryView(State(Ready, Brain, History)); });
            Add("history-steps", 800, 580, delegate
            {
                return new HistoryView(State(Ready, Brain, History, Task("Search this list for Priya", "active", 100), StepOf(1, "Looked at the window", "done", 900),
                    StepOf(2, "Clicked the search field", "done", 1100), StepOf(3, "Typed \\'Priya\\'", "done", 800), StepOf(4, "Pressed Search", "failed", 400),
                    "{'ev':'task','id':'1','title':'Search this list for Priya','state':'stopped','origin':'text','note':'The Search button did not react. Nothing was changed.','started':@-8,'ms':8200}"));
            });
            Add("history-empty", 800, 580, delegate { return new HistoryView(State(Ready, Brain, "{'ev':'list','what':'history','items':[]}")); });

            Add("welcome-1", 740, 680, delegate { return Welcome(0, State(Ready)); });
            Add("welcome-1done", 740, 680, delegate { return Welcome(0, State(Ready)); }, delegate(ViewBase v)
            {
                Click(v, "welcome-look");
                Feed(Last, Task("scroll down", "active", 0), StepOf(1, "Would scroll down 3 notches", "done", 40), Task("scroll down", "done", 60));
            });
            Add("welcome-2", 740, 680, delegate { return Welcome(1, State(Ready, Models)); });
            Add("welcome-2none", 740, 680, delegate
            {
                return Welcome(1, State(Ready, "{'ev':'list','what':'models','items':[],'note':'Ollama is running. No model is installed yet.'}",
                    "{'ev':'pull','name':'qwen3-vl:4b-instruct','state':'running','progress':0.18,'error':''}"));
            });
            Add("welcome-3", 740, 680, delegate { return Welcome(2, Fresh(State(Ready))); });
            Add("welcome-3private", 740, 680, delegate { return Welcome(2, Fresh(With(State(Ready, Apps), "capture", "app", "private_app", "chrome"))); });
            Add("welcome-4", 740, 680, delegate { return Welcome(3, State(Ready, Brain, Speech)); });
            Add("welcome-4none", 740, 680, delegate { return Welcome(3, State(Ready, Brain, Speech.Replace("ready", "missing"), "{'ev':'speech','id':'whisper:small','state':'installing','progress':0.63,'error':''}")); });
            Add("welcome-5", 740, 680, delegate { return Welcome(4, State(Ready, Brain)); });
            Add("welcome-5done", 740, 680, delegate { return Welcome(4, State(Ready, Brain)); }, delegate(ViewBase v)
            {
                Click(v, "welcome-try");
                Feed(Last, Task("open Notepad", "active", 0), StepOf(1, "Opened Notepad", "done", 640), Task("open Notepad", "done", 700));
            });

            Add("help-all", 640, 0, delegate { return new HelpView(State(Ready), delegate { }); });
            Add("help-search", 640, 420, delegate { return new HelpView(State(Ready), delegate { }); }, delegate(ViewBase v) { ((HelpView)v).Search("volume"); });
            Add("help-none", 640, 420, delegate { return new HelpView(State(Ready), delegate { }); }, delegate(ViewBase v) { ((HelpView)v).Search("bake a cake"); });
            Add("toast", ToastView.Wide, 0, delegate { return new ToastView("the oven", 1200, delegate { }, delegate { }); });
        }

        /// <summary>Every view once, for Check.cs.</summary>
        internal static IEnumerable<KeyValuePair<string, ViewBase>> Views()
        {
            if (all.Count == 0) List();
            foreach (Shot s in all) yield return new KeyValuePair<string, ViewBase>(s.Name, s.Make());
        }

        static AppState Last;

        static ViewBase Welcome(int step, AppState s)
        {
            Last = s;
            s.Settings.Set("onboarded", false);
            return new WelcomeView(s, new NoHost(), step);
        }

        static AppState Fresh(AppState s)
        {
            s.Settings.Consent = null;
            return s;
        }

        static ViewBase SettingsPane(string pane, bool hosted)
        {
            AppState s = State(Ready, Brain, Front, Models, History, Apps, Speech, Mics, Memory, Notes);
            if (pane == "privacy") With(s, "capture", "app", "private_app", "chrome");
            if (hosted) With(s, "provider", "openrouter:anthropic/claude-haiku-5.5");
            if (pane == "voice") Feed(s, "{'ev':'speech','id':'parakeet:v3','state':'installing','progress':0.37,'error':''}");
            SettingsView v = new SettingsView(s, new NoHost());
            v.Select(pane);
            return v;
        }

        static void OpenFirstPicker(ViewBase v)
        {
            foreach (DependencyObject d in Ui.Tree(v))
            {
                Picker p = d as Picker;
                if (p == null) continue;
                p.Open();
                return;
            }
        }

        static void Click(ViewBase v, string id)
        {
            foreach (DependencyObject d in Ui.Tree(v))
            {
                Button b = d as Button;
                if (b == null || System.Windows.Automation.AutomationProperties.GetAutomationId(b) != id) continue;
                b.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                return;
            }
            throw new InvalidOperationException("no button " + id);
        }
    }
}

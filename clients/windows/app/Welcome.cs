// The first run, five pages: see it work, a model, what stays here (a yes is
// needed), voice, a real try. It comes back to the page it was closed on, and
// can be opened again from Settings > General.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace Freefall.App
{
    interface IWelcomeHost
    {
        void OpenSettings(string pane);
        /// <summary>The pages are done: connect and show the panel.</summary>
        void WelcomeDone();
    }

    /// <summary>One small request on a page, and what came of it.</summary>
    sealed class Trial
    {
        const double PatienceSeconds = 30;
        readonly AppState state;
        readonly Action changed;
        readonly DispatcherTimer patience = new DispatcherTimer(DispatcherPriority.Background);
        TaskInfo before;
        bool watching;

        public TaskInfo Task;
        /// <summary>Why nothing came of it, in words for the page; empty while all is well.</summary>
        public string Problem = "";
        public bool Running { get { return watching && Problem.Length == 0 && (Task == null || !Task.Over); } }

        public Trial(AppState state, Action changed)
        {
            this.state = state;
            this.changed = changed;
            patience.Interval = TimeSpan.FromSeconds(PatienceSeconds);
            patience.Tick += delegate { Stop("Freefall is still getting ready. Go on, and try it again on the last page."); };
        }

        public void Ask(string text, bool dry)
        {
            Watch();
            patience.Stop();
            patience.Start();
            state.Ask(text, dry);
            changed();
        }

        /// <summary>Waits for the next task, whoever starts it (the talk keys).</summary>
        public void Watch()
        {
            before = state.Tasks.Count > 0 ? state.Tasks[0] : null;
            Task = null;
            Problem = "";
            watching = true;
        }

        void Stop(string problem)
        {
            patience.Stop();
            Problem = problem;
            changed();
        }

        public void Changed(Topic topics)
        {
            if (!watching) return;
            if ((topics & Topic.Tasks) != 0)
            {
                if (Task == null && state.Tasks.Count > 0 && state.Tasks[0] != before) Task = state.Tasks[0];
                if (Task != null) { patience.Stop(); changed(); }
            }
            if (Task != null || Problem.Length > 0) return;
            if ((topics & Topic.Consent) != 0 && state.Consent != null)
                Stop("This needs your yes first: that is page 3. You can try it again on the last page.");
            else if ((topics & Topic.Notice) != 0 && state.Notice != null && state.Notice.Kind == "error") Stop(state.Notice.Full);
            else if ((topics & Topic.Answer) != 0 && state.Answer != null && state.AnswerIsProblem) Stop(state.Answer);
            else if ((topics & Topic.Connection) != 0)
            {
                Trouble t = state.Connection();
                if (t != null && !t.Busy) Stop(t.Text);
            }
        }

        public void End() { patience.Stop(); watching = false; }
    }

    /// <summary>The sky band with a small picture; everything on it is also said in text.</summary>
    sealed class WelcomeArt : FrameworkElement, IDrawn
    {
        static readonly int[] Day = { 0xA9C6F2, 0xD3DCEF, 0xF8D9C2, 0xF6BE9E }, Dusk = { 0x121A33, 0x1E2747, 0x3B2E4A, 0x5A3542 };
        readonly string scene;
        /// <summary>0: before, 1: after the try worked.</summary>
        public bool Done;
        public List<string> Recipients = new List<string>();
        public string OneApp = "";

        public WelcomeArt(string scene)
        {
            this.scene = scene;
            Height = 112;
            ClipToBounds = true;
        }

        protected override void OnRender(DrawingContext dc)
        {
            LinearGradientBrush sky = new LinearGradientBrush();
            sky.StartPoint = new Point(0, 0);
            sky.EndPoint = new Point(0, 1);
            int[] stops = Palette.Dark ? Dusk : Day;
            for (int i = 0; i < stops.Length; i++) sky.GradientStops.Add(new GradientStop(Palette.Hex(stops[i]), i / 3.0));
            dc.DrawRectangle(sky, null, new Rect(0, 0, ActualWidth, ActualHeight));
            double mid = ActualWidth / 2;
            if (scene == "look")
            {
                Paper(dc, mid - 150, 16, 240, 160, "Any app");
                double up = Done ? 14 : 0;
                for (int i = 0; i < 7; i++)
                {
                    double y = 52 + i * 15 - up;
                    if (y > 44) Line(dc, mid - 134, y, i % 3 == 2 ? 120 : i % 2 == 0 ? 190 : 160);
                }
                TheDrop(dc, mid + 62, 48, 52);
                if (Done) Pill(dc, mid + 108, 78, "Would scroll down");
            }
            else if (scene == "share")
            {
                bool one = OneApp.Length > 0;
                if (one)
                {
                    Black(dc, mid - 236, 8, 130, 66);
                    Black(dc, mid - 90, 50, 110, 54);
                }
                Paper(dc, mid - 190, 14, 170, 84, one ? OneApp : "Your screen");
                for (int i = 0; i < 3; i++) Line(dc, mid - 176, 50 + i * 14, i == 1 ? 100 : 138);
                for (int i = 0; i < 5; i++) dc.DrawEllipse(Brushes.White, null, new Point(mid + 6 + i * 13, 57), 2.5, 2.5);
                if (Recipients.Count == 0) Chip(dc, mid + 84, 41, "This PC only", true);
                else for (int i = 0; i < Recipients.Count && i < 3; i++) Chip(dc, mid + 84, (112 - Math.Min(3, Recipients.Count) * 35) / 2.0 + i * 35, Recipients[i], false);
            }
            else
            {
                Paper(dc, mid - 150, 16, 250, 160, Done ? "Untitled - Notepad" : "Your apps");
                if (Done) Line(dc, mid - 134, 54, 2); else for (int i = 0; i < 3; i++) Tile(dc, mid - 134 + i * 46, 56);
                TheDrop(dc, mid + 66, 48, 52);
            }
        }

        static readonly SolidColorBrush Ink = new SolidColorBrush(Palette.Hex(0x15171C));

        static void Paper(DrawingContext dc, double x, double y, double w, double h, string title)
        {
            dc.DrawRoundedRectangle(new SolidColorBrush(Palette.Fade(Colors.Black, 0.10)), null, new Rect(x - 1, y + 3, w + 2, h), 10, 10);
            dc.DrawRoundedRectangle(Brushes.White, null, new Rect(x, y, w, h), 9, 9);
            Words(dc, x + 16, y + 9, title, 11.5, Ink);
            Pen grey = new Pen(new SolidColorBrush(Palette.Hex(0x8C919C)), 1);
            double r = x + w - 14, t = y + 16;
            dc.DrawLine(grey, new Point(r - 4, t - 4), new Point(r + 4, t + 4));
            dc.DrawLine(grey, new Point(r + 4, t - 4), new Point(r - 4, t + 4));
            dc.DrawRectangle(null, grey, new Rect(r - 24.5, t - 3.5, 7, 7));
        }

        static void Black(DrawingContext dc, double x, double y, double w, double h)
        {
            dc.DrawRoundedRectangle(new SolidColorBrush(Palette.Fade(Colors.Black, 0.82)), null, new Rect(x, y, w, h), 9, 9);
        }

        static void Line(DrawingContext dc, double x, double y, double w)
        {
            dc.DrawRoundedRectangle(new SolidColorBrush(Palette.Fade(Colors.Black, w < 5 ? 0.8 : 0.11)), null, new Rect(x, y, w, w < 5 ? 14 : 6), w < 5 ? 1 : 3, w < 5 ? 1 : 3);
        }

        static void Tile(DrawingContext dc, double x, double y)
        {
            dc.DrawRoundedRectangle(new SolidColorBrush(Palette.Fade(Colors.Black, 0.08)), null, new Rect(x, y, 36, 36), 8, 8);
        }

        static void TheDrop(DrawingContext dc, double x, double y, double size)
        {
            dc.PushTransform(new TranslateTransform(x, y));
            DropShape.Draw(dc, size, Palette.Hex(0xFF8F61), Palette.Hex(0xFF6233), Palette.Hex(0xE34A1C), Brushes.White, 3, true);
            dc.Pop();
        }

        static void Pill(DrawingContext dc, double x, double y, string text)
        {
            double w = Measure(text, 12).Width;
            dc.DrawRoundedRectangle(new SolidColorBrush(Palette.Hex(0xC93C12)), null, new Rect(x, y, w + 22, 25), 12.5, 12.5);
            Words(dc, x + 11, y + 4, text, 12, Brushes.White);
        }

        static void Chip(DrawingContext dc, double x, double y, string text, bool on)
        {
            double w = Measure(text, 13).Width;
            dc.DrawRoundedRectangle(Brushes.White, on ? new Pen(new SolidColorBrush(Palette.Hex(0xC93C12)), 2) : null, new Rect(x, y, w + 28, 31), 15.5, 15.5);
            Words(dc, x + 14, y + 6, text, 13, Ink);
        }

        static FormattedText Measure(string text, double size)
        {
            return new FormattedText(text, CultureInfo.InvariantCulture, FlowDirection.LeftToRight,
                new Typeface(Theme.Sans, FontStyles.Normal, FontWeights.SemiBold, FontStretches.Normal), size, Ink, 1);
        }

        static void Words(DrawingContext dc, double x, double y, string text, double size, Brush brush)
        {
            FormattedText t = Measure(text, size);
            t.SetForegroundBrush(brush);
            dc.DrawText(t, new Point(x, y));
        }
    }

    sealed class WelcomeView : ViewBase
    {
        const string FirstWords = "scroll down", RealWords = "open Notepad";
        const double MicTestSeconds = 8;
        static readonly string[] Tabs = { "First look", "Model", "Privacy", "Voice", "Try it" };

        readonly AppState state;
        readonly IWelcomeHost host;
        readonly StackPanel pills = Ui.Row(), content = new StackPanel(), page = new StackPanel();
        readonly Border heroPlace = new Border();
        readonly TextBlock title = Ui.Text("", 27, "Ink", true), subtitle = Ui.Text("", 14.5, "Ink2"), footnote = Ui.Text("", Theme.Callout, "Ink2");
        readonly Button back, skip, next;
        readonly Trial look, real, spoken;
        readonly ScrollViewer scroll = new ScrollViewer();
        readonly DispatcherTimer micTest = new DispatcherTimer(DispatcherPriority.Background);
        Pane pane = new Pane();
        WelcomeArt art;
        LevelMeter meter;
        bool testing, heard;
        Action<double> onLevel;
        public int Step { get; private set; }

        public WelcomeView(AppState state, IWelcomeHost host, int step)
        {
            this.state = state;
            this.host = host;
            for (int i = 0; i < 5; i++) RowDefinitions.Add(new RowDefinition { Height = i == 3 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
            Grid bar = ShellWindow.TitleBar(null, Ui.Row(new DropMark(21), Ui.At(Ui.Line("Freefall", 14.5, "Ink", true), 7, 0, 0, 1)));
            Children.Add(bar);

            Border track = new Border();
            track.CornerRadius = new CornerRadius(16);
            track.Padding = new Thickness(3);
            track.HorizontalAlignment = HorizontalAlignment.Center;
            track.Margin = new Thickness(0, 0, 0, 12);
            Ui.Paint(track, Border.BackgroundProperty, "Sunken");
            track.Child = pills;
            SetRow(track, 1);
            Children.Add(track);
            SetRow(heroPlace, 2);
            Children.Add(heroPlace);

            Ui.Name(title, null, "welcome-title");
            AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level1);
            Ui.Live(title);
            content.Children.Add(title);
            content.Children.Add(Ui.At(subtitle, 0, 5, 0, 16));
            content.Children.Add(page);
            content.Margin = new Thickness(44, 18, 32, 18);
            scroll.VerticalScrollBarVisibility = ScrollBarVisibility.Visible; // its room is always kept, so nothing jumps
            scroll.Focusable = false;
            scroll.Content = content;
            SetRow(scroll, 3);
            Children.Add(scroll);

            back = Ui.Button("Link", Ui.IconText(Glyphs.Left, "Back", "Ink2"), "welcome-back", delegate { Go(Step - 1); });
            Ui.Name(back, "Back");
            skip = Ui.Button("Link", "Skip", "welcome-skip", delegate { Go(Step + 1); });
            next = Ui.Button("Primary", "Continue", "welcome-next", Next);
            foreach (Button b in new[] { back, skip, next }) { b.Height = 36; b.FontSize = 13.5; }
            next.Padding = new Thickness(22, 0, 22, 0);
            next.IsDefault = true;
            skip.Padding = back.Padding = new Thickness(12, 0, 12, 0);
            footnote.VerticalAlignment = VerticalAlignment.Center;
            footnote.TextAlignment = TextAlignment.Right;
            footnote.Margin = new Thickness(14, 0, 14, 0);
            Ui.Name(footnote, null, "welcome-footnote");
            DockPanel buttons = new DockPanel();
            DockPanel.SetDock(back, Dock.Left);
            DockPanel.SetDock(next, Dock.Right);
            DockPanel.SetDock(skip, Dock.Right);
            buttons.Children.Add(back);
            buttons.Children.Add(next);
            buttons.Children.Add(skip);
            buttons.Children.Add(footnote);
            buttons.Margin = new Thickness(32, 12, 32, 14);
            StackPanel foot = Ui.Column(Ui.Hairline(), buttons);
            SetRow(foot, 4);
            Children.Add(foot);

            look = new Trial(state, delegate { if (Step == 0) pane.Changed(Topic.Tasks); });
            real = new Trial(state, delegate { if (Step == 4) pane.Changed(Topic.Tasks); });
            spoken = new Trial(state, delegate { if (Step == 3) pane.Changed(Topic.Tasks); });
            micTest.Interval = TimeSpan.FromSeconds(MicTestSeconds);
            micTest.Tick += delegate { EndMicTest(); };
            state.Changed += Changed;
            Show(step);
        }

        public void Detach()
        {
            EndMicTest();
            look.End();
            real.End();
            spoken.End();
            state.Changed -= Changed;
        }

        void Changed(Topic topics)
        {
            look.Changed(topics);
            real.Changed(topics);
            spoken.Changed(topics);
            if ((topics & Topic.Level) != 0 && onLevel != null) onLevel(state.MicLevel);
            pane.Changed(topics);
            Footer();
        }

        // ---- moving ----

        void Go(int step)
        {
            if (step < 0) return;
            EndMicTest();
            if (step > 4)
            {
                state.Set("onboarded", true);
                state.Set("welcome_step", 0);
                host.WelcomeDone();
                return;
            }
            // Nothing after the privacy page is reached without a yes.
            if (step > 2 && !Covered) step = 2;
            if (!state.Settings.B("onboarded"))
            {
                state.Set("welcome_step", step);
                state.SaveNow(); // closed or cut off now, it comes back to this page
            }
            Show(step);
        }

        List<string> Who
        {
            get
            {
                if (state.Consent != null) return state.Consent.Recipients;
                List<string> who = new List<string>(state.Recipients);
                string planner = Disclosure.Company(state.Settings.S("provider"));
                if (planner != null && !who.Contains(planner)) who.Insert(0, planner);
                return who;
            }
        }

        bool Covered { get { return state.Consent == null && state.ConsentCovers(Who); } }

        void Next()
        {
            if (Step == 2 && !Covered)
            {
                state.Accept(Who);
                state.Connect(); // the first real request then finds everything warm
            }
            Go(Step + 1);
        }

        void Footer()
        {
            Ui.Show(back, Step > 0);
            Ui.Show(skip, Step == 1 || Step == 3);
            next.Content = Step == 2 && !Covered ? "I understand" : Step == 4 ? "Done" : "Continue";
            Ui.Name(next, (string)next.Content);
            bool pick = state.Settings.S("capture") == "app" && state.Settings.S("private_app").Length == 0;
            next.IsEnabled = !(Step == 2 && pick);
            string note = "";
            if (Step == 1 && state.Models != null && state.Models.Count == 0 && !state.Hosted)
                note = state.Pull != null && state.Pull.State == "running" ? "The download goes on while you continue." : "Without a model only simple commands work.";
            if (Step == 2 && pick) note = "Pick the app to share first.";
            footnote.Text = note;
        }

        void Show(int step)
        {
            Step = step;
            pills.Children.Clear();
            for (int i = 0; i < Tabs.Length; i++) pills.Children.Add(Pill(i));
            Ui.Name(pills, "Step " + (step + 1) + " of 5: " + Tabs[step], "welcome-progress");
            page.Children.Clear();
            onLevel = null;
            meter = null;
            pane = new Pane();
            page.Children.Add(pane);
            art = null;
            switch (step)
            {
                case 0: LookPage(); break;
                case 1: ModelPage(); break;
                case 2: PrivacyPage(); break;
                case 3: VoicePage(); break;
                default: TryPage(); break;
            }
            heroPlace.Child = art;
            scroll.ScrollToTop();
            Footer();
            Ui.Announce(title);
        }

        UIElement Pill(int i)
        {
            bool now = i == Step, done = i < Step;
            TextBlock number = Ui.Line((i + 1).ToString(CultureInfo.InvariantCulture), Theme.Callout, now ? "OnAction" : "Ink2", true),
                      word = Ui.Line(Tabs[i], Theme.Callout, now ? "OnAction" : "Ink2", now);
            FrameworkElement lead = done ? (FrameworkElement)new Icon(Glyphs.Check, 10, "Ink2") : number;
            Border b = new Border();
            b.CornerRadius = new CornerRadius(13);
            b.Padding = new Thickness(11, 4, 12, 5);
            if (now) Ui.Paint(b, Border.BackgroundProperty, "Action");
            b.Child = Ui.Row(lead, Ui.At(word, 6, 0, 0, 0));
            return b;
        }

        void Words(string big, string small)
        {
            title.Text = big;
            subtitle.Text = small;
        }

        // ---- 1. See it work first ----

        void LookPage()
        {
            Words("See it work first", "No model, no account, nothing to set up. Ask for something small and watch what it would do.");
            art = new WelcomeArt("look");
            Button go = Ui.Button("Secondary", Ui.IconText(Glyphs.Play, "Try \u201C" + FirstWords + "\u201D", "Accent"), "welcome-look", delegate { look.Ask(FirstWords, true); });
            go.Height = 36;
            go.HorizontalAlignment = HorizontalAlignment.Left;
            pane.Children.Add(go);
            StackPanel came = new StackPanel();
            pane.Children.Add(Ui.At(came, 0, 14, 0, 0));
            pane.On(Topic.Tasks, delegate
            {
                go.IsEnabled = !look.Running;
                bool done = look.Task != null && look.Task.State == "done";
                art.Done = done;
                art.InvalidateVisual();
                ((TextBlock)((StackPanel)go.Content).Children[1]).Text = look.Task != null ? "Try it again" : "Try \u201C" + FirstWords + "\u201D";
                Ui.Name(go, look.Task != null ? "Try it again" : "Try " + FirstWords);
                Result(came, look, done ? "Those are the steps it would take. This was a dry run: nothing moved." : "");
            });
            pane.Children.Add(Ui.At(Ui.Text("Simple commands like this one run at once, on this PC. For everything else a model plans the steps: that is the next page.",
                Theme.Body, "Ink2"), 0, 16, 0, 0));
        }

        /// <summary>The steps of a try as a small timeline, and one sentence about it.</summary>
        void Result(StackPanel to, Trial t, string sentence)
        {
            to.Children.Clear();
            if (t.Problem.Length > 0)
            {
                TextBlock why = Ui.Text(t.Problem, Theme.Body, "Ink");
                Ui.Name(why, null, "welcome-problem");
                to.Children.Add(Ui.Notice(why, "Hold"));
                return;
            }
            if (t.Task == null)
            {
                if (t.Running) to.Children.Add(Ui.Card(StepLine("Starting Freefall on this PC", "active", "")));
                return;
            }
            StackPanel lines = new StackPanel();
            foreach (StepInfo s in t.Task.Steps) lines.Children.Add(StepLine(s.Text, s.State, s.Ms > 0 ? Ui.Seconds(s.Ms) : ""));
            if (t.Task.Steps.Count == 0) lines.Children.Add(StepLine(t.Task.Title, t.Task.Over ? (t.Task.State == "done" ? "done" : "failed") : "active", ""));
            to.Children.Add(Ui.Card(lines, 13));
            if (t.Task.State == "stopped" && !string.IsNullOrEmpty(t.Task.Note)) sentence = t.Task.Note;
            if (sentence.Length == 0) return;
            TextBlock words = Ui.Text(sentence, Theme.Body, "Ink", true);
            Ui.Name(words, null, "welcome-result");
            Ui.Live(words);
            to.Children.Add(Ui.At(words, 0, 10, 0, 0));
            Ui.Announce(words);
        }

        static UIElement StepLine(string text, string how, string after)
        {
            TextBlock words = Ui.Line(text, Theme.Body, "Ink", how == "active"), time = Ui.Line(after, Theme.Caption, "Ink3");
            Ui.Name(words, text + ", " + StepGlyph.Word(how), "welcome-step");
            DockPanel d = new DockPanel();
            StepGlyph g = new StepGlyph(how);
            DockPanel.SetDock(g, Dock.Left);
            DockPanel.SetDock(time, Dock.Right);
            d.Children.Add(g);
            d.Children.Add(time);
            d.Children.Add(Ui.At(words, 10, 0, 0, 1));
            d.Height = 26;
            return d;
        }

        // ---- 2. The model ----

        void ModelPage()
        {
            Words("A model on this PC", "It plans every step. It runs here with Ollama: free, private, no account.");
            state.List("models");
            StackPanel downloads = new StackPanel(), installed = new StackPanel();
            pane.Section("Installed");
            StackPanel have = pane.Place();
            pane.On(Topic.Models | Topic.Settings | Topic.Connection, delegate { ModelRows.Installed(state, have); });
            pane.Section("Download");
            StackPanel get = pane.Place();
            pane.On(Topic.Models, delegate { ModelRows.Downloads(state, get); });
            pane.Words("A download is large and can take a while; it goes on in the background. "
                + "Other models, and hosted providers for those who want one, are in Settings > Model.");
        }

        // ---- 3. What stays here ----

        void PrivacyPage()
        {
            art = new WelcomeArt("share");
            TextBlock text = Ui.Text("", 14.5, "Ink");
            text.LineHeight = 22;
            Ui.Name(text, null, "welcome-disclosure");
            TextBlock fresh = Ui.Text("", Theme.Body, "Ink", true);
            Border accent = new Border();
            accent.Width = 4;
            accent.CornerRadius = new CornerRadius(2);
            Ui.Paint(accent, Border.BackgroundProperty, "Action");
            DockPanel quote = new DockPanel();
            DockPanel.SetDock(accent, Dock.Left);
            quote.Children.Add(accent);
            quote.Children.Add(Ui.At(Ui.Column(text, Ui.At(fresh, 0, 8, 0, 0)), 14, 0, 0, 0));
            pane.Children.Add(Ui.Card(quote, 15));

            Segments share = new Segments("Share", "welcome-capture");
            share.Add("screen", "Whole screen");
            share.Add("app", "Private mode: one app");
            share.Width = 320;
            share.HorizontalAlignment = HorizontalAlignment.Left;
            share.Picked += delegate(string v) { state.Set("capture", v); };
            Picker app = new Picker("App to share", "welcome-private-app");
            app.Width = 200;
            app.Margin = new Thickness(12, 0, 0, 0);
            app.Opening += delegate { state.List("apps"); };
            app.Picked += delegate(string v) { state.Set("private_app", v); };
            pane.Children.Add(Ui.At(Ui.Row(share, app), 0, 16, 0, 0));
            TextBlock hint = Ui.Text("", Theme.Callout, "Ink2");
            pane.Children.Add(Ui.At(hint, 0, 8, 0, 0));
            state.List("apps");
            pane.On(Topic.Settings | Topic.Connection | Topic.Consent | Topic.Apps, delegate
            {
                List<string> who = Who;
                bool one = state.Settings.S("capture") == "app";
                string program = state.Settings.S("private_app");
                Words(who.Count == 0 ? "What stays on this PC: everything" : "What is sent, and to whom", "Nothing is looked at, heard or sent before you agree.");
                text.Text = state.Consent != null && state.Consent.Text.Length > 0 ? state.Consent.Text
                    : Disclosure.FirstRun(who, state.VoiceLocal, state.Settings.B("memory"));
                string added = state.Consent != null && state.Settings.Consent != null ? Disclosure.New(state.Consent.New) : "";
                fresh.Text = added;
                Ui.Show(fresh, added.Length > 0);
                share.Value = one ? "app" : "screen";
                Ui.Show(app, one);
                List<Choice> all = new List<Choice>();
                foreach (AppInfo a in AppChoices.ByProgram(state, program)) all.Add(new Choice(a.Program, a.App, a.Title));
                app.Set(all, program, program.Length == 0 ? "Pick an app" : AppChoices.Title(state, program));
                hint.Text = one ? "Only its windows are seen. Everything else is blacked out, and Freefall acts in that app only."
                    : Disclosure.PrivateHint + " Turn it on here or later in Settings > Privacy.";
                art.Recipients = who;
                art.OneApp = one ? (program.Length > 0 ? AppChoices.Title(state, program) : "One app") : "";
                art.InvalidateVisual();
            });
        }

        // ---- 4. Voice ----

        void VoicePage()
        {
            string key = state.Settings.S("talk_key");
            Words("Talk to it", key.Length > 0 ? "Hold " + Keys.Words(key) + " in any app, say what you want, let go." : "Click the microphone in the panel and say what you want.");
            state.List("speech");
            pane.Section("Speech to text, on this PC");
            StackPanel models = pane.Place();
            pane.On(Topic.Speech | Topic.Settings | Topic.Connection, delegate { SpeechRows.Fill(state, models); });
            pane.Words("Downloaded once, used here: your voice goes nowhere. You can skip this and type instead.");

            pane.Section("Your microphone");
            meter = new LevelMeter();
            TextBlock says = Ui.Text("", Theme.Callout, "Ink2");
            Ui.Name(says, null, "welcome-mic-result");
            Ui.Live(says);
            Button test = Ui.Button("Secondary", "Test", "welcome-mic-test", delegate { if (testing) EndMicTest(); else StartMicTest(); });
            StackPanel words = Ui.Column(Ui.Text("Say something", Theme.Body, "Ink"), Ui.At(says, 0, 2, 0, 0));
            words.VerticalAlignment = VerticalAlignment.Center;
            pane.Row(Ui.Split(words, Ui.At(meter, 12, 0, 0, 0), Ui.At(test, 14, 0, 0, 0)));
            onLevel = delegate(double v)
            {
                if (!testing && state.Activity != "listening") v = 0;
                meter.Level = v;
                if (v > 0.12 && testing && !heard) { heard = true; pane.Changed(Topic.Activity); }
            };
            pane.On(Topic.Activity, delegate
            {
                test.Content = testing ? "Stop" : "Test";
                Ui.Name(test, testing ? "Stop the microphone test" : "Test the microphone");
                string now = testing ? (heard ? "I can hear you." : "Listening. Nothing is kept.")
                    : heard ? "Your microphone works." : "Checks that Freefall can hear you. Nothing is kept.";
                if (says.Text == now) return;
                says.Text = now;
                Ui.Announce(says);
            });

            StackPanel keys = Ui.Row(Ui.Line("Hold", Theme.Body, "Ink"), Ui.At(Ui.Keycaps(key), 7, 0, 7, 0), Ui.Line("and say \u201Cwhat can you do?\u201D", Theme.Body, "Ink"));
            TextBlock came = Ui.Text("", Theme.Callout, "Ink2");
            Ui.Name(came, null, "welcome-talk-result");
            Ui.Live(came);
            FrameworkElement practice = pane.Row(Ui.Column(keys, Ui.At(came, 0, 4, 0, 0)));
            spoken.Watch();
            pane.On(Topic.Activity | Topic.Tasks | Topic.Speech | Topic.Settings, delegate
            {
                bool ready = state.SpeechModels != null && state.SpeechModels.Exists(delegate(SpeechInfo m) { return m.State == "ready"; });
                Ui.Show(practice, ready && key.Length > 0);
                if (!ready) return;
                came.Text = spoken.Task != null ? "Heard: \u201C" + spoken.Task.Title + "\u201D"
                    : testing ? "After the test." : state.Activity == "listening" ? "Listening. Let go when you are done."
                    : state.Activity == "thinking" ? "Turning your voice into text" : "Then let go. This one is for real: it answers.";
                Ui.Paint(came, TextBlock.ForegroundProperty, spoken.Task != null ? "OkText" : "Ink2");
            });
            pane.Children.Add(Ui.At(Ui.Text("No sound? Windows may keep apps off the microphone: Settings > Privacy > Microphone.", Theme.Callout, "Ink2"), 5, 8, 5, 0));
        }

        void StartMicTest()
        {
            testing = true;
            heard = false;
            state.Talk(true);
            micTest.Stop();
            micTest.Start();
            pane.Changed(Topic.Activity);
        }

        void EndMicTest()
        {
            if (!testing) return;
            testing = false;
            micTest.Stop();
            state.Stop(); // not "talk off": what was said is thrown away, not asked
            if (meter != null) meter.Level = 0;
            pane.Changed(Topic.Activity);
        }

        // ---- 5. Try it ----

        void TryPage()
        {
            Words("Try it", "A real one this time. Freefall asks before it sends, deletes or pays, and Esc twice stops it.");
            art = new WelcomeArt("try");
            Button go = Ui.Button("Secondary", Ui.IconText(Glyphs.Play, "Try \u201C" + RealWords + "\u201D", "Accent"), "welcome-try", delegate { real.Ask(RealWords, false); });
            go.Height = 36;
            go.HorizontalAlignment = HorizontalAlignment.Left;
            pane.Children.Add(go);
            StackPanel came = new StackPanel();
            pane.Children.Add(Ui.At(came, 0, 10, 0, 0));
            pane.On(Topic.Tasks, delegate
            {
                go.IsEnabled = !real.Running;
                bool done = real.Task != null && real.Task.State == "done";
                art.Done = done;
                art.InvalidateVisual();
                Ui.Name(go, "Try " + RealWords);
                Result(came, real, done ? "Done. Your pointer never moved." : "");
            });
            TextBlock note = Ui.Text("", Theme.Callout, "Ink2");
            Segments mode = new Segments("Mode", "welcome-mode");
            foreach (string m in new[] { "dry-run", "background", "guide" }) mode.Add(m, Modes.Title(m), Modes.Note(m));
            mode.Picked += delegate(string v) { state.Set("mode", v); };
            mode.Width = 330;
            mode.HorizontalAlignment = HorizontalAlignment.Left;
            pane.Section("How it works");
            pane.Row(Ui.Column(mode, Ui.At(note, 2, 7, 0, 0)));
            pane.On(Topic.Settings, delegate
            {
                mode.Value = state.Settings.S("mode");
                note.Text = Modes.Note(state.Settings.S("mode"));
            });
            pane.Section("From now on");
            CheckBox login = null;
            login = Ui.Switch("Open Freefall when I sign in", null, "welcome-login", LoginItem.On, delegate(bool on)
            {
                LoginItem.On = on;
                login.IsChecked = LoginItem.On;
            });
            pane.Row(login);
            CheckBox memory = Ui.Switch("Remember my recent tasks", "Kept on this PC. A short summary goes to the model with each request.", "welcome-memory",
                state.Settings.B("memory"), delegate(bool on) { state.Set("memory", on); });
            pane.Row(memory);
            string open = state.Settings.S("open_key");
            if (open.Length > 0)
                pane.Row(Ui.Row(Ui.Keycaps(open), Ui.At(Ui.Line("opens Freefall from any app", Theme.Body, "Ink"), 9, 0, 0, 1)));
        }
    }

    sealed class WelcomeWindow : ShellWindow
    {
        public WelcomeWindow(AppState state, IWelcomeHost host, int step)
            : base(state, "Welcome to Freefall", new WelcomeView(state, host, step), 740, 680, 620, 420)
        {
            Closed += delegate { ((WelcomeView)View).Detach(); };
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            // Esc closes nothing here: the pages come back where they were left anyway.
        }
    }
}

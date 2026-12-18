// The panel: ask, talk, pick a mode, watch the steps, read the answer.
// It opens above the taskbar, keeps the place it is dragged to, and grows
// with what it shows until the screen ends; then its middle scrolls.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;

namespace Freefall.App
{
    /// <summary>What the panel needs from the app around it.</summary>
    interface IPanelHost
    {
        void OpenSettings(string pane);
        void OpenHistory();
        void OpenHelp();
        void Quit();
        void HidePanel();
        /// <summary>Gives the focus back to the app the user was in, then types the answer there.</summary>
        void InsertAnswer();
    }

    sealed class PanelView : ViewBase
    {
        public const double Wide = 380;
        const double Side = 16;
        const int StepsShown = 7;

        readonly AppState state;
        readonly IPanelHost host;
        readonly DispatcherTimer tick = new DispatcherTimer(DispatcherPriority.Background);

        // header
        readonly Dot dot = new Dot("Ink3");
        readonly TextBlock status = Ui.Line("", Theme.Callout, "Ink2");
        // cards
        readonly StackPanel cards = new StackPanel();
        readonly Dictionary<string, KeyValuePair<string, UIElement>> shownCards = new Dictionary<string, KeyValuePair<string, UIElement>>();
        CountRing ring;
        // ask
        readonly Icon targetIcon = new Icon(Glyphs.Window, 12, "Ink2");
        readonly TextBlock targetWords = Ui.Line("Working in", 12.5, "Ink2");
        readonly Picker target = new Picker("App to work in", "panel-target", true);
        readonly TextBlock sending = Ui.Text("", Theme.Callout, "Ink2");
        readonly Border frame = new Border();
        readonly MicButton mic = new MicButton("panel-mic");
        readonly TextBox ask = new TextBox();
        readonly TextBlock placeholder = Ui.Line("Ask Freefall to do something", 13.5, "Ink3");
        readonly Button send;
        readonly StackPanel hint = Ui.Row();
        readonly CheckBox live;
        readonly TextBlock liveDetail, heard;
        readonly Segments mode = new Segments("Mode", "mode");
        readonly TextBlock modeNote = Ui.Text("", Theme.Callout, "Ink2");
        // what happens
        readonly StackPanel activity = new StackPanel();
        readonly StackPanel chips = new StackPanel(), answer = new StackPanel(), now = new StackPanel(), recent = new StackPanel();
        readonly TextBlock answerNote = Ui.Line("", Theme.Callout, "Ink2");
        readonly TextBlock nowTitle = Ui.Line("", Theme.Headline, "Ink", true), nowTime = Ui.Line("", Theme.Callout, "Ink2");
        readonly StackPanel steps = new StackPanel();
        readonly List<StepRow> rows = new List<StepRow>();
        readonly Button more;
        readonly Border stepLine = new Border();
        readonly TextBlock model = Ui.Line("", Theme.Caption, "Ink3");
        string shownAnswer;
        bool allSteps;
        int recall = -1;

        public readonly ScrollViewer Scroll = new ScrollViewer();
        readonly StackPanel body = new StackPanel();
        readonly Grid header;
        readonly StackPanel footer = new StackPanel();

        /// <summary>The content wants another height.</summary>
        public event Action HeightChanged;

        public PanelView(AppState state, IPanelHost host)
        {
            this.state = state;
            this.host = host;
            RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            RowDefinitions.Add(new RowDefinition());
            RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

            header = Header();
            Children.Add(header);

            live = Ui.Switch("Hands-free", "\u00A0", "panel-live", false, delegate(bool on) { state.SetLive(on); });
            liveDetail = (TextBlock)((StackPanel)live.Content).Children[1];
            heard = Ui.Text("", Theme.Callout, "Ink");
            send = Ui.Button("IconButton", null, "panel-send", Submit);
            more = Ui.Button("Link", "", "panel-all-steps", delegate { allSteps = !allSteps; DrawNow(); });
            body.Margin = new Thickness(Side, 2, Side, 14);
            body.VerticalAlignment = VerticalAlignment.Top; // its own height, however tall the window is
            body.Children.Add(cards);
            body.Children.Add(Target());
            body.Children.Add(AskField());
            body.Children.Add(hint);
            body.Children.Add(Ui.At(live, 0, 13, 0, 0));
            body.Children.Add(Ui.At(heard, 0, 4, 0, 0));
            body.Children.Add(ModePart());
            Border line = Ui.Hairline();
            line.Margin = new Thickness(-Side, 15, -Side, 0);
            body.Children.Add(line);
            body.Children.Add(activity);
            activity.Children.Add(answer);
            activity.Children.Add(now);
            activity.Children.Add(chips);
            activity.Children.Add(recent);
            BuildAnswer();
            BuildNow();

            Scroll.VerticalScrollBarVisibility = ScrollBarVisibility.Hidden;
            Scroll.HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled;
            Scroll.Focusable = false;
            Scroll.Content = body;
            SetRow(Scroll, 1);
            Children.Add(Scroll);
            Footer();
            SetRow(footer, 2);
            Children.Add(footer);

            tick.Tick += delegate { Tick(); };
            IsVisibleChanged += delegate { Ticking(); };
            body.SizeChanged += delegate { Resized(); };
            footer.SizeChanged += delegate { Resized(); };
            state.Changed += Draw;
            Draw(Topic.All);
        }

        public void Detach()
        {
            tick.Stop();
            state.Changed -= Draw;
        }

        void Resized()
        {
            Action changed = HeightChanged;
            if (changed != null) changed();
        }

        /// <summary>The height that shows everything without scrolling.</summary>
        public double NaturalHeight
        {
            get { return header.ActualHeight + body.ActualHeight + body.Margin.Top + body.Margin.Bottom + footer.ActualHeight; }
        }

        // ---- building ----

        Grid Header()
        {
            Grid g = new Grid();
            g.Height = 46;
            StackPanel left = Ui.Row(new DropMark(21), Ui.At(Ui.Line("Freefall", 14.5, "Ink", true), 7, 0, 0, 1));
            left.Margin = new Thickness(Side - 2, 0, 0, 0);
            left.VerticalAlignment = VerticalAlignment.Center;
            g.Children.Add(left);
            Button settings = Ui.IconButton(Glyphs.Settings, "Settings", "panel-settings", delegate { host.OpenSettings(null); }),
                   close = Ui.IconButton(Glyphs.Close, "Hide the panel", "panel-close", delegate { host.HidePanel(); });
            close.Content = new Icon(Glyphs.Close, 10, "Ink2");
            Ui.Name(status, null, "panel-status");
            Ui.Live(status);
            status.MaxWidth = 150;
            StackPanel right = Ui.Row(dot, Ui.At(status, 6, 0, 8, 1), settings, close);
            right.HorizontalAlignment = HorizontalAlignment.Right;
            right.Margin = new Thickness(0, 0, 8, 0);
            g.Children.Add(right);
            ShellWindow.Clickable(settings);
            ShellWindow.Clickable(close);
            return g;
        }

        UIElement Target()
        {
            target.ListWidth = 300;
            target.MaxWidth = 230;
            target.Opening += delegate { state.List("apps"); };
            target.Picked += PickTarget;
            StackPanel row = Ui.Row(targetIcon, Ui.At(targetWords, 7, 0, 1, 1), target);
            row.Height = 26;
            StackPanel part = Ui.Column(row, Ui.At(sending, 0, 0, 0, 4));
            Ui.Name(sending, null, "panel-sending");
            part.Margin = new Thickness(0, 0, 0, 5);
            return part;
        }

        UIElement AskField()
        {
            frame.CornerRadius = new CornerRadius(11);
            frame.BorderThickness = new Thickness(1.5);
            frame.Padding = new Thickness(4);
            Ui.Paint(frame, Border.BackgroundProperty, "Sunken");
            Ui.Paint(frame, Border.BorderBrushProperty, "Hairline");
            mic.Talk += state.Talk;

            ask.SetResourceReference(StyleProperty, "BareField");
            ask.FontSize = 13.5;
            ask.TextWrapping = TextWrapping.Wrap;
            ask.MaxLength = 4000;
            ask.Padding = new Thickness(0, 8, 0, 9);
            ask.MaxHeight = 112;
            ask.MinHeight = 36;
            ask.Margin = new Thickness(7, 0, 4, 0);
            ask.VerticalScrollBarVisibility = ScrollBarVisibility.Hidden;
            ask.ContextMenu = Ui.EditMenu(false);
            Ui.Name(ask, "Ask Freefall to do something", "panel-ask", "Enter sends. Up and Down bring back recent requests.");
            ask.TextChanged += delegate
            {
                Ui.Show(placeholder, ask.Text.Length == 0);
                send.Visibility = ask.Text.Trim().Length > 0 ? Visibility.Visible : Visibility.Collapsed;
                state.Type(ask.Text);
            };
            ask.PreviewKeyDown += AskKey;
            ask.GotKeyboardFocus += delegate { Ui.Paint(frame, Border.BorderBrushProperty, "Focus"); };
            ask.LostKeyboardFocus += delegate { Ui.Paint(frame, Border.BorderBrushProperty, "Hairline"); };
            DataObject.AddPastingHandler(ask, PasteOneLine);
            placeholder.Margin = new Thickness(9, 0, 0, 1);
            placeholder.IsHitTestVisible = false;

            Border arrow = new Border();
            arrow.Width = arrow.Height = 28;
            arrow.CornerRadius = new CornerRadius(14);
            Ui.Paint(arrow, Border.BackgroundProperty, "Action");
            arrow.Child = new Icon(Glyphs.Send, 12, "OnAction");
            send.Content = arrow;
            send.Visibility = Visibility.Collapsed;
            send.VerticalAlignment = VerticalAlignment.Bottom;
            send.Margin = new Thickness(0, 0, 0, 2);
            Ui.Name(send, "Send");
            send.ToolTip = "Send (Enter)";
            mic.VerticalAlignment = VerticalAlignment.Bottom;

            Grid text = new Grid();
            text.Children.Add(ask);
            text.Children.Add(placeholder);
            DockPanel d = new DockPanel();
            DockPanel.SetDock(mic, Dock.Left);
            DockPanel.SetDock(send, Dock.Right);
            d.Children.Add(mic);
            d.Children.Add(send);
            d.Children.Add(text);
            frame.Child = d;
            frame.MouseLeftButtonDown += delegate { Ui.Focus(ask); };
            return frame;
        }

        UIElement ModePart()
        {
            mode.Add("dry-run", "Dry-run", Modes.Note("dry-run"));
            mode.Add("background", "Background", Modes.Note("background"));
            mode.Add("drive", "Drive", Modes.Note("drive"));
            mode.Add("guide", "Guide", Modes.Note("guide"));
            mode.Picked += delegate(string m) { state.Set("mode", m); };
            Ui.Name(modeNote, null, "panel-mode-note");
            return Ui.At(Ui.Column(mode, Ui.At(modeNote, 0, 7, 0, 0)), 0, 13, 0, 0);
        }

        void BuildAnswer()
        {
            answer.Margin = new Thickness(0, 12, 0, 0);
            Ui.Show(answer, false);
            Ui.Live(answer);
        }

        void BuildNow()
        {
            now.Margin = new Thickness(0, 12, 0, 0);
            nowTime.FontFamily = Theme.Mono;
            Border square = new Border();
            square.Width = square.Height = 8;
            square.CornerRadius = new CornerRadius(1.5);
            Ui.Paint(square, Border.BackgroundProperty, "Cutaway");
            StackPanel stopWords = Ui.Row(square, Ui.At(Ui.Line("Stop", 12.5, "Ink", true), 6, 0, 0, 1));
            square.VerticalAlignment = VerticalAlignment.Center;
            Button stop = Ui.Button("Secondary", stopWords, "panel-stop", state.Stop);
            stop.Height = 26;
            stop.Padding = new Thickness(9, 0, 10, 0);
            Ui.Name(stop, "Stop task");
            stop.ToolTip = "Stop (Esc twice, from any app)";
            Ui.Name(nowTitle, null, "panel-task");
            DockPanel top = Ui.Split(nowTitle, Ui.At(nowTime, 8, 0, 9, 0), stop);

            // The line that joins the step signs.
            stepLine.Width = 1;
            stepLine.HorizontalAlignment = HorizontalAlignment.Left;
            stepLine.Margin = new Thickness(7.5, 10, 0, 12);
            Ui.Paint(stepLine, Border.BackgroundProperty, "HairlineStrong");
            Grid timeline = new Grid();
            timeline.Children.Add(stepLine);
            timeline.Children.Add(steps);
            more.HorizontalAlignment = HorizontalAlignment.Left;
            more.Margin = new Thickness(20, 4, 0, -2);
            StackPanel inside = Ui.Column(top, more, Ui.At(timeline, 0, 8, 0, 0));
            now.Children.Add(Section("Now", null));
            now.Children.Add(Ui.Card(inside, 11));
        }

        void Footer()
        {
            footer.Children.Add(Ui.Hairline());
            Button history = Ui.Button("Link", "History", "panel-history", delegate { host.OpenHistory(); }),
                   settings = Ui.Button("Link", "Settings", "panel-open-settings", delegate { host.OpenSettings(null); }),
                   help = Ui.Button("Link", "What can I say?", "panel-help", delegate { host.OpenHelp(); }),
                   quit = Ui.Button("Link", "Quit", "panel-quit", delegate { host.Quit(); });
            StackPanel left = Ui.Row(history, Ui.At(settings, 6, 0, 0, 0), Ui.At(help, 6, 0, 0, 0));
            left.HorizontalAlignment = HorizontalAlignment.Left;
            DockPanel links = Ui.Split(left, quit);
            links.Margin = new Thickness(Side - 4, 7, Side - 4, 0);
            footer.Children.Add(links);
            Ui.Name(model, null, "panel-model");
            StackPanel line = Ui.Row(new Icon(Glyphs.Chip, 12, "Ink3"), Ui.At(model, 6, 0, 0, 1));
            model.MaxWidth = Wide - 2 * Side - 24;
            line.Margin = new Thickness(Side, 3, Side, 11);
            footer.Children.Add(line);
        }

        static DockPanel Section(string title, Button right)
        {
            TextBlock t = Ui.Line(title, Theme.Callout, "Ink3", true);
            DockPanel d = right != null ? Ui.Split(t, right) : Ui.Split(t);
            d.Margin = new Thickness(0, 0, 0, 6);
            d.MinHeight = 18;
            return d;
        }

        // ---- showing ----

        void Draw(Topic topic)
        {
            if ((topic & (Topic.Connection | Topic.Activity | Topic.Settings | Topic.Consent)) != 0) DrawStatus();
            if ((topic & (Topic.Connection | Topic.Notice | Topic.Consent | Topic.Confirm | Topic.Models | Topic.Settings | Topic.Update | Topic.Answer)) != 0) DrawCards();
            if ((topic & (Topic.Front | Topic.Apps | Topic.Settings | Topic.Connection | Topic.Activity)) != 0) DrawTarget();
            if ((topic & (Topic.Activity | Topic.Live)) != 0) { mic.On = state.Talking || state.Activity == "listening" && !state.Live; }
            if ((topic & Topic.Level) != 0) mic.Level = state.MicLevel;
            if ((topic & Topic.Draft) != 0) DrawDraft();
            if ((topic & Topic.Settings) != 0) { DrawHint(); DrawMode(); }
            if ((topic & (Topic.Live | Topic.Settings)) != 0) DrawLive();
            if ((topic & Topic.Answer) != 0) DrawAnswer();
            if ((topic & (Topic.Tasks | Topic.Activity)) != 0) DrawNow();
            if ((topic & (Topic.Tasks | Topic.History | Topic.Answer | Topic.Confirm)) != 0) DrawRecent();
            if ((topic & (Topic.Connection | Topic.Models | Topic.Settings)) != 0) model.Text = state.ModelLine;
            Ticking();
        }

        void DrawStatus()
        {
            string key, word = state.Status(out key);
            dot.Set(key);
            if (status.Text == word) return;
            status.Text = word;
            Ui.Announce(status);
        }

        void DrawTarget()
        {
            bool one = state.Settings.S("capture") == "app";
            string program = state.Settings.S("private_app");
            AppInfo front = state.Front;
            bool pinned = front != null && front.Pinned;
            targetIcon.Set(one ? Glyphs.Lock : pinned ? Glyphs.Pin : Glyphs.Window, one || pinned ? "Accent" : "Ink2");
            targetWords.Text = one ? "Private: only" : "Working in";
            target.MaxWidth = one ? 225 : 245;
            List<Choice> choices = new List<Choice>();
            if (one)
            {
                foreach (AppInfo a in AppChoices.ByProgram(state, program)) choices.Add(new Choice(a.Program, a.App, a.Title));
                target.Set(choices, program, program.Length == 0 ? "pick an app" : AppChoices.Title(state, program));
            }
            else
            {
                choices.Add(new Choice("", "The app you are in", front != null && !pinned && front.App.Length > 0 ? "Now " + front.App : "Follows you from app to app"));
                foreach (AppInfo a in state.Apps) choices.Add(new Choice(a.Id, a.App, a.Title != a.App ? a.Title : null));
                if (pinned && !choices.Exists(delegate(Choice c) { return c.Id == front.Id; }))
                    choices.Add(new Choice(front.Id, front.App, front.Title));
                target.Set(choices, pinned ? front.Id : "", pinned || front != null && front.App.Length > 0 ? front.App : "the app you are in");
            }
            // With everything on this PC the footer says it all; a company that gets data is always named.
            bool busy = state.Activity == "listening" || state.Activity == "thinking" || state.Activity == "working" || state.Live;
            string who = state.Recipients.Count == 0 ? ""
                : Disclosure.Indicator(one, AppChoices.Title(state, program), state.Recipients, busy, state.VoiceLocal) + ".";
            sending.Text = who;
            Ui.Show(sending, who.Length > 0);
        }

        void PickTarget(string id)
        {
            if (state.Settings.S("capture") == "app") { state.Set("private_app", id); return; }
            state.Target(id.Length == 0 ? null : state.Apps.Find(delegate(AppInfo a) { return a.Id == id; }));
        }

        void DrawDraft()
        {
            if (ask.Text == state.Draft) return;
            ask.Text = state.Draft;
            ask.CaretIndex = ask.Text.Length;
        }

        void DrawHint()
        {
            hint.Children.Clear();
            hint.Margin = new Thickness(2, 8, 0, 0);
            string key = state.Settings.S("talk_key");
            if (key.Length == 0)
            {
                hint.Children.Add(Ui.Line("Click the microphone to talk.", Theme.Callout, "Ink2"));
                return;
            }
            hint.Children.Add(Ui.Line("Hold", Theme.Callout, "Ink2"));
            hint.Children.Add(Ui.At(Ui.Keycaps(key), 6, 0, 6, 0));
            hint.Children.Add(Ui.Line("to talk from any app", Theme.Callout, "Ink2"));
            mic.ToolTip = "Press and hold to talk, or click to start and stop. From any app: hold " + Keys.Words(key) + ".";
        }

        void DrawMode()
        {
            string m = state.Settings.S("mode");
            bool drive = state.Settings.B("drive_allowed");
            mode.Allow("drive", drive, drive ? Modes.Note("drive") : "Turn on Allow Drive in Settings > Safety first.");
            mode.Value = m;
            modeNote.Text = Modes.Note(m);
        }

        void DrawLive()
        {
            live.IsChecked = state.Live || state.LiveWanted;
            string detail = state.LiveError.Length > 0 ? state.LiveError
                : state.Live ? (state.LiveDetail.Length > 0 ? state.LiveDetail : "Listening. Start with \u201CFreefall\u201D.")
                : state.LiveWanted ? "Starting" : "Keeps listening, and acts on what you say to Freefall";
            liveDetail.Text = detail;
            Ui.Paint(liveDetail, TextBlock.ForegroundProperty, state.LiveError.Length > 0 ? "CutawayText" : "Ink2");
            Ui.Name(live, "Hands-free", null, detail);
            heard.Inlines.Clear();
            bool show = state.Live && (state.Heard.Length > 0 || state.Said.Length > 0);
            if (show)
            {
                if (state.Heard.Length > 0) heard.Inlines.Add(new Run("\u201C" + state.Heard + "\u201D"));
                if (state.Said.Length > 0)
                {
                    if (state.Heard.Length > 0) heard.Inlines.Add(new LineBreak());
                    Run r = new Run(state.Said);
                    r.SetResourceReference(TextElement.ForegroundProperty, "Accent");
                    heard.Inlines.Add(r);
                }
            }
            Ui.Show(heard, show);
        }

        // ---- cards: something needs the user ----

        /// <summary>Puts a card in its place, or keeps the one that says the same already.</summary>
        void Card(string slot, string signature, Func<UIElement> make)
        {
            KeyValuePair<string, UIElement> old;
            bool had = shownCards.TryGetValue(slot, out old);
            if (had && old.Key == signature) return;
            if (had)
            {
                cards.Children.Remove(old.Value);
                shownCards.Remove(slot);
            }
            if (signature == null) return;
            UIElement card = make();
            ((FrameworkElement)card).Margin = new Thickness(0, 0, 0, 12);
            string[] order = { "confirm", "consent", "trouble", "notice", "model", "update" };
            int at = 0;
            foreach (string s in order)
            {
                if (s == slot) break;
                if (shownCards.ContainsKey(s)) at++;
            }
            cards.Children.Insert(at, card);
            shownCards[slot] = new KeyValuePair<string, UIElement>(signature, card);
            Ui.Live(card, slot == "confirm" || slot == "trouble");
            Ui.Announce(card);
        }

        void DrawCards()
        {
            ConfirmInfo c = state.Confirms.Count > 0 ? state.Confirms[0] : null;
            Card("confirm", c != null ? c.Id + "\n" + c.Text + "\n" + c.Detail : null, delegate { return ConfirmCard(c); });
            ConsentInfo n = state.Consent;
            Card("consent", n != null ? n.Text + "\n" + string.Join("|", n.Recipients.ToArray()) + "\n" + string.Join("|", n.New.ToArray()) : null,
                delegate { return ConsentCard(n); });
            Trouble t = state.Connection();
            Card("trouble", t != null ? t.Busy + "\n" + t.Text : null, delegate { return TroubleCard(t); });
            NoticeInfo notice = state.Notice;
            bool model = state.NeedsModel;
            // The model card and the problem card already say these.
            if (notice != null && (notice.Action == "model" && model || t != null && t.Text == notice.Full)) notice = null;
            Card("notice", notice != null ? notice.Kind + "\n" + notice.Full + "\n" + notice.Action : null, delegate { return NoticeCard(notice); });
            PullInfo p = state.Pull;
            Card("model", !model ? null : ModelCardParts.Signature(state), delegate { return ModelCardParts.Card(state, host); });
            if (model && p != null) ModelCardParts.Progress(shownCards["model"].Value, p);
            Card("update", state.UpdateNote.Length > 0 ? state.UpdateNote : null, UpdateCard);
        }

        UIElement ConfirmCard(ConfirmInfo c)
        {
            ring = new CountRing();
            ring.Set(c.Left, c.Seconds);
            TextBlock title = Ui.Text(c.Text, Theme.Headline, "Ink", true);
            Ui.Name(title, null, "confirm-text");
            StackPanel words = Ui.Column(title);
            if (c.Detail.Length > 0) words.Children.Add(Ui.At(Ui.Text(c.Detail, Theme.Callout, "Ink2"), 0, 2, 0, 0));
            words.Children.Add(Ui.At(Ui.Text("If you do nothing, Freefall does not do it.", Theme.Callout, "Ink2"), 0, 2, 0, 0));
            words.VerticalAlignment = VerticalAlignment.Center;
            DockPanel top = new DockPanel();
            DockPanel.SetDock(ring, Dock.Left);
            ring.VerticalAlignment = VerticalAlignment.Top;
            ring.Margin = new Thickness(0, 1, 12, 0);
            top.Children.Add(ring);
            top.Children.Add(words);
            Button allow = Ui.Button("Primary", "Allow", "confirm-allow", delegate { state.Answered(c.Id, true); }),
                   cancel = Ui.Button("Secondary", "Cancel", "confirm-cancel", delegate { state.Answered(c.Id, false); });
            // No Enter shortcut: a key meant for something else must never be a yes.
            StackPanel buttons = Ui.Row(allow, Ui.At(cancel, 8, 0, 0, 0));
            buttons.Margin = new Thickness(42, 10, 0, 0);
            Border card = Ui.Notice(Ui.Column(top, buttons), "Hold");
            Ui.Name(card, "Freefall asks: " + c.Text, "confirm-card");
            return card;
        }

        UIElement ConsentCard(ConsentInfo n)
        {
            string text = n.Text.Length > 0 ? n.Text
                : Disclosure.FirstRun(n.Recipients, state.VoiceLocal, state.Settings.B("memory"));
            StackPanel s = Ui.Column(
                Ui.Text(n.Recipients.Count == 0 ? "What stays on this PC" : "What is sent, and to whom", Theme.Headline, "Ink", true),
                Ui.At(Ui.Text(text, Theme.Body, "Ink"), 0, 5, 0, 0));
            Ui.Name(s.Children[1], null, "consent-text");
            bool first = state.Settings.Consent == null;
            if (n.New.Count > 0 && !first) s.Children.Add(Ui.At(Ui.Text(Disclosure.New(n.New), Theme.Body, "Ink", true), 0, 6, 0, 0));
            Button yes = Ui.Button("Primary", "I understand", "consent-accept", delegate { state.Accept(n.Recipients); }),
                   one = Ui.Button("Link", "Share one app only", "consent-private", delegate { host.OpenSettings("privacy"); });
            s.Children.Add(Ui.At(Ui.Row(yes, Ui.At(one, 8, 0, 0, 0)), 0, 10, 0, 0));
            return Ui.Notice(s, "Canopy");
        }

        UIElement TroubleCard(Trouble t)
        {
            TextBlock text = Ui.Text(t.Text, 12.5, "Ink");
            Ui.Name(text, null, "trouble-text");
            StackPanel s = new StackPanel();
            s.Children.Add(Sign(t.Busy ? Glyphs.Retry : Glyphs.Warning, t.Busy ? "HoldText" : "CutawayText", text));
            if (!t.Busy)
            {
                StackPanel buttons = Ui.Row(Ui.Button("Secondary", "Retry", "trouble-retry", state.Retry));
                if (t.Report) buttons.Children.Add(Ui.At(ReportButton("trouble-report"), 8, 0, 0, 0));
                buttons.Margin = new Thickness(24, 9, 0, 0);
                s.Children.Add(buttons);
            }
            return Ui.Notice(s, t.Busy ? "HairlineStrong" : "Cutaway");
        }

        static DockPanel Sign(string glyph, string brush, UIElement words)
        {
            Icon i = new Icon(glyph, 14, brush);
            i.VerticalAlignment = VerticalAlignment.Top;
            i.Margin = new Thickness(0, 2, 10, 0);
            DockPanel d = new DockPanel();
            DockPanel.SetDock(i, Dock.Left);
            d.Children.Add(i);
            d.Children.Add(words);
            return d;
        }

        UIElement NoticeCard(NoticeInfo n)
        {
            bool bad = n.Kind == "error", warn = n.Kind == "warn";
            TextBlock text = Ui.Text(n.Full, 12.5, "Ink");
            Ui.Name(text, null, "notice-text");
            StackPanel s = Ui.Column(Sign(bad || warn ? Glyphs.Warning : Glyphs.Info, bad ? "CutawayText" : warn ? "HoldText" : "InfoText", text));
            StackPanel buttons = Ui.Row();
            buttons.Margin = new Thickness(24, 9, 0, 0);
            string pane = n.Action, word = null;
            if (n.Action == "model") word = "Open Model settings";
            else if (n.Action == "voice") word = "Open Voice settings";
            else if (n.Action == "privacy") word = "Open Privacy settings";
            else if (n.Action == "safety") word = "Open Safety settings";
            if (n.Action == "retry") buttons.Children.Add(Ui.At(Ui.Button("Secondary", "Retry", "notice-action", state.Retry), 0, 0, 8, 0));
            else if (word != null)
                buttons.Children.Add(Ui.At(Ui.Button("Secondary", word, "notice-action", delegate { host.OpenSettings(pane); }), 0, 0, 8, 0));
            if (bad) buttons.Children.Add(Ui.At(ReportButton("notice-report"), 0, 0, 8, 0));
            buttons.Children.Add(Ui.Button("Link", "Dismiss", "notice-dismiss", delegate { state.Dismiss(Topic.Notice); }));
            s.Children.Add(buttons);
            return Ui.Notice(s, bad ? "Cutaway" : warn ? "Hold" : "HairlineStrong");
        }

        UIElement UpdateCard()
        {
            StackPanel s = Ui.Column(Sign(Glyphs.Download, "InfoText", Ui.Text(state.UpdateNote, 12.5, "Ink")));
            StackPanel buttons = Ui.Row(
                Ui.Button("Secondary", "Open the download page", "update-open", delegate { Updates.OpenPage(state.UpdatePage); }),
                Ui.At(Ui.Button("Link", "Later", "update-later", delegate { state.Dismiss(Topic.Update); }), 8, 0, 0, 0));
            buttons.Margin = new Thickness(24, 9, 0, 0);
            s.Children.Add(buttons);
            return Ui.Notice(s, "HairlineStrong");
        }

        Button ReportButton(string id)
        {
            Button b = null;
            b = Ui.Button("Link", "Copy a report", id, delegate { Copying.Report(state, b, "Copy a report"); });
            b.ToolTip = Disclosure.Report;
            return b;
        }

        // ---- the answer ----

        void DrawAnswer()
        {
            answerNote.Text = state.AnswerNote;
            string sign = state.Answer == null ? null : state.AnswerIsProblem + "," + state.AnswerPartial + state.Answer;
            if (sign == shownAnswer) return;
            shownAnswer = sign;
            answer.Children.Clear();
            Ui.Show(answer, state.Answer != null);
            if (state.Answer == null) return;
            string text = state.Answer;
            answer.Children.Add(Section(state.AnswerIsProblem ? "What happened" : "Answer",
                Ui.Button("Link", "Dismiss", "answer-dismiss", delegate { state.Dismiss(Topic.Answer); })));
            RichTextBox box = new RichTextBox();
            box.SetResourceReference(StyleProperty, "Reading");
            box.MaxHeight = 230;
            box.Margin = new Thickness(-5, 0, -5, 0); // the box keeps 5 px on each side of its text
            box.Document = Markdown.Document(text);
            box.ContextMenu = Ui.EditMenu(true);
            Ui.Name(box, state.AnswerIsProblem ? "What happened" : "Answer", "answer-text");
            box.PreviewMouseWheel += PassWheel;
            if (state.AnswerPartial)
            {
                answer.Children.Add(Ui.Card(Ui.Column(box, Ui.At(Ui.Text("Writing\u2026", Theme.Callout, "Ink2"), 0, 10, 0, 0)), 12));
                return;
            }
            Button copy = null;
            copy = Ui.Button("Secondary", "Copy", "answer-copy", delegate { Copying.Copy(text, copy, "Copy"); });
            StackPanel buttons = Ui.Row(copy);
            if (state.AnswerIsProblem) buttons.Children.Add(Ui.At(ReportButton("answer-report"), 8, 0, 0, 0));
            else
            {
                Button insert = Ui.Button("Secondary", "Insert", "answer-insert", delegate { host.InsertAnswer(); });
                insert.ToolTip = "Types the answer into the field you were in, through the safety checks, in the current mode.";
                buttons.Children.Add(Ui.At(insert, 8, 0, 0, 0));
            }
            Ui.Name(answerNote, null, "answer-note");
            Ui.Live(answerNote);
            Panel old = answerNote.Parent as Panel;
            if (old != null) old.Children.Remove(answerNote);
            buttons.Children.Add(Ui.At(answerNote, 12, 0, 0, 0));
            answer.Children.Add(Ui.Card(Ui.Column(box, Ui.At(buttons, 0, 10, 0, 0)), 12));
            Ui.Announce(answer);
        }

        /// <summary>The wheel moves the panel when the text in the card has nothing more to scroll.</summary>
        void PassWheel(object sender, MouseWheelEventArgs e)
        {
            RichTextBox box = (RichTextBox)sender;
            bool end = box.ExtentHeight <= box.ViewportHeight + 1 || e.Delta > 0 && box.VerticalOffset <= 0
                || e.Delta < 0 && box.VerticalOffset >= box.ExtentHeight - box.ViewportHeight - 1;
            if (!end) return;
            e.Handled = true;
            Scroll.ScrollToVerticalOffset(Scroll.VerticalOffset - e.Delta / 2.0);
        }

        // ---- now ----

        sealed class StepRow : DockPanel
        {
            readonly StepGlyph glyph = new StepGlyph("queued");
            readonly TextBlock words = Ui.Line("", Theme.Body, "Ink"), time = Ui.Line("", Theme.Caption, "Ink3");
            readonly Border back = new Border();

            public StepRow()
            {
                Height = 25;
                back.CornerRadius = new CornerRadius(8);
                back.Width = back.Height = 16;
                Ui.Paint(back, Border.BackgroundProperty, "Sunken"); // hides the line behind the sign
                back.Child = glyph;
                time.FontFamily = Theme.Mono;
                SetDock(back, Dock.Left);
                SetDock(time, Dock.Right);
                Children.Add(back);
                Children.Add(Ui.At(time, 8, 0, 0, 0));
                Children.Add(Ui.At(words, 9, 0, 0, 1));
            }

            public void Set(string text, string state, string after)
            {
                glyph.Set(state);
                bool strong = state == "active" || state == "waiting";
                words.Text = text;
                words.FontWeight = strong ? FontWeights.SemiBold : FontWeights.Normal;
                words.ToolTip = text.Length > 38 ? text : null;
                Ui.Paint(words, TextBlock.ForegroundProperty, state == "queued" ? "Ink3" : "Ink");
                time.Text = after;
                Ui.Paint(time, TextBlock.ForegroundProperty, state == "waiting" ? "HoldText" : "Ink3");
                Ui.Name(words, text + ", " + StepGlyph.Word(state) + (after.Length > 0 ? ", " + after : ""), "step");
            }

            public void Beat() { glyph.Beat(); }
        }

        void DrawNow()
        {
            TaskInfo t = state.Current;
            Ui.Show(now, t != null);
            if (t == null)
            {
                allSteps = false;
                return;
            }
            nowTitle.Text = t.Title.Length > 0 ? t.Title : "Working on it";
            nowTitle.ToolTip = nowTitle.Text;
            nowTime.Text = Ui.Clock(t.Elapsed / 1000);
            List<StepInfo> shown = t.Steps;
            int hidden = allSteps ? 0 : Math.Max(0, shown.Count - StepsShown);
            Ui.Show(more, shown.Count > StepsShown);
            more.Content = allSteps ? "Show the latest steps" : hidden == 1 ? "1 earlier step" : hidden + " earlier steps";
            Ui.Name(more, (string)more.Content);
            int count = shown.Count - hidden;
            bool thinking = shown.Count == 0 || state.Activity == "thinking" && !shown.Exists(delegate(StepInfo s) { return s.State == "active" || s.State == "waiting"; });
            int total = count + (thinking ? 1 : 0);
            while (rows.Count < total) { StepRow r = new StepRow(); rows.Add(r); steps.Children.Add(r); }
            while (rows.Count > total) { rows.RemoveAt(rows.Count - 1); steps.Children.RemoveAt(steps.Children.Count - 1); }
            for (int i = 0; i < count; i++)
            {
                StepInfo s = shown[hidden + i];
                string after = s.State == "waiting" && state.Confirms.Count > 0 ? "in " + (int)Math.Ceiling(state.Confirms[0].Left) + " s"
                    : s.Ms > 0 ? Ui.Seconds(s.Ms) : "";
                rows[i].Set(s.Text, s.State, after);
            }
            if (thinking)
                rows[total - 1].Set(state.Activity == "thinking" && state.ActivityText.Length > 0 && state.ActivityText.Length <= 40
                    ? state.ActivityText : "Thinking", "active", "");
            Ui.Show(stepLine, total > 1);
        }

        // ---- recent, or what to try first ----

        void DrawRecent()
        {
            List<HistoryItem> last = state.Recent(3);
            recent.Children.Clear();
            chips.Children.Clear();
            bool quiet = state.Current == null && state.Answer == null && state.Confirms.Count == 0;
            bool start = quiet && last.Count == 0;
            Ui.Show(chips, start);
            if (start)
            {
                chips.Margin = new Thickness(0, 12, 0, 0);
                chips.Children.Add(Section("Try one of these", null));
                List<FrameworkElement> buttons = new List<FrameworkElement>();
                foreach (Phrases.Chip c in Phrases.Chips)
                {
                    Phrases.Chip chip = c;
                    Button b = Ui.Button("Chip", chip.Text, "chip", null);
                    b.Click += delegate
                    {
                        if (chip.Send) state.Ask(chip.Text);
                        else { state.Fill(chip.Fill); FocusAsk(); }
                    };
                    if (!chip.Send) Ui.Name(b, chip.Text, null, "Fills the field, so you can finish it");
                    buttons.Add(b);
                }
                chips.Children.Add(Ui.Wrap(7, buttons.ToArray()));
            }
            Ui.Show(recent, last.Count > 0);
            if (last.Count == 0) return;
            recent.Margin = new Thickness(0, 12, 0, 0);
            recent.Children.Add(Section("Recent", Ui.Button("Link", "See all", "panel-see-all", delegate { host.OpenHistory(); })));
            foreach (HistoryItem h in last)
            {
                HistoryItem item = h;
                DockPanel line = new DockPanel();
                StepGlyph g = new StepGlyph(item.Ok ? "done" : "failed");
                TextBlock title = Ui.Line(item.Title, Theme.Body, "Ink"),
                          took = Ui.Line(Ui.Seconds(item.Ms), Theme.Caption, "Ink3"),
                          ago = Ui.Line(Ui.Ago(item.At, DateTime.Now), Theme.Caption, "Ink3");
                ago.Width = 46;
                ago.TextAlignment = TextAlignment.Right;
                DockPanel.SetDock(g, Dock.Left);
                DockPanel.SetDock(ago, Dock.Right);
                DockPanel.SetDock(took, Dock.Right);
                line.Children.Add(g);
                line.Children.Add(ago);
                line.Children.Add(Ui.At(took, 8, 0, 0, 0));
                line.Children.Add(Ui.At(title, 9, 0, 0, 1));
                Button b = Ui.Button("RowButton", line, "recent", delegate { state.Fill(item.Title); FocusAsk(); });
                b.Padding = new Thickness(6, 4, 6, 4);
                b.Margin = new Thickness(-6, 0, -6, 0);
                b.HorizontalContentAlignment = HorizontalAlignment.Stretch;
                b.ToolTip = "Put this request in the field again";
                Ui.Name(b, item.Title + ", " + (item.Ok ? "done" : "did not finish") + ", " + Ui.Seconds(item.Ms) + ", " + ago.Text + " ago",
                    null, "Puts this request in the field again");
                recent.Children.Add(b);
            }
        }

        // ---- time: only while something runs and the panel can be seen ----

        void Ticking()
        {
            bool asks = state.Confirms.Count > 0, on = IsVisible && (asks || state.Current != null);
            if (!on) { tick.Stop(); return; }
            TimeSpan every = TimeSpan.FromSeconds(asks ? 0.25 : 1);
            if (tick.Interval != every) tick.Interval = every;
            if (!tick.IsEnabled) tick.Start();
        }

        void Tick()
        {
            if (state.Confirms.Count > 0 && ring != null) ring.Set(state.Confirms[0].Left, state.Confirms[0].Seconds);
            if (state.Current == null) { Ticking(); return; }
            nowTime.Text = Ui.Clock(state.Current.Elapsed / 1000);
            if (state.Confirms.Count > 0) { DrawNow(); return; }
            foreach (StepRow r in rows) r.Beat();
        }

        // ---- keys ----

        public void FocusAsk()
        {
            Ui.Focus(ask);
            ask.CaretIndex = ask.Text.Length;
        }

        void Submit()
        {
            recall = -1;
            state.Ask(ask.Text);
            FocusAsk();
        }

        void AskKey(object sender, KeyEventArgs e)
        {
            if (e.Key == Key.Enter && (Keyboard.Modifiers & ModifierKeys.Shift) == 0)
            {
                e.Handled = true;
                Submit();
                return;
            }
            bool one = ask.LineCount <= 1;
            if (e.Key == Key.Up && (one || ask.GetLineIndexFromCharacterIndex(ask.CaretIndex) == 0)) e.Handled = Recall(1);
            else if (e.Key == Key.Down && (one || ask.GetLineIndexFromCharacterIndex(ask.CaretIndex) == ask.LineCount - 1)) e.Handled = Recall(-1);
            else if (e.Key != Key.Up && e.Key != Key.Down && !IsMove(e.Key)) recall = -1;
        }

        static bool IsMove(Key k)
        {
            return k == Key.Left || k == Key.Right || k == Key.Home || k == Key.End || k == Key.LeftShift || k == Key.RightShift
                || k == Key.LeftCtrl || k == Key.RightCtrl || k == Key.Tab;
        }

        /// <summary>Up: the request before. Down: the one after, and at the end an empty field.</summary>
        bool Recall(int step)
        {
            List<string> past = new List<string>(state.Asked);
            foreach (HistoryItem h in state.AllHistory()) if (!past.Contains(h.Title) && past.Count < 60) past.Add(h.Title);
            if (recall < 0 && (step < 0 || ask.Text.Length > 0)) return false;
            int next = recall + step;
            if (next >= past.Count) return true;
            recall = next;
            ask.Text = next < 0 ? "" : past[next];
            ask.CaretIndex = ask.Text.Length;
            return true;
        }

        static void PasteOneLine(object sender, DataObjectPastingEventArgs e)
        {
            string text = e.DataObject.GetData(DataFormats.UnicodeText) as string;
            if (text == null || text.IndexOf('\n') < 0) return;
            DataObject one = new DataObject();
            one.SetData(DataFormats.UnicodeText, text.Replace("\r\n", " ").Replace('\n', ' ').Trim());
            e.DataObject = one;
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            if (e.Handled || e.Key != Key.Escape) return;
            // The nearest thing first; Esc twice anywhere also stops everything (the engine).
            e.Handled = true;
            if (state.Hush()) return;
            if (state.Confirms.Count > 0) state.Answered(state.Confirms[0].Id, false);
            else if (state.Talking) state.Stop();
            else if (ask.Text.Length > 0) { ask.Text = ""; recall = -1; }
            else host.HidePanel();
        }
    }

    /// <summary>The four modes in the Mac app's words.</summary>
    static class Modes
    {
        public static string Note(string mode)
        {
            switch (mode)
            {
                case "dry-run": return "Shows what it would do. Nothing is clicked.";
                case "drive": return "Uses your real mouse and keyboard. Move to take over.";
                case "guide": return "Explains, points and draws. You do the clicking; it never acts.";
                default: return "Acts in your apps while you keep working. Your pointer stays put.";
            }
        }

        public static string Title(string mode)
        {
            switch (mode)
            {
                case "dry-run": return "Dry-run";
                case "drive": return "Drive";
                case "guide": return "Guide";
                case "background": return "Background";
                default: return mode;
            }
        }
    }

    /// <summary>Open apps as choices for Private mode and notes: one line per program.</summary>
    static class AppChoices
    {
        public static List<AppInfo> ByProgram(AppState state, string keep)
        {
            List<AppInfo> found = new List<AppInfo>();
            foreach (AppInfo a in state.Apps)
                if (a.Program.Length > 0 && !found.Exists(delegate(AppInfo x) { return Same(x.Program, a.Program); })) found.Add(a);
            if (keep.Length > 0 && !found.Exists(delegate(AppInfo x) { return Same(x.Program, keep); }))
            {
                AppInfo gone = new AppInfo();
                gone.Exe = keep;
                gone.App = keep;
                gone.Title = "Not open now";
                found.Insert(0, gone);
            }
            found.Sort(delegate(AppInfo a, AppInfo b) { return string.Compare(a.App, b.App, StringComparison.CurrentCultureIgnoreCase); });
            return found;
        }

        public static string Title(AppState state, string program)
        {
            AppInfo a = state.Apps.Find(delegate(AppInfo x) { return Same(x.Program, program); });
            return a != null ? a.App : program;
        }

        static bool Same(string a, string b) { return string.Equals(a, b, StringComparison.OrdinalIgnoreCase); }
    }

    /// <summary>"Freefall needs a local model": the same card in the panel and on the welcome page.</summary>
    static class ModelCardParts
    {
        public static string Signature(AppState state)
        {
            PullInfo p = state.Pull;
            return p != null ? p.State + "\n" + p.Name + "\n" + p.Error : "offer\n" + state.ModelsNote;
        }

        public static UIElement Card(AppState state, IPanelHost host)
        {
            PullInfo p = state.Pull;
            Phrases.Model best = Phrases.Models[0];
            bool running = p != null && p.State == "running", failed = p != null && p.State == "error";
            StackPanel s = Ui.Column(Ui.Text(running ? "Downloading " + p.Name : "Freefall needs a local model", Theme.Headline, "Ink", true));
            if (running)
            {
                ProgressBar bar = Ui.Bar("Download progress", "model-progress");
                TextBlock percent = Ui.Line("", Theme.Callout, "Ink2");
                percent.Tag = "percent";
                percent.Width = 66;
                percent.TextAlignment = TextAlignment.Right;
                bar.VerticalAlignment = VerticalAlignment.Center;
                DockPanel line = Ui.Split(bar, percent, Ui.At(Ui.Button("Link", "Cancel", "model-cancel", delegate { state.PullModel(""); }), 6, 0, 0, 0));
                line.Margin = new Thickness(0, 6, -4, 0);
                s.Children.Add(line);
                s.Children.Add(Ui.At(Ui.Text("You can keep using this PC. It runs here afterwards, free and private.", Theme.Callout, "Ink2"), 0, 4, 0, 0));
            }
            else
            {
                string why = failed ? (p.Error.Length > 0 ? p.Error : "The download stopped. Try again.")
                    : state.ModelsNote.Length > 0 ? state.ModelsNote
                    : "It plans every step on this PC, free and private. Commands like \u201Cscroll down\u201D work without one.";
                TextBlock text = Ui.Text(why, 12.5, failed ? "CutawayText" : "Ink2");
                Ui.Name(text, null, "model-text");
                s.Children.Add(Ui.At(text, 0, 4, 0, 0));
                string name = failed ? p.Name : best.Name;
                Button get = Ui.Button("Primary", failed ? "Try again" : "Download", "model-download", delegate { state.PullModel(name); });
                Ui.Name(get, "Download " + name + (best.Size.Length > 0 && !failed ? ", " + best.Size : ""));
                StackPanel buttons = Ui.Row(get);
                buttons.Children.Add(Ui.At(Ui.Line(failed ? name : best.Name + (best.Size.Length > 0 ? ", " + best.Size : ""), Theme.Callout, "Ink2"), 10, 0, 0, 0));
                s.Children.Add(Ui.At(buttons, 0, 10, 0, 0));
                if (host != null)
                {
                    Button other = Ui.Button("Link", "Other models", "model-other", delegate { host.OpenSettings("model"); });
                    other.HorizontalAlignment = HorizontalAlignment.Left;
                    s.Children.Add(Ui.At(other, -4, 5, 0, -4));
                }
            }
            return Ui.Notice(s, running ? "HairlineStrong" : "Hold");
        }

        public static void Progress(UIElement card, PullInfo p)
        {
            foreach (object o in Logical(card))
            {
                ProgressBar bar = o as ProgressBar;
                if (bar != null) bar.Value = p.Progress;
                TextBlock t = o as TextBlock;
                if (t != null && (string)t.Tag == "percent") t.Text = p.Progress <= 0 ? "Starting" : Math.Floor(p.Progress * 100) + " %";
            }
        }

        static IEnumerable<object> Logical(object root)
        {
            yield return root;
            DependencyObject d = root as DependencyObject;
            if (d == null) yield break;
            foreach (object child in LogicalTreeHelper.GetChildren(d))
                foreach (object o in Logical(child)) yield return o;
        }
    }

    /// <summary>The clipboard, which another program may hold for a moment.</summary>
    static class Copying
    {
        /// <summary>Tests keep their hands off the real clipboard.</summary>
        public static bool Pretend;
        public static string Last = "";

        public static bool Set(string text)
        {
            Last = text;
            if (Pretend) return true;
            for (int i = 0; i < 5; i++)
            {
                try { Clipboard.SetDataObject(text, true); return true; }
                catch (System.Runtime.InteropServices.ExternalException) { System.Threading.Thread.Sleep(40); }
            }
            return false;
        }

        public static void Copy(string text, Button said, string word)
        {
            bool ok = Set(text);
            said.Content = ok ? "Copied" : "Could not copy";
            Ui.Name(said, (string)said.Content);
            DispatcherTimer back = new DispatcherTimer(DispatcherPriority.Background);
            back.Interval = TimeSpan.FromSeconds(2);
            back.Tick += delegate { back.Stop(); said.Content = word; Ui.Name(said, word); };
            back.Start();
        }

        public static void Report(AppState state, Button said, string word)
        {
            said.IsEnabled = false;
            state.Report(delegate(string text) { said.IsEnabled = true; Copy(text, said, word); });
        }
    }

    sealed class PanelWindow : ShellWindow
    {
        const double Gap = 12;
        readonly PanelView panel;
        bool fitting, moving, placed;

        public PanelWindow(AppState state, PanelView view)
            : base(state, "Freefall", view, PanelView.Wide, 480, 0, 0)
        {
            panel = view;
            panel.HeightChanged += FitSoon;
            IsVisibleChanged += delegate { if (IsVisible) FitSoon(); };
        }

        /// <summary>Closing the panel keeps Freefall running: the app hides it instead.</summary>
        public event Action CloseAsked;
        public bool ReallyClose;

        protected override void OnClosing(System.ComponentModel.CancelEventArgs e)
        {
            if (!ReallyClose)
            {
                e.Cancel = true;
                Action asked = CloseAsked;
                if (asked != null) asked();
            }
            base.OnClosing(e);
        }

        protected override void OnSourceInitialized(EventArgs e)
        {
            base.OnSourceInitialized(e);
            HwndSource.FromHwnd(Handle).AddHook(Hook);
        }

        IntPtr Hook(IntPtr hwnd, int msg, IntPtr w, IntPtr l, ref bool handled)
        {
            if (msg == 0x231) moving = true; // WM_ENTERSIZEMOVE
            if (msg == Native.WmExitSizeMove)
            {
                moving = false;
                SavePlace();
                FitSoon();
            }
            return IntPtr.Zero;
        }

        void SavePlace()
        {
            if (Testing) return;
            Native.Rect r;
            if (!Native.GetWindowRect(Handle, out r)) return;
            double scale;
            Native.Rect work = Native.WorkArea(Handle, null, out scale);
            // It grows away from the nearer edge: up from the taskbar, down from the top.
            bool bottom = work.Bottom - r.Bottom <= r.Top - work.Top;
            State.Set("panel_x", r.Left);
            State.Set("panel_y", bottom ? r.Bottom : r.Top);
            State.Set("panel_from_bottom", bottom);
            State.Set("panel_placed", true);
        }

        void FitSoon()
        {
            if (fitting) return;
            fitting = true;
            Dispatcher.BeginInvoke(DispatcherPriority.Render, (Action)delegate { fitting = false; Fit(); });
        }

        /// <summary>Size and place in one step, so a growing panel never jumps.</summary>
        void Fit()
        {
            if (Handle == IntPtr.Zero || moving || WindowState == WindowState.Minimized) return;
            double scale;
            bool known = State.Settings.B("panel_placed");
            Settings s = State.Settings;
            Native.Point at = new Native.Point();
            at.X = s.I("panel_x") + 20;
            at.Y = s.I("panel_y") + (s.B("panel_from_bottom") ? -20 : 20);
            Native.Rect work = Native.WorkArea(Handle, Testing ? (Native.Point?)null : known ? at : placed ? (Native.Point?)null : new Native.Point(), out scale);
            double natural = panel.NaturalHeight + 2; // and the edge
            double most = work.Height / scale - 2 * Gap;
            panel.Scroll.VerticalScrollBarVisibility = natural > most ? ScrollBarVisibility.Auto : ScrollBarVisibility.Hidden;
            int w = (int)Math.Round((PanelView.Wide + 2) * scale), h = (int)Math.Round(Math.Min(natural, most) * scale), gap = (int)(Gap * scale);
            int x, y;
            if (Testing) { x = -20000; y = 0; }
            else if (known)
            {
                x = s.I("panel_x");
                y = s.B("panel_from_bottom") ? s.I("panel_y") - h : s.I("panel_y");
            }
            else
            {
                x = work.Right - w - gap;
                y = work.Bottom - h - gap;
            }
            if (!Testing)
            {
                x = Math.Max(work.Left, Math.Min(x, work.Right - w));
                y = Math.Max(work.Top, Math.Min(y, work.Bottom - h));
            }
            placed = true;
            Native.Rect r;
            if (Native.GetWindowRect(Handle, out r) && r.Left == x && r.Top == y && r.Width == w && r.Height == h) return;
            Native.SetWindowPos(Handle, IntPtr.Zero, x, y, w, h, Native.SwpNoZOrder | Native.SwpNoActivate);
        }

        /// <summary>Back to the corner above the taskbar.</summary>
        public void Reset()
        {
            State.Set("panel_placed", false);
            placed = false;
            FitSoon();
        }

        public void Open(bool focus)
        {
            if (focus) Present();
            else if (!IsVisible) { ShowActivated = false; Show(); ShowActivated = !Testing; }
            if (focus) panel.FocusAsk();
        }
    }
}

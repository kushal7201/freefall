// Settings: a list of panes on the left, rows of cards on the right. Every
// change is saved and sent at once; there is no OK button.

using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;

namespace Freefall.App
{
    /// <summary>What the settings need from the app around them.</summary>
    interface ISettingsHost
    {
        void OpenWelcome();
        void ResetPanel();
        void TestVoice();
        List<string> VoiceNames();
        void CheckUpdates(Action<Updates.Answer> done);
    }

    /// <summary>One pane: sections of rows, and what to repaint when something changes.</summary>
    sealed class Pane : StackPanel
    {
        readonly List<KeyValuePair<Topic, Action>> updates = new List<KeyValuePair<Topic, Action>>();
        StackPanel rows;

        /// <summary>Runs `update` now and whenever one of `topics` changes.</summary>
        public void On(Topic topics, Action update)
        {
            updates.Add(new KeyValuePair<Topic, Action>(topics, update));
            update();
        }

        public void Changed(Topic topics)
        {
            foreach (KeyValuePair<Topic, Action> u in updates.ToArray()) if ((u.Key & topics) != 0) u.Value();
        }

        public void Section(string title)
        {
            if (title != null)
            {
                TextBlock t = Ui.Text(title, Theme.Callout, "Ink2", true);
                Children.Add(Ui.At(t, 4, Children.Count == 0 ? 0 : 20, 0, 7));
            }
            rows = new StackPanel();
            Border card = new Border();
            card.CornerRadius = new CornerRadius(10);
            card.BorderThickness = new Thickness(1);
            Ui.Paint(card, Border.BackgroundProperty, "Card");
            Ui.Paint(card, Border.BorderBrushProperty, "Hairline");
            card.Child = rows;
            Children.Add(card);
        }

        /// <summary>A row of the section, with a line above it when it is not the first.</summary>
        public FrameworkElement Row(UIElement content)
        {
            Border b = new Border();
            b.Padding = new Thickness(14, 10, 14, 10);
            b.MinHeight = 46;
            b.Child = content;
            if (rows.Children.Count > 0)
            {
                b.BorderThickness = new Thickness(0, 1, 0, 0);
                Ui.Paint(b, Border.BorderBrushProperty, "Hairline");
            }
            FrameworkElement f = content as FrameworkElement;
            if (f != null) f.VerticalAlignment = VerticalAlignment.Center;
            rows.Children.Add(b);
            return b;
        }

        /// <summary>A title and what it means on the left, its control on the right.</summary>
        public FrameworkElement Field(string title, string detail, params UIElement[] controls)
        {
            StackPanel words = Ui.Column(Ui.Text(title, Theme.Body, "Ink"));
            if (!string.IsNullOrEmpty(detail)) words.Children.Add(Ui.At(Ui.Text(detail, Theme.Callout, "Ink2"), 0, 2, 0, 0));
            words.VerticalAlignment = VerticalAlignment.Center;
            foreach (UIElement c in controls)
            {
                FrameworkElement f = (FrameworkElement)c;
                f.VerticalAlignment = VerticalAlignment.Center;
                if (f.Margin.Left < 10) f.Margin = new Thickness(14, f.Margin.Top, f.Margin.Right, f.Margin.Bottom);
            }
            return Row(Ui.Split(words, controls));
        }

        /// <summary>Text under the rows of a section, outside the card.</summary>
        public TextBlock Words(string text)
        {
            TextBlock t = Ui.Text(text, Theme.Callout, "Ink2");
            Children.Add(Ui.At(t, 5, 7, 5, 0));
            return t;
        }

        /// <summary>A place in the section that a list fills later.</summary>
        public StackPanel Place()
        {
            StackPanel s = new StackPanel();
            rows.Children.Add(s);
            return s;
        }
    }

    sealed class SettingsView : ViewBase
    {
        public static readonly string[] Names = { "general", "voice", "model", "safety", "shortcuts", "privacy", "about" };
        static readonly string[] Titles = { "General", "Voice", "Model", "Safety", "Shortcuts", "Privacy", "About" };
        static readonly string[] Signs = { Glyphs.Settings, Glyphs.Mic, Glyphs.Chip, Glyphs.Shield, Glyphs.Keyboard, Glyphs.Lock, Glyphs.Info };

        readonly AppState state;
        readonly ISettingsHost host;
        readonly ListBox side = new ListBox();
        readonly TextBlock title = Ui.Text("", Theme.Title, "Ink", true);
        readonly ScrollViewer scroll = new ScrollViewer();
        Pane pane;
        string name = "";
        // Kept while the window is open: what was typed and what is unfolded.
        bool hostedOpen, advancedOpen, replacing;
        string vendor = "", hostedModel = "", noteApp = "", noteText = "", pullName = "", keyNote = "";

        public SettingsView(AppState state, ISettingsHost host)
        {
            this.state = state;
            this.host = host;
            ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(186) });
            ColumnDefinitions.Add(new ColumnDefinition());
            RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            RowDefinitions.Add(new RowDefinition());

            Border left = new Border();
            Ui.Paint(left, Border.BackgroundProperty, "Sunken");
            SetRowSpan(left, 2);
            Children.Add(left);
            Grid bar = ShellWindow.TitleBar("Settings", Ui.At(new DropMark(19), -2, 0, 7, 0));
            SetColumnSpan(bar, 2);
            Children.Add(bar);

            side.SetResourceReference(StyleProperty, "PlainList");
            side.SetResourceReference(ItemsControl.ItemContainerStyleProperty, "PlainItem");
            side.Margin = new Thickness(10, 4, 10, 10);
            Ui.Name(side, "Settings", "settings-panes");
            for (int i = 0; i < Names.Length; i++)
            {
                ListBoxItem item = new ListBoxItem();
                Border tile = new Border();
                tile.Width = tile.Height = 22;
                tile.CornerRadius = new CornerRadius(6);
                Ui.Paint(tile, Border.BackgroundProperty, "Raised");
                tile.Child = new Icon(Signs[i], 12, "Accent");
                item.Content = Ui.Row(tile, Ui.At(Ui.Line(Titles[i], Theme.Body, "Ink"), 10, 0, 0, 1));
                item.Tag = Names[i];
                Ui.Name(item, Titles[i], "settings-" + Names[i]);
                side.Items.Add(item);
            }
            side.SelectionChanged += delegate
            {
                ListBoxItem item = side.SelectedItem as ListBoxItem;
                if (item != null) Show((string)item.Tag);
            };
            SetRow(side, 1);
            Children.Add(side);

            scroll.VerticalScrollBarVisibility = ScrollBarVisibility.Visible; // its room is always kept, so nothing jumps
            scroll.Focusable = false;
            SetColumn(scroll, 1);
            SetRow(scroll, 1);
            Children.Add(scroll);
            state.Changed += Changed;
            Select("general");
        }

        public void Detach() { state.Changed -= Changed; }

        void Changed(Topic topics) { if (pane != null) pane.Changed(topics); }

        /// <summary>Opens a pane by name; null keeps the one that is open.</summary>
        public void Select(string wanted)
        {
            int at = Array.IndexOf(Names, wanted);
            if (at < 0) return;
            if (side.SelectedIndex != at) side.SelectedIndex = at;
        }

        void Show(string wanted)
        {
            if (name == wanted) return;
            name = wanted;
            pane = new Pane();
            pane.Margin = new Thickness(26, 0, 14, 26);
            Pane p = pane;
            switch (wanted)
            {
                case "general": General(p); break;
                case "voice": VoicePane(p); break;
                case "model": Model(p); break;
                case "safety": Safety(p); break;
                case "shortcuts": Shortcuts(p); break;
                case "privacy": Privacy(p); break;
                case "about": About(p); break;
            }
            title.Text = Titles[Array.IndexOf(Names, wanted)];
            Panel old = title.Parent as Panel;
            if (old != null) old.Children.Remove(title);
            StackPanel all = Ui.Column(Ui.At(title, 30, 0, 0, 16), p);
            scroll.Content = all;
            scroll.ScrollToTop();
        }

        // ---- parts ----

        CheckBox Toggle(Pane p, string key, string title, string detail)
        {
            CheckBox c = Ui.Switch(title, detail, "set-" + key, state.Settings.B(key), delegate(bool on) { state.Set(key, on); });
            p.Row(c);
            p.On(Topic.Settings, delegate { c.IsChecked = state.Settings.B(key); });
            return c;
        }

        Segments Choose(Pane p, string key, string title, string detail, double width, params string[] idsAndTitles)
        {
            Segments s = new Segments(title, "set-" + key);
            for (int i = 0; i + 1 < idsAndTitles.Length; i += 2) s.Add(idsAndTitles[i], idsAndTitles[i + 1]);
            s.Width = width;
            s.Picked += delegate(string v) { state.Set(key, v); };
            p.Field(title, detail, s);
            p.On(Topic.Settings, delegate { s.Value = state.Settings.S(key); });
            return s;
        }

        static Picker Choices(string label, string id, double width)
        {
            Picker k = new Picker(label, id);
            k.Width = width;
            return k;
        }

        static TextBlock Small(string text) { return Ui.Line(text, Theme.Caption, "Ink3"); }

        /// <summary>A button that asks once more before it does something that cannot be undone.</summary>
        internal static FrameworkElement Sure(string word, string question, string yes, string id, Func<bool> enabled, Action act)
        {
            StackPanel s = Ui.Row();
            s.HorizontalAlignment = HorizontalAlignment.Right;
            Action reset = null;
            reset = delegate
            {
                s.Children.Clear();
                Button first = Ui.Button("Secondary", word, id, null);
                first.IsEnabled = enabled == null || enabled();
                first.Click += delegate
                {
                    s.Children.Clear();
                    Button go = Ui.Button("Primary", yes, id + "-yes", delegate { act(); reset(); }),
                           no = Ui.Button("Secondary", "Keep", id + "-no", delegate { reset(); });
                    if (question.Length > 0) s.Children.Add(Ui.Line(question, Theme.Callout, "Ink"));
                    s.Children.Add(Ui.At(go, 10, 0, 0, 0));
                    s.Children.Add(Ui.At(no, 6, 0, 0, 0));
                    Ui.Focus(no);
                };
                s.Children.Add(first);
            };
            s.Tag = reset;
            reset();
            return s;
        }

        static void Again(FrameworkElement sure) { ((Action)sure.Tag)(); }

        // ---- General ----

        void General(Pane p)
        {
            p.Section("How it works");
            Segments mode = new Segments("Mode", "set-mode");
            foreach (string m in new[] { "dry-run", "background", "drive", "guide" }) mode.Add(m, Modes.Title(m), Modes.Note(m));
            mode.Picked += delegate(string v) { state.Set("mode", v); };
            TextBlock note = Ui.Text("", Theme.Callout, "Ink2");
            p.Row(Ui.Column(Ui.Text("Mode", Theme.Body, "Ink"), Ui.At(mode, 0, 8, 0, 8), note));
            p.On(Topic.Settings, delegate
            {
                bool drive = state.Settings.B("drive_allowed");
                mode.Allow("drive", drive, drive ? Modes.Note("drive") : "Turn on Allow Drive in Safety first.");
                mode.Value = state.Settings.S("mode");
                note.Text = Modes.Note(state.Settings.S("mode"));
            });

            p.Section("Companion");
            Toggle(p, "show_companion", "Show the companion", "The orange drop that shows what Freefall is doing, and where.");
            CheckBox follow = Toggle(p, "follow_cursor", "Follow my pointer when idle", "Off: it stays away until there is something to do.");
            p.On(Topic.Settings, delegate { follow.IsEnabled = state.Settings.B("show_companion"); });
            Choose(p, "pointer_speed", "Pointer speed", "How fast it flies to the place it works at.", 210, "slow", "Slow", "normal", "Normal", "fast", "Fast");

            p.Section("Drawing on the screen");
            Toggle(p, "draw", "Let Freefall draw on my screen",
                "Boxes, arrows, numbered steps, notes and written answers. Esc clears them; click one to dismiss it.");
            Toggle(p, "draw_visible", "Let the model see its drawings",
                "On: the drawings are in the pictures the model gets, so it can check where it drew. Private mode never includes them.");

            p.Section("Start");
            CheckBox login = null;
            login = Ui.Switch("Open Freefall when I sign in", "It waits by the clock, ready for the talk keys.", "set-login", LoginItem.On,
                delegate(bool on)
                {
                    LoginItem.On = on;
                    login.IsChecked = LoginItem.On; // what Windows says, not what was asked
                });
            p.Row(login);
            p.Field("Welcome pages", "The first-run setup, from the start. Your settings and your consent stay.",
                Ui.Button("Secondary", "Open again", "set-welcome", host.OpenWelcome));
            p.Field("Panel", "Put it back in its corner above the taskbar.", Ui.Button("Secondary", "Reset place", "set-panel-reset", host.ResetPanel));
            p.Words("Dark or light follows Windows (Settings > Personalization > Colors).");
        }

        // ---- Voice ----

        static readonly string[] Languages = { "", "Detect automatically", "en", "English", "hi", "Hindi", "es", "Spanish", "fr", "French",
            "de", "German", "pt", "Portuguese", "it", "Italian", "ar", "Arabic", "zh", "Chinese", "ja", "Japanese", "ko", "Korean", "ru", "Russian" };

        void VoicePane(Pane p)
        {
            state.List("mics");
            state.List("speech");
            p.Section("Microphone");
            Picker mic = Choices("Microphone", "set-microphone", 250);
            mic.Opening += delegate { state.List("mics"); };
            mic.Picked += delegate(string id) { state.Set("microphone", id); };
            p.Field("Microphone", null, mic);
            p.On(Topic.Mics | Topic.Settings, delegate
            {
                string now = state.Settings.S("microphone");
                List<Choice> all = new List<Choice>();
                all.Add(new Choice("", "System default"));
                foreach (KeyValuePair<string, string> m in state.Mics) if (m.Key.Length > 0) all.Add(new Choice(m.Key, m.Value));
                if (now.Length > 0 && !all.Exists(delegate(Choice c) { return c.Id == now; }))
                    all.Add(new Choice(now, "Not connected", "The system default is used until it is back"));
                mic.Set(all, now);
            });
            p.Field("Windows permission", "Windows can keep every app off the microphone. Freefall hears nothing then.",
                Ui.Button("Secondary", "Open Windows settings", "set-mic-permission", delegate { Updates.Open("ms-settings:privacy-microphone"); }));
            p.Words("The microphone is open while you hold the talk keys or the button, and while Hands-free is on. Never otherwise.");

            p.Section("Speech to text, on this PC");
            Picker stt = Choices("Understand speech with", "set-stt", 250);
            stt.Picked += delegate(string id) { state.Set("stt", id); };
            p.Field("Understand speech with", null, stt);
            p.On(Topic.Speech | Topic.Settings, delegate
            {
                string now = state.Settings.S("stt");
                List<Choice> all = new List<Choice>();
                all.Add(new Choice("", "Automatic", "The model that is downloaded"));
                foreach (SpeechInfo m in state.SpeechModels ?? new List<SpeechInfo>())
                    if (m.State == "ready" || m.Id == now) all.Add(new Choice(m.Id, m.Name, m.State == "ready" ? null : "Not downloaded"));
                if (now.Length > 0 && now != "off" && !all.Exists(delegate(Choice c) { return c.Id == now; })) all.Add(new Choice(now, now));
                all.Add(new Choice("off", "Off", "Type instead"));
                stt.Set(all, now);
            });
            Picker language = Choices("Language you speak", "set-language", 250);
            List<Choice> spoken = new List<Choice>();
            for (int i = 0; i < Languages.Length; i += 2) spoken.Add(new Choice(Languages[i], Languages[i + 1]));
            language.Picked += delegate(string id) { state.Set("stt_language", id); };
            p.Field("Language you speak", null, language);
            p.On(Topic.Settings, delegate { language.Set(spoken, state.Settings.S("stt_language")); });
            StackPanel models = p.Place();
            p.On(Topic.Speech | Topic.Settings, delegate { SpeechRows.Fill(state, models); });
            TextBlock speechNote = p.Words("");
            p.On(Topic.Speech, delegate
            {
                speechNote.Text = state.SpeechNote.Length > 0 ? state.SpeechNote
                    : "Each model is downloaded once. Your voice then becomes text on this PC and goes nowhere.";
            });

            p.Section("Hands-free");
            CheckBox live = Ui.Switch("Hands-free", "\u00A0", "set-live", state.Live, delegate(bool on) { state.SetLive(on); });
            TextBlock detail = (TextBlock)((StackPanel)live.Content).Children[1];
            p.Row(live);
            p.On(Topic.Live, delegate
            {
                live.IsChecked = state.Live || state.LiveWanted;
                detail.Text = state.LiveError.Length > 0 ? state.LiveError
                    : state.Live && state.LiveDetail.Length > 0 ? state.LiveDetail
                    : "Keeps the microphone open and acts on what you say to Freefall. No keys to hold.";
                Ui.Paint(detail, TextBlock.ForegroundProperty, state.LiveError.Length > 0 ? "CutawayText" : "Ink2");
            });
            Picker runs = Choices("Hands-free runs", "set-live-provider", 250);
            runs.Picked += delegate(string id) { state.Set("live_provider", id); };
            p.Field("Listens", "On this PC nothing you say leaves it.", runs);
            p.On(Topic.Settings | Topic.Keys, delegate
            {
                string now = state.Settings.S("live_provider");
                List<Choice> all = new List<Choice>();
                all.Add(new Choice("local", "On this PC", "Free, no account"));
                all.Add(new Choice("gemini-live:gemini-live-1", "Gemini Live", Credentials.Has("GEMINI_API_KEY") ? "Your voice goes to Google" : "Needs a Gemini key (Model)"));
                all.Add(new Choice("openai-realtime:gpt-realtime-2.1", "OpenAI Realtime", Credentials.Has("OPENAI_API_KEY") ? "Your voice goes to OpenAI" : "Needs an OpenAI key (Model)"));
                if (!all.Exists(delegate(Choice c) { return c.Id == now; })) all.Add(new Choice(now, now));
                runs.Set(all, now);
            });
            CheckBox nameless = Toggle(p, "live_nameless", "No name needed", "Off: it answers right away after you switch it on and after each answer. After a pause it waits for \u201CFreefall\u201D. "
                + "On: every sentence that sounds like a request counts, from a video or a call too.");
            p.On(Topic.Settings, delegate { nameless.IsEnabled = state.Settings.S("live_provider") == "local"; });

            p.Section("Spoken replies");
            CheckBox speak = Toggle(p, "speak_replies", "Speak replies", "Off by default. Answers are always written; this reads them out loud too.");
            Picker voice = Choices("Voice", "set-voice", 250);
            voice.Picked += delegate(string id) { state.Set("voice_name", id); };
            voice.Opening += delegate { FillVoices(voice, true); };
            FrameworkElement voiceRow = p.Field("Voice", null, voice);
            FillVoices(voice, false);
            Slider rate = new Slider();
            rate.SetResourceReference(StyleProperty, "Slide");
            rate.Width = 170;
            rate.Maximum = 1;
            rate.SmallChange = 0.05;
            rate.LargeChange = 0.1;
            rate.Value = state.Settings.D("voice_rate");
            Ui.Name(rate, "Speech rate", "set-voice-rate");
            rate.ValueChanged += delegate { state.Set("voice_rate", Math.Round(rate.Value, 2)); };
            FrameworkElement rateRow = p.Field("Rate", null, Ui.Row(Small("Slow"), Ui.At(rate, 9, 0, 9, 0), Small("Fast")));
            FrameworkElement testRow = p.Field("Test", "One sample sentence in this voice.",
                Ui.Button("Secondary", "Play", "set-voice-test", host.TestVoice));
            p.On(Topic.Settings, delegate
            {
                bool on = state.Settings.B("speak_replies");
                voiceRow.IsEnabled = rateRow.IsEnabled = testRow.IsEnabled = on;
                voiceRow.Opacity = rateRow.Opacity = testRow.Opacity = on ? 1 : 0.55;
            });
            p.Words("Spoken by Windows on this PC. The talk keys, Stop or Esc silence it at once.");
        }

        void FillVoices(Picker voice, bool load)
        {
            string now = state.Settings.S("voice_name");
            List<Choice> all = new List<Choice>();
            all.Add(new Choice("", "Windows default"));
            if (load) foreach (string n in host.VoiceNames()) all.Add(new Choice(n, n));
            if (now.Length > 0 && !all.Exists(delegate(Choice c) { return c.Id == now; })) all.Add(new Choice(now, now));
            voice.Set(all, now);
        }

        // ---- Model ----

        void Model(Pane p)
        {
            state.List("models");
            p.Section("On this PC (Ollama)");
            StackPanel models = p.Place();
            p.On(Topic.Models | Topic.Settings | Topic.Connection, delegate { ModelRows.Installed(state, models); });
            p.Words("Free and private: no account, no key, and what Freefall sees stays here.");

            p.Section("Download a model");
            StackPanel pull = p.Place();
            TextBox nameBox = Ui.Field("Model name", "set-pull-name", pullName);
            nameBox.Width = 190;
            nameBox.TextChanged += delegate { pullName = nameBox.Text; };
            Button get = Ui.Button("Secondary", "Download", "set-pull", delegate { if (pullName.Trim().Length > 0) state.PullModel(pullName); });
            nameBox.KeyDown += delegate(object s, KeyEventArgs e)
            {
                if (e.Key != Key.Enter || pullName.Trim().Length == 0) return;
                e.Handled = true;
                state.PullModel(pullName);
            };
            p.Field("By name", "From ollama.com/library. Pick one that sees pictures.", nameBox, Ui.At(get, 8, 0, 0, 0));
            p.On(Topic.Models, delegate { ModelRows.Downloads(state, pull); get.IsEnabled = state.Pull == null || state.Pull.State != "running"; });

            Expander hosted = Fold("Use a hosted provider instead (optional)", "set-hosted", hostedOpen || state.Hosted, delegate(bool open) { hostedOpen = open; });
            hosted.Content = Hosted();
            p.Children.Add(Ui.At(hosted, 0, 18, 0, 0));
            Expander advanced = Fold("Advanced", "set-advanced", advancedOpen, delegate(bool open) { advancedOpen = open; });
            advanced.Content = Advanced();
            p.Children.Add(Ui.At(advanced, 0, 4, 0, 0));
        }

        internal static Expander Fold(string title, string id, bool open, Action<bool> changed)
        {
            Expander e = new Expander();
            e.SetResourceReference(StyleProperty, "Fold");
            e.Header = Ui.Line(title, Theme.Body, "Ink", true);
            Ui.Name(e, title, id);
            e.IsExpanded = open;
            e.Expanded += delegate { changed(true); };
            e.Collapsed += delegate { changed(false); };
            return e;
        }

        /// <summary>The rows of a pane built on the side, without its own card.</summary>
        internal static void Unwrap(Pane from, StackPanel to)
        {
            StackPanel rows = (StackPanel)((Border)from.Children[0]).Child;
            List<UIElement> all = new List<UIElement>();
            foreach (UIElement e in rows.Children) all.Add(e);
            rows.Children.Clear();
            bool first = to.Parent is StackPanel && ((StackPanel)to.Parent).Children.IndexOf(to) == 0;
            for (int i = 0; i < all.Count; i++)
            {
                Border b = all[i] as Border;
                if (b != null && i == 0 && !first)
                {
                    b.BorderThickness = new Thickness(0, 1, 0, 0);
                    Ui.Paint(b, Border.BorderBrushProperty, "Hairline");
                }
                to.Children.Add(all[i]);
            }
        }

        UIElement Hosted()
        {
            Pane p = new Pane();
            p.Section(null);
            string now = state.Settings.S("provider");
            if (vendor.Length == 0)
            {
                vendor = state.Hosted ? now.Split(':')[0] : Provider.All[0].Vendor;
                if (Provider.ByVendor(vendor) == null) vendor = Provider.All[0].Vendor;
                hostedModel = state.Hosted && now.IndexOf(':') > 0 ? now.Substring(now.IndexOf(':') + 1) : Provider.ByVendor(vendor).Model;
            }
            TextBlock about = Ui.Text("Not needed: Freefall works without it. A hosted model can be quicker and smarter, but it costs money, and what Freefall "
                + "sees goes to that company. Nothing is sent before you saved a key, picked it here and said yes to who gets data.", Theme.Callout, "Ink2");
            p.Row(about);
            Picker who = Choices("Provider", "set-hosted-provider", 250);
            List<Choice> all = new List<Choice>();
            foreach (Provider x in Provider.All) all.Add(new Choice(x.Vendor, x.Name));
            p.Field("Provider", null, who);
            TextBox model = Ui.Field("Hosted model name", "set-hosted-model", hostedModel);
            model.Width = 250;
            model.FontFamily = Theme.Mono;
            model.FontSize = 12;
            p.Field("Model", null, model);
            StackPanel key = p.Place(), use = p.Place();
            Action draw = null;
            draw = delegate { who.Set(all, vendor); FillKey(key, draw); FillUse(use, draw); };
            who.Picked += delegate(string v)
            {
                vendor = v;
                hostedModel = model.Text = Provider.ByVendor(v).Model;
                replacing = false;
                keyNote = "";
                draw();
            };
            model.TextChanged += delegate { hostedModel = model.Text; FillUse(use, draw); };
            draw();
            pane.On(Topic.Settings | Topic.Keys, delegate { FillUse(use, draw); });
            return p;
        }

        void FillKey(StackPanel to, Action draw)
        {
            to.Children.Clear();
            Pane p = new Pane();
            p.Section(null);
            Provider x = Provider.ByVendor(vendor);
            if (Credentials.Has(x.KeyName) && !replacing)
            {
                FrameworkElement delete = Sure("Delete", "Delete this key?", "Delete", "set-key-delete", null, delegate
                {
                    Credentials.Delete(x.KeyName);
                    if (Disclosure.Company(state.Settings.S("provider")) != null && state.Settings.S("provider").StartsWith(x.Vendor + ":")) state.Set("provider", "");
                    keyNote = "";
                    state.KeysChanged();
                    draw();
                });
                Button replace = Ui.Button("Secondary", "Replace", "set-key-replace", delegate { replacing = true; keyNote = ""; draw(); });
                p.Field("API key", "Saved in Windows Credential Manager.", replace, Ui.At(delete, 8, 0, 0, 0));
            }
            else
            {
                PasswordBox box = new PasswordBox();
                box.SetResourceReference(StyleProperty, "Secret");
                box.Width = 250;
                box.MaxLength = 1000;
                Ui.Name(box, x.Name + " API key", "set-key");
                Action save = delegate
                {
                    string problem = Credentials.Save(x.KeyName, box.Password);
                    box.Clear();
                    keyNote = problem ?? "";
                    if (problem == null)
                    {
                        replacing = false;
                        state.KeysChanged();
                    }
                    draw();
                };
                box.KeyDown += delegate(object s, KeyEventArgs e) { if (e.Key == Key.Enter) { e.Handled = true; save(); } };
                Button ok = Ui.Button("Secondary", "Save", "set-key-save", save);
                p.Field("API key", "Get one at " + x.KeyPage + ".", box, Ui.At(ok, 8, 0, 0, 0));
            }
            if (keyNote.Length > 0)
            {
                TextBlock t = Ui.Text(keyNote, Theme.Callout, "CutawayText");
                Ui.Name(t, null, "set-key-note");
                p.Row(t);
            }
            Unwrap(p, to);
        }

        void FillUse(StackPanel to, Action draw)
        {
            to.Children.Clear();
            Pane p = new Pane();
            p.Section(null);
            Provider x = Provider.ByVendor(vendor);
            string wanted = x.Vendor + ":" + hostedModel.Trim(), now = state.Settings.S("provider");
            string who = Disclosure.Company(wanted);
            if (now == wanted)
                p.Field("In use", "Your screen, voice and the text of the app you are using go to " + who + " while Freefall works.",
                    Ui.Button("Primary", "Back to this PC", "set-hosted-stop", delegate { state.Set("provider", ""); }));
            else
            {
                Button use = Ui.Button("Secondary", "Use " + x.Name, "set-hosted-use", delegate { state.Set("provider", wanted); });
                bool key = Credentials.Has(x.KeyName);
                use.IsEnabled = key && hostedModel.Trim().Length > 0;
                p.Field("Use it for planning", key ? "Data then goes to " + who + ". Freefall asks you before the first request." : "Save a key first.", use);
            }
            Unwrap(p, to);
        }

        UIElement Advanced()
        {
            Pane p = new Pane();
            p.Section(null);
            Toggle(p, "start_ollama", "Start Ollama when it is needed", "Freefall starts it for the model on this PC.");
            p.Field("Ollama folder", "The folder with ollama.exe. Empty: the usual places.", Edit("ollama_dir", "Ollama folder", "Find it for me"));
            Toggle(p, "start_brain", "Start the brain by itself", "The part that plans runs on this PC as its own program.");
            p.Field("Brain address", "Only change this if you run a brain yourself.", Edit("brain_url", "Brain address", null));
            foreach (Topic t in new[] { Topic.Settings }) pane.On(t, delegate { p.Changed(Topic.Settings); });
            return p;
        }

        /// <summary>A text setting: saved when the field is left or Enter is pressed. Empty takes the default.</summary>
        TextBox Edit(string key, string label, string hint)
        {
            TextBox t = Ui.Field(label, "set-" + key, state.Settings.S(key));
            t.Width = 250;
            if (hint != null) t.ToolTip = "Empty: " + hint;
            Action save = delegate
            {
                string v = t.Text.Trim();
                state.Set(key, v.Length == 0 ? (string)Settings.Default(key) : v);
                t.Text = state.Settings.S(key);
            };
            t.LostKeyboardFocus += delegate { save(); };
            t.KeyDown += delegate(object s, KeyEventArgs e) { if (e.Key == Key.Enter) { e.Handled = true; save(); } };
            return t;
        }

        // ---- Safety ----

        void Safety(Pane p)
        {
            p.Section("Questions");
            Toggle(p, "confirmations", "Ask before sending, deleting, paying or entering a password",
                "Off: Freefall asks only before quitting an app or closing a window or tab.");
            Slider wait = new Slider();
            wait.SetResourceReference(StyleProperty, "Slide");
            wait.Width = 190;
            wait.Minimum = 3;
            wait.Maximum = 60;
            wait.TickFrequency = 1;
            wait.IsSnapToTickEnabled = true;
            wait.SmallChange = 1;
            wait.LargeChange = 5;
            wait.Value = state.Settings.I("countdown");
            Ui.Name(wait, "Seconds a question waits", "set-countdown");
            TextBlock seconds = Ui.Line("", Theme.Body, "Ink", true);
            seconds.Width = 36;
            seconds.TextAlignment = TextAlignment.Right;
            Ui.Name(seconds, null, "set-countdown-value");
            wait.ValueChanged += delegate { state.Set("countdown", (int)wait.Value); };
            p.Field("How long a question waits", "If you do not answer, Freefall does not do it.", Ui.Row(wait, Ui.At(seconds, 8, 0, 0, 1)));
            p.On(Topic.Settings, delegate { seconds.Text = state.Settings.I("countdown") + " s"; });

            p.Section("Apps it opens");
            Toggle(p, "raise_apps", "Bring them to the front", "Unless you type or click somewhere else meanwhile: then they open behind your window.");

            p.Section("Your mouse and keyboard");
            Toggle(p, "drive_allowed", "Allow Drive", "Drive uses your real mouse and keyboard. Move the mouse to take over, press Esc twice to stop.");
            Choose(p, "pointer_tolerance", "When the pointer drifts", "Assistive: small movements are not a takeover. Used in Drive and Dry-run.", 210,
                "standard", "Standard", "assistive", "Assistive");

            p.Section("Stop");
            p.Field("Stop everything", "In every mode, from any app. It cannot be turned off.",
                Ui.Row(Ui.Keycaps("escape"), Ui.At(Ui.Keycaps("escape"), 4, 0, 0, 0)));
        }

        // ---- Shortcuts ----

        void Shortcuts(Pane p)
        {
            p.Section("Keys");
            List<ShortcutBox> boxes = new List<ShortcutBox>();
            string[][] rows =
            {
                new[] { "talk_key", "Talk (hold)", "Hold it, speak, let go." },
                new[] { "open_key", "Open the panel", "From any app." },
                new[] { "stop_key", "Also stop with", "One more way to stop, besides Esc twice." }
            };
            foreach (string[] row in rows)
            {
                string key = row[0];
                ShortcutBox box = new ShortcutBox(row[1], "key-" + key.Replace("_key", ""), key == "talk_key", key != "talk_key",
                    delegate { return state.Settings.S(key); },
                    delegate
                    {
                        List<string> others = new List<string>();
                        foreach (string o in new[] { "talk_key", "open_key", "stop_key" }) if (o != key) others.Add(state.Settings.S(o));
                        return others.ToArray();
                    },
                    delegate(string chord) { state.Set(key, chord); return true; }, state.PauseKeys);
                boxes.Add(box);
                p.Field(row[1], row[2], box);
            }
            p.On(Topic.Settings, delegate { foreach (ShortcutBox b in boxes) b.Show(); });
            p.Field("Stop everything", "Always on.", Ui.Row(Ui.Keycaps("escape"), Ui.At(Ui.Keycaps("escape"), 4, 0, 0, 0)));
            p.Words("Keys that Windows and most apps need (copy, paste, switching windows and others) are refused.");
            Button reset = Ui.Button("Link", "Back to Ctrl+Win and Ctrl+Alt+Space", "key-reset", delegate
            {
                state.Set("talk_key", Settings.Default("talk_key"));
                state.Set("open_key", Settings.Default("open_key"));
                state.Set("stop_key", "");
            });
            reset.HorizontalAlignment = HorizontalAlignment.Left;
            p.Children.Add(Ui.At(reset, 1, 8, 0, 0));
            p.On(Topic.Settings, delegate
            {
                Ui.Show(reset, state.Settings.S("talk_key") != (string)Settings.Default("talk_key")
                    || state.Settings.S("open_key") != (string)Settings.Default("open_key") || state.Settings.S("stop_key").Length > 0);
            });
        }

        // ---- Privacy ----

        void Privacy(Pane p)
        {
            state.List("apps");
            state.List("memory");
            state.List("notes");
            p.Section("What Freefall sees");
            Segments share = new Segments("Share", "set-capture");
            share.Add("screen", "Whole screen");
            share.Add("app", "Private mode: one app");
            share.Width = 330;
            share.Picked += delegate(string v) { state.Set("capture", v); };
            p.Field("Share", null, share);
            Picker app = Choices("App to share", "set-private-app", 250);
            app.Opening += delegate { state.List("apps"); };
            app.Picked += delegate(string v) { state.Set("private_app", v); };
            FrameworkElement appRow = p.Field("App to share", "Only its windows are seen.", app);
            TextBlock scope = Ui.Text("", Theme.Callout, "Ink2");
            TextBlock who = Ui.Text("", Theme.Body, "Ink", true);
            Ui.Name(who, null, "set-who");
            p.Row(Ui.Column(who, Ui.At(scope, 0, 3, 0, 0)));
            p.On(Topic.Settings | Topic.Apps | Topic.Connection, delegate
            {
                bool one = state.Settings.S("capture") == "app";
                string program = state.Settings.S("private_app");
                share.Value = one ? "app" : "screen";
                Ui.Show(appRow, one);
                List<Choice> all = new List<Choice>();
                foreach (AppInfo a in AppChoices.ByProgram(state, program)) all.Add(new Choice(a.Program, a.App, a.Title));
                app.Set(all, program, program.Length == 0 ? "Pick an app" : AppChoices.Title(state, program));
                List<string> to = new List<string>(state.Recipients);
                string planner = Disclosure.Company(state.Settings.S("provider"));
                if (planner != null && !to.Contains(planner)) to.Insert(0, planner);
                who.Text = Disclosure.Indicator(one, AppChoices.Title(state, program), to, false, state.VoiceLocal) + ".";
                scope.Text = Disclosure.Scope(one, to.Count == 0);
            });
            Toggle(p, "see_freefall", "Let the model see Freefall",
                "Off: the panel, the companion and this window are left out of the pictures it gets, and out of screenshots and screen sharing.");

            p.Section("Memory");
            Toggle(p, "memory", "Remember my recent tasks and preferences",
                "Kept only on this PC. A short summary goes to the model you picked with each request, so it plans with your context.");
            StackPanel memory = p.Place();
            p.On(Topic.Memory, delegate { FillMemory(memory); });

            p.Section("Notes for one app");
            p.Row(Ui.Text("What the model should follow in one app only, such as how to sign emails in your mail app. "
                + "They never turn questions off.", Theme.Callout, "Ink2"));
            StackPanel notes = p.Place();
            Picker forApp = Choices("App for the note", "set-note-app", 200);
            TextBox text = Ui.Field("Note", "set-note-text", noteText);
            text.MaxLength = 200;
            Button add = Ui.Button("Secondary", "Add", "set-note-add", null);
            Action addNote = delegate
            {
                if (noteApp.Length == 0 || noteText.Trim().Length == 0) return;
                state.Note(noteApp, noteText.Trim());
                text.Text = "";
                state.List("notes");
            };
            add.Click += delegate { addNote(); };
            text.KeyDown += delegate(object s, KeyEventArgs e) { if (e.Key == Key.Enter) { e.Handled = true; addNote(); } };
            forApp.Opening += delegate { state.List("apps"); };
            Action enable = delegate { add.IsEnabled = noteApp.Length > 0 && noteText.Trim().Length > 0; };
            forApp.Picked += delegate(string v) { noteApp = v; enable(); pane.Changed(Topic.Apps); };
            text.TextChanged += delegate { noteText = text.Text; enable(); };
            enable();
            DockPanel line = new DockPanel();
            DockPanel.SetDock(forApp, Dock.Left);
            DockPanel.SetDock(add, Dock.Right);
            line.Children.Add(forApp);
            line.Children.Add(Ui.At(add, 8, 0, 0, 0));
            line.Children.Add(Ui.At(text, 8, 0, 0, 0));
            p.Row(Ui.Column(Ui.At(Ui.Text("New note, one line", Theme.Callout, "Ink2"), 0, 0, 0, 6), line));
            p.On(Topic.Apps, delegate
            {
                List<Choice> all = new List<Choice>();
                foreach (AppInfo a in AppChoices.ByProgram(state, "")) all.Add(new Choice(a.App, a.App));
                if (noteApp.Length > 0 && !all.Exists(delegate(Choice c) { return c.Id == noteApp; })) all.Add(new Choice(noteApp, noteApp));
                forApp.Set(all, noteApp, noteApp.Length == 0 ? "Pick an open app" : null);
            });
            p.On(Topic.Notes, delegate { FillNotes(notes); });
            TextBlock goes = p.Words("");
            p.On(Topic.Settings, delegate { goes.Text = Disclosure.Notes(Disclosure.Company(state.Settings.S("provider"))); });

            p.Section("Windows permission");
            p.Field("Microphone", "Windows decides whether apps may use it: Settings > Privacy > Microphone, \u201CAllow desktop apps\u201D.",
                Ui.Button("Secondary", "Open", "set-mic-privacy", delegate { Updates.Open("ms-settings:privacy-microphone"); }));
        }

        void FillMemory(StackPanel to)
        {
            to.Children.Clear();
            Pane p = new Pane();
            p.Section(null);
            List<MemoryItem> all = state.Memory ?? new List<MemoryItem>();
            if (all.Count == 0) p.Row(Ui.Text(state.Memory == null ? "Looking" : "Nothing remembered yet.", Theme.Body, "Ink2"));
            else
            {
                StackPanel lines = new StackPanel();
                foreach (MemoryItem m in all)
                {
                    TextBlock kind = Ui.Text(m.Kind == "preference" ? "Preference" : "Task", Theme.Callout, "Ink3");
                    kind.Width = 78;
                    TextBlock what = Ui.Text(m.Text, Theme.Callout, "Ink");
                    DockPanel d = new DockPanel();
                    DockPanel.SetDock(kind, Dock.Left);
                    d.Children.Add(kind);
                    d.Children.Add(what);
                    d.Margin = new Thickness(0, 2, 0, 2);
                    lines.Children.Add(d);
                }
                p.Row(lines);
            }
            p.Field("Clear memory", "Forgets all of it.", Sure("Clear", "Forget everything?", "Clear", "set-memory-clear",
                delegate { return all.Count > 0; }, delegate { state.Clear("memory"); }));
            Unwrap(p, to);
        }

        void FillNotes(StackPanel to)
        {
            to.Children.Clear();
            if (state.Notes == null || state.Notes.Count == 0) return;
            Pane p = new Pane();
            p.Section(null);
            foreach (AppNotes n in state.Notes)
            {
                string app = n.App;
                p.Field(app, string.Join("\n", n.Lines.ToArray()), Sure("Remove", "Remove all of them?", "Remove", "set-note-remove", null, delegate
                {
                    state.Note(app, "");
                    state.List("notes");
                }));
            }
            Unwrap(p, to);
        }

        // ---- About ----

        void About(Pane p)
        {
            p.Section(null);
            StackPanel words = Ui.Column(Ui.Text("Freefall", 18, "Ink", true),
                Ui.At(Ui.Text("Version " + Program.Version + ". Free and open source. Runs on this PC.", Theme.Callout, "Ink2"), 0, 2, 0, 0));
            p.Row(Ui.Row(new DropMark(46, true), Ui.At(words, 12, 0, 0, 0)));
            p.Field("Project page", "Code, help and release notes.", Ui.Button("Secondary", "Open", "about-page", delegate { Updates.Open(Updates.Pages); }));

            p.Section("Updates");
            TextBlock answer = Ui.Text("Asks GitHub which version is the newest. It only tells you; nothing is downloaded.", Theme.Callout, "Ink2");
            Ui.Name(answer, null, "about-update-answer");
            Ui.Live(answer);
            Button check = null;
            Button page = Ui.Button("Secondary", "Download page", "about-update-page", delegate { Updates.OpenPage(state.UpdatePage); });
            Ui.Show(page, false);
            check = Ui.Button("Secondary", "Check now", "about-update", delegate
            {
                check.IsEnabled = false;
                answer.Text = "Asking GitHub";
                host.CheckUpdates(delegate(Updates.Answer a)
                {
                    check.IsEnabled = true;
                    answer.Text = a.Text;
                    Ui.Show(page, a.Newer != null);
                    Ui.Announce(answer);
                });
            });
            StackPanel left = Ui.Column(Ui.Text("Check for updates", Theme.Body, "Ink"), Ui.At(answer, 0, 2, 0, 0));
            left.VerticalAlignment = VerticalAlignment.Center;
            p.Row(Ui.Split(left, Ui.At(page, 10, 0, 0, 0), Ui.At(check, 10, 0, 0, 0)));
            Toggle(p, "update_daily", "Check once a day", "Off: Freefall asks only when you click the button.");

            p.Section("Something not working?");
            Button report = null;
            report = Ui.Button("Secondary", "Copy a report", "about-report", delegate { Copying.Report(state, report, "Copy a report"); });
            p.Field("Report", Disclosure.Report, report);
            p.Field("Logs", "What Freefall wrote about its own problems. No keys and no request text.", Ui.Button("Secondary", "Open folder", "about-logs", delegate
            {
                System.IO.Directory.CreateDirectory(Paths.Logs);
                Updates.Open(Paths.Logs);
            }));
            TextBlock versions = p.Words("");
            p.On(Topic.Connection, delegate
            {
                versions.Text = "Engine " + (state.EngineVersion.Length > 0 ? state.EngineVersion : "not running") + ", Windows " + Environment.OSVersion.Version + ".";
            });
        }
    }

    /// <summary>
    /// A download in a list. News about its progress only moves the bar: the
    /// rows stay, and with them the keyboard focus on Cancel.
    /// </summary>
    static class Progress
    {
        /// <summary>True (and the list emptied) when it has to be built again.</summary>
        public static bool Rebuild(StackPanel list, string signature)
        {
            if ((string)list.Tag == signature) return false;
            list.Tag = signature;
            list.Children.Clear();
            return true;
        }

        static string Words(double part)
        {
            return part <= 0 ? "Starting the download" : "Downloading, " + Math.Floor(part * 100) + " %";
        }

        public static void Row(Pane p, string title, string id, double part, Button cancel, string barId)
        {
            ProgressBar bar = Ui.Bar("Download progress", barId);
            bar.Width = 140;
            bar.Value = part;
            bar.Tag = id;
            TextBlock words = Ui.Text(Words(part), Theme.Callout, "Ink2");
            words.Tag = id;
            StackPanel left = Ui.Column(Ui.Text(title, Theme.Body, "Ink"), Ui.At(words, 0, 2, 0, 0));
            p.Row(Ui.Split(left, Ui.At(bar, 14, 0, 0, 0), Ui.At(cancel, 12, 0, 0, 0)));
        }

        public static void Move(DependencyObject list, string id, double part)
        {
            foreach (object child in LogicalTreeHelper.GetChildren(list))
            {
                ProgressBar bar = child as ProgressBar;
                if (bar != null && (string)bar.Tag == id) bar.Value = part;
                TextBlock words = child as TextBlock;
                if (words != null && (string)words.Tag == id) words.Text = Words(part);
                DependencyObject d = child as DependencyObject;
                if (d != null) Move(d, id, part);
            }
        }
    }

    /// <summary>The models of Ollama on this PC: in Settings and on the welcome page.</summary>
    static class ModelRows
    {
        /// <summary>Automatic, then every installed model.</summary>
        public static void Installed(AppState state, StackPanel to)
        {
            to.Children.Clear();
            Pane p = new Pane();
            p.Section(null);
            string now = state.Settings.S("provider");
            string used = state.Planner.StartsWith("ollama:") ? state.Planner.Substring(7) : "";
            if (state.Models == null || state.Models.Count > 0)
                p.Field("Automatic", "Freefall picks a model that is installed.", UseButton(state, "", now.Length == 0, "Automatic"));
            if (state.Models == null) p.Row(Ui.Text("Looking for models", Theme.Body, "Ink2"));
            else if (state.Models.Count == 0)
            {
                TextBlock none = Ui.Text(state.ModelsNote.Length > 0 ? state.ModelsNote : "No model is installed yet. Download one below.", Theme.Body, "Ink2");
                Ui.Name(none, null, "models-none");
                p.Row(none);
            }
            else
                foreach (ModelInfo m in state.Models)
                {
                    List<string> facts = new List<string>();
                    if (m.Size > 0) facts.Add(Ui.Size(m.Size));
                    facts.Add(m.Vision ? "sees the screen" : "reads text only");
                    if (m.Loaded) facts.Add("in memory now");
                    if (now.Length == 0 && m.Name == used) facts.Add("picked for you");
                    p.Field(m.Name, string.Join(" \u00B7 ", facts.ToArray()), UseButton(state, "ollama:" + m.Name, now == "ollama:" + m.Name, m.Name));
                }
            string mine = now.StartsWith("ollama:") ? now.Substring(7) : "";
            if (mine.Length > 0 && state.Models != null && !state.Models.Exists(delegate(ModelInfo m) { return m.Name == mine; }))
                p.Field(mine, "Chosen, but not installed. Download it below, or pick another.", Ui.Line("Missing", Theme.Caption, "CutawayText"));
            SettingsView.Unwrap(p, to);
        }

        static FrameworkElement UseButton(AppState state, string provider, bool on, string title)
        {
            if (on)
            {
                StackPanel s = Ui.Row(new Icon(Glyphs.Check, 12, "OkText"), Ui.At(Ui.Line("In use", Theme.Callout, "OkText", true), 6, 0, 0, 1));
                return s;
            }
            Button b = Ui.Button("Secondary", "Use", "use-model", delegate { state.Set("provider", provider); });
            Ui.Name(b, "Use " + title);
            return b;
        }

        /// <summary>The download that runs, and the models worth downloading.</summary>
        public static void Downloads(AppState state, StackPanel to)
        {
            PullInfo now = state.Pull;
            string sign = now != null ? now.Name + "\n" + now.State + "\n" + now.Error : "";
            foreach (ModelInfo m in state.Models ?? new List<ModelInfo>()) sign += "\n" + m.Name;
            if (!Progress.Rebuild(to, sign)) { if (now != null) Progress.Move(to, now.Name, now.Progress); return; }
            Pane p = new Pane();
            p.Section(null);
            if (now != null && now.State == "running")
                Progress.Row(p, now.Name, now.Name, now.Progress, Ui.Button("Secondary", "Cancel", "set-pull-cancel", delegate { state.PullModel(""); }), "set-pull-progress");
            else if (now != null && now.State == "error")
                p.Row(Ui.Text(now.Name + ": " + (now.Error.Length > 0 ? now.Error : "the download stopped. Try again."), Theme.Body, "CutawayText"));
            foreach (Phrases.Model m in Phrases.Models)
            {
                Phrases.Model model = m;
                if (state.Models != null && state.Models.Exists(delegate(ModelInfo x) { return x.Name == model.Name; })) continue;
                if (now != null && now.State == "running" && now.Name == model.Name) continue;
                Button b = Ui.Button("Secondary", "Download", "set-pull-suggested", delegate { state.PullModel(model.Name); });
                Ui.Name(b, "Download " + model.Name + ", " + model.Size);
                b.IsEnabled = now == null || now.State != "running";
                p.Field(model.Name + (model.Size.Length > 0 ? "  (" + model.Size + ")" : ""), model.Note, b);
            }
            SettingsView.Unwrap(p, to);
        }
    }

    /// <summary>The on-device speech models with Download, progress, Use and Remove: in Settings and on the welcome page.</summary>
    static class SpeechRows
    {
        public static void Fill(AppState state, StackPanel to)
        {
            List<SpeechInfo> all = state.SpeechModels;
            string sign = all == null ? "null" : state.SpeechNote + "\n" + state.Settings.S("stt") + "\n" + state.Stt;
            foreach (SpeechInfo m in all ?? new List<SpeechInfo>()) sign += "\n" + m.Id + "\n" + m.State + "\n" + m.Error;
            if (!Progress.Rebuild(to, sign))
            {
                foreach (SpeechInfo m in all ?? new List<SpeechInfo>()) if (m.State == "installing") Progress.Move(to, m.Id, m.Progress);
                return;
            }
            Pane p = new Pane();
            p.Section(null);
            if (all == null) p.Row(Ui.Text("Looking for speech models", Theme.Body, "Ink2"));
            else if (all.Count == 0)
                p.Row(Ui.Text(state.SpeechNote.Length > 0 ? state.SpeechNote : "No speech model fits this PC. You can type instead.", Theme.Body, "Ink2"));
            else
            {
                bool busy = all.Exists(delegate(SpeechInfo x) { return x.State == "installing"; });
                string used = state.Settings.S("stt");
                if (used.Length == 0) used = state.Stt;
                foreach (SpeechInfo m in all) Row(state, p, m, busy, used);
            }
            SettingsView.Unwrap(p, to);
        }

        static void Row(AppState state, Pane p, SpeechInfo m, bool busy, string used)
        {
            string id = m.Id, size = m.SizeMb > 0 ? Ui.Size(m.SizeMb * 1e6) : "";
            string title = m.Name + (size.Length > 0 ? "  (" + size + ")" : "");
            switch (m.State)
            {
                case "installing":
                    Progress.Row(p, title, id, m.Progress,
                        Named("Secondary", "Cancel", "Cancel the download of " + m.Name, "speech-cancel", delegate { state.SpeechModel("cancel", id); }), "speech-progress");
                    break;
                case "ready":
                    bool on = used == id;
                    FrameworkElement use = on
                        ? Ui.Row(new Icon(Glyphs.Check, 12, "OkText"), Ui.At(Ui.Line("In use", Theme.Callout, "OkText", true), 6, 0, 0, 1))
                        : (FrameworkElement)Named("Secondary", "Use", "Use " + m.Name, "speech-use", delegate { state.Set("stt", id); });
                    Button remove = Named("Link", "Remove", "Remove " + m.Name, "speech-remove", delegate { state.SpeechModel("remove", id); });
                    remove.IsEnabled = !busy;
                    p.Field(title, m.Note, use, Ui.At(remove, 10, 0, 0, 0));
                    break;
                default:
                    Button get = Named("Secondary", m.State == "error" ? "Try again" : "Download", "Download " + m.Name + (size.Length > 0 ? ", " + size : ""),
                        "speech-download", delegate { state.SpeechModel("install", id); });
                    get.IsEnabled = !busy;
                    p.Field(title, m.State == "error" ? (m.Error.Length > 0 ? m.Error : "The download stopped. Try again.") : m.Note, get);
                    break;
            }
        }

        static Button Named(string style, string word, string name, string id, Action click)
        {
            Button b = Ui.Button(style, word, id, click);
            Ui.Name(b, name);
            return b;
        }
    }

    sealed class SettingsWindow : ShellWindow
    {
        public SettingsWindow(AppState state, ISettingsHost host)
            : base(state, "Settings", new SettingsView(state, host), 800, 600, 660, 380)
        {
            Closed += delegate { ((SettingsView)View).Detach(); };
        }

        public void Select(string pane) { ((SettingsView)View).Select(pane); }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            if (!e.Handled && e.Key == Key.Escape) Close();
        }
    }
}

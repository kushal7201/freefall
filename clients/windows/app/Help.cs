// "What can I say?": the examples of help.json, with a search. A click puts
// the words in the panel's field.

using System;
using System.Collections.Generic;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;

namespace Freefall.App
{
    /// <summary>help.json and models.json, built into the program.</summary>
    static class Phrases
    {
        public sealed class Chip
        {
            public string Text, Fill;
            public bool Send { get { return Fill == null; } }
        }

        public sealed class Group
        {
            public string Title, Icon, Note;
            public bool Instant;
            public List<string> Say;
        }

        public sealed class Model
        {
            public string Name, Size, Note;
        }

        static List<Chip> chips;
        static List<Group> groups;
        static List<Model> models;

        static Dictionary<string, object> Read(string name)
        {
            using (Stream s = typeof(Phrases).Assembly.GetManifestResourceStream("Freefall." + name))
            using (StreamReader r = new StreamReader(s)) return Json.Parse(r.ReadToEnd());
        }

        static void Load()
        {
            if (groups != null) return;
            Dictionary<string, object> help = Read("help.json");
            chips = new List<Chip>();
            foreach (Dictionary<string, object> m in J.Maps(help, "chips"))
            {
                Chip c = new Chip();
                c.Text = J.Str(m, "text");
                c.Fill = J.Str(m, "fill", null);
                chips.Add(c);
            }
            groups = new List<Group>();
            foreach (Dictionary<string, object> m in J.Maps(help, "groups"))
            {
                Group g = new Group();
                g.Title = J.Str(m, "title");
                g.Icon = J.Str(m, "icon");
                g.Note = J.Str(m, "note");
                g.Instant = J.Bool(m, "instant");
                g.Say = J.Strings(m, "say");
                groups.Add(g);
            }
        }

        public static List<Chip> Chips { get { Load(); return chips; } }
        public static List<Group> Groups { get { Load(); return groups; } }

        public static List<Model> Models
        {
            get
            {
                if (models != null) return models;
                models = new List<Model>();
                List<Model> late = new List<Model>();
                foreach (Dictionary<string, object> m in J.Maps(Read("models.json"), "models"))
                {
                    Model x = new Model();
                    x.Name = J.Str(m, "name");
                    x.Size = J.Str(m, "size");
                    x.Note = J.Str(m, "note");
                    // The first one is recommended: not one this computer is too small for.
                    double need = J.Num(m, "memory"), have = Native.MemoryGb();
                    if (need > 0 && have > 0 && have < need) { x.Note = "Needs " + need + " GB of memory. " + x.Note.Replace("Recommended. ", ""); late.Add(x); }
                    else models.Add(x);
                }
                models.AddRange(late);
                return models;
            }
        }

        public static string Glyph(string icon)
        {
            switch (icon)
            {
                case "window": return Glyphs.Window;
                case "globe": return Glyphs.Globe;
                case "keyboard": return Glyphs.Keyboard;
                case "apps": return Glyphs.Apps;
                case "speaker": return Glyphs.Speaker;
                case "music": return Glyphs.Music;
                case "camera": return Glyphs.Camera;
                case "clock": return Glyphs.Clock;
                case "page": return Glyphs.Page;
                case "text": return Glyphs.Text;
                case "eye": return Glyphs.Eye;
                case "stop": return Glyphs.Stop;
                default: return Glyphs.Bulb;
            }
        }
    }

    sealed class HelpView : ViewBase
    {
        readonly Action<string> use;
        readonly StackPanel list = new StackPanel();
        readonly TextBox search = new TextBox();
        readonly TextBlock found = Ui.Line("", Theme.Caption, "Ink3");

        public HelpView(AppState state, Action<string> use)
        {
            this.use = use;
            RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            RowDefinitions.Add(new RowDefinition());
            Children.Add(ShellWindow.TitleBar(null, null));

            StackPanel top = Ui.Column(Ui.Text("What can I say?", Theme.Title, "Ink", true),
                Ui.At(Ui.Text("Examples, not a list to learn: say it in your own words. Click one to put it in the field.", Theme.Body, "Ink2"), 0, 4, 0, 14));
            top.Children.Add(SearchBox(search, "Search examples", "help-search"));
            top.Margin = new Thickness(26, 0, 26, 12);
            SetRow(top, 1);
            Children.Add(top);

            ScrollViewer scroll = new ScrollViewer();
            scroll.VerticalScrollBarVisibility = ScrollBarVisibility.Visible; // its room is always kept, so nothing jumps
            scroll.Focusable = false;
            list.Margin = new Thickness(26, 2, 14, 22);
            scroll.Content = list;
            SetRow(scroll, 2);
            Children.Add(scroll);
            search.TextChanged += delegate { Fill(); };
            Ui.Live(found);
            Fill();
        }

        /// <summary>A field with a magnifying glass.</summary>
        public static Border SearchBox(TextBox field, string hint, string id)
        {
            field.SetResourceReference(StyleProperty, "BareField");
            field.ContextMenu = Ui.EditMenu(false);
            Ui.Name(field, hint, id);
            TextBlock words = Ui.Line(hint, Theme.Body, "Ink3");
            words.IsHitTestVisible = false;
            words.Margin = new Thickness(2, 0, 0, 0);
            Grid g = new Grid();
            g.Children.Add(field);
            g.Children.Add(words);
            DockPanel d = new DockPanel();
            Icon glass = new Icon(Glyphs.Search, 13, "Ink2");
            DockPanel.SetDock(glass, Dock.Left);
            glass.Margin = new Thickness(0, 0, 8, 0);
            d.Children.Add(glass);
            d.Children.Add(g);
            Border b = new Border();
            b.CornerRadius = new CornerRadius(8);
            b.BorderThickness = new Thickness(1);
            b.Padding = new Thickness(10, 1, 8, 1);
            Ui.Paint(b, Border.BackgroundProperty, "Sunken");
            Ui.Paint(b, Border.BorderBrushProperty, "HairlineStrong");
            b.Child = d;
            field.TextChanged += delegate { Ui.Show(words, field.Text.Length == 0); };
            field.GotKeyboardFocus += delegate { Ui.Paint(b, Border.BorderBrushProperty, "Focus"); };
            field.LostKeyboardFocus += delegate { Ui.Paint(b, Border.BorderBrushProperty, "HairlineStrong"); };
            b.MouseLeftButtonDown += delegate { Ui.Focus(field); };
            field.PreviewKeyDown += delegate(object s, KeyEventArgs e)
            {
                if (e.Key != Key.Escape || field.Text.Length == 0) return;
                field.Text = "";
                e.Handled = true;
            };
            return b;
        }

        public void Search(string words) { search.Text = words; }
        public void FocusSearch() { Ui.Focus(search); }

        void Fill()
        {
            string[] words = search.Text.ToLowerInvariant().Split(new[] { ' ' }, StringSplitOptions.RemoveEmptyEntries);
            list.Children.Clear();
            int count = 0;
            foreach (Phrases.Group g in Phrases.Groups)
            {
                List<FrameworkElement> chips = new List<FrameworkElement>();
                foreach (string phrase in g.Say)
                {
                    if (!Fits(words, phrase + " " + g.Title)) continue;
                    string say = phrase;
                    Button b = Ui.Button("Chip", say, "example", delegate { use(say); });
                    chips.Add(b);
                }
                if (chips.Count == 0) continue;
                count += chips.Count;
                TextBlock title = Ui.Line(g.Title, Theme.Headline, "Ink", true);
                System.Windows.Automation.AutomationProperties.SetHelpText(title, g.Note);
                StackPanel head = Ui.Row(new Icon(Phrases.Glyph(g.Icon), 15, "Accent"), Ui.At(title, 10, 0, 0, 1));
                DockPanel line = g.Instant ? Ui.Split(head, Ui.Line("No model needed", Theme.Caption, "Ink3")) : Ui.Split(head);
                StackPanel part = Ui.Column(line);
                if (g.Note.Length > 0) part.Children.Add(Ui.At(Ui.Text(g.Note, Theme.Callout, "Ink2"), 25, 3, 0, 0));
                part.Children.Add(Ui.At(Ui.Wrap(7, chips.ToArray()), 25, 9, -7, -7));
                Border card = Ui.Card(part, 14, "Card");
                card.Margin = new Thickness(0, 0, 0, 10);
                list.Children.Add(card);
            }
            if (count == 0)
            {
                string asked = search.Text.Trim();
                list.Children.Add(Ui.Text("No example like that. Just say it: Freefall plans what it does not know by heart.", Theme.Body, "Ink2"));
                Button b = Ui.Button("Secondary", "Put it in the field", "help-use", delegate { use(asked); });
                b.HorizontalAlignment = HorizontalAlignment.Left;
                list.Children.Add(Ui.At(b, 0, 10, 0, 0));
            }
        }

        static bool Fits(string[] words, string text)
        {
            text = text.ToLowerInvariant();
            foreach (string w in words) if (text.IndexOf(w, StringComparison.Ordinal) < 0) return false;
            return true;
        }
    }

    sealed class HelpWindow : ShellWindow
    {
        public HelpWindow(AppState state, Action<string> use)
            : base(state, "What can I say?", new HelpView(state, use), 640, 620, 420, 320)
        {
            Loaded += delegate { ((HelpView)View).FocusSearch(); };
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            if (!e.Handled && e.Key == Key.Escape) Close();
        }
    }
}

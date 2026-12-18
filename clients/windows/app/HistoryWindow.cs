// History: the tasks by day on the left, one of them on the right.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;

namespace Freefall.App
{
    /// <summary>A line of the list: a day, or a task (bound by Styles.xaml, "HistoryRow").</summary>
    public sealed class HistoryRow
    {
        internal HistoryItem Item;
        public string Title { get; set; }
        public string When { get; set; }
        public string Took { get; set; }
        public string Spoken { get; set; }
        public bool IsTask { get; set; }
        public bool Ok { get; set; }
        public override string ToString() { return Title; }
    }

    sealed class HistoryView : ViewBase
    {
        readonly AppState state;
        readonly TextBox search = new TextBox();
        readonly ListBox list = new ListBox();
        readonly StackPanel detail = new StackPanel();
        readonly TextBlock empty = Ui.Text("", Theme.Body, "Ink2");
        readonly FrameworkElement clear;
        HistoryItem shown;
        bool filling;

        public HistoryView(AppState state)
        {
            this.state = state;
            ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(290) });
            ColumnDefinitions.Add(new ColumnDefinition());
            RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            RowDefinitions.Add(new RowDefinition());
            RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

            Border left = new Border();
            Ui.Paint(left, Border.BackgroundProperty, "Sunken");
            SetRowSpan(left, 3);
            Children.Add(left);
            Grid bar = ShellWindow.TitleBar("History", Ui.At(new DropMark(19), -2, 0, 7, 0));
            SetColumnSpan(bar, 2);
            Children.Add(bar);

            DockPanel side = new DockPanel();
            side.Margin = new Thickness(12, 4, 12, 0);
            Border box = HelpView.SearchBox(search, "Search tasks", "history-search");
            Ui.Paint(box, Border.BackgroundProperty, "FieldFill");
            DockPanel.SetDock(box, Dock.Top);
            side.Children.Add(box);
            empty.Margin = new Thickness(8, 14, 8, 0);
            DockPanel.SetDock(empty, Dock.Top);
            side.Children.Add(empty);
            list.SetResourceReference(StyleProperty, "PlainList");
            list.SetResourceReference(ItemsControl.ItemContainerStyleProperty, "HistoryItem");
            list.SetResourceReference(ItemsControl.ItemTemplateProperty, "HistoryRow");
            list.Margin = new Thickness(0, 4, -6, 0);
            ScrollViewer.SetCanContentScroll(list, true);
            VirtualizingPanel.SetIsVirtualizing(list, true);
            VirtualizingPanel.SetVirtualizationMode(list, VirtualizationMode.Recycling);
            VirtualizingPanel.SetScrollUnit(list, ScrollUnit.Pixel);
            Ui.Name(list, "Tasks", "history-list");
            side.Children.Add(list);
            SetRow(side, 1);
            Children.Add(side);

            clear = SettingsView.Sure("Clear history", "Clear all?", "Clear", "history-clear",
                delegate { return state.AllHistory().Count > 0; }, delegate { state.Clear("history"); });
            clear.HorizontalAlignment = HorizontalAlignment.Left;
            clear.Margin = new Thickness(14, 10, 12, 14);
            SetRow(clear, 2);
            Children.Add(clear);

            ScrollViewer scroll = new ScrollViewer();
            scroll.VerticalScrollBarVisibility = ScrollBarVisibility.Visible; // its room is always kept, so nothing jumps
            scroll.Focusable = false;
            detail.Margin = new Thickness(26, 4, 16, 24);
            scroll.Content = detail;
            SetColumn(scroll, 1);
            SetRow(scroll, 1);
            SetRowSpan(scroll, 2);
            Children.Add(scroll);

            search.TextChanged += delegate { Fill(); };
            list.SelectionChanged += delegate
            {
                HistoryRow row = list.SelectedItem as HistoryRow;
                if (!filling && row != null && row.IsTask) Detail(row.Item);
            };
            state.Changed += Changed;
            state.List("history");
            Fill();
        }

        public void Detach() { state.Changed -= Changed; }

        void Changed(Topic topics)
        {
            if ((topics & Topic.History) != 0) Fill();
        }

        public void Search(string words) { search.Text = words; }

        void Fill()
        {
            string words = search.Text.Trim();
            List<HistoryRow> rows = new List<HistoryRow>();
            string day = null;
            DateTime today = DateTime.Today;
            List<HistoryItem> all = state.AllHistory();
            foreach (HistoryItem h in all)
            {
                if (words.Length > 0 && CultureInfo.CurrentCulture.CompareInfo.IndexOf(h.Title, words, CompareOptions.IgnoreCase | CompareOptions.IgnoreNonSpace) < 0) continue;
                string d = h.At.Date >= today ? "Today" : h.At.Date == today.AddDays(-1) ? "Yesterday" : "Earlier";
                if (d != day)
                {
                    day = d;
                    HistoryRow head = new HistoryRow();
                    head.Title = head.Spoken = d;
                    head.Ok = true;
                    rows.Add(head);
                }
                HistoryRow r = new HistoryRow();
                r.Item = h;
                r.IsTask = true;
                r.Title = h.Title;
                r.Ok = h.Ok;
                r.When = (d == "Earlier" ? h.At.ToString("d MMM", CultureInfo.CurrentCulture) + ", " : "") + h.At.ToString("t", CultureInfo.CurrentCulture);
                r.Took = Ui.Seconds(h.Ms);
                r.Spoken = h.Title + ", " + (h.Ok ? "done" : "did not finish") + ", " + r.When + ", " + r.Took;
                rows.Add(r);
            }
            filling = true;
            list.ItemsSource = rows;
            HistoryRow pick = null;
            foreach (HistoryRow r in rows)
                if (r.IsTask && (pick == null || shown != null && r.Item.Title == shown.Title && r.Item.At == shown.At)) pick = r;
            list.SelectedItem = pick;
            filling = false;
            empty.Text = all.Count == 0 ? "No tasks yet. What you ask for shows up here." : "No tasks match your search.";
            Ui.Show(empty, rows.Count == 0);
            Ui.Show(clear, all.Count > 0);
            ((Action)clear.Tag)();
            Detail(pick != null ? pick.Item : null);
        }

        void Detail(HistoryItem h)
        {
            shown = h;
            detail.Children.Clear();
            if (h == null) return;
            TextBlock title = Ui.Text(h.Title, 18, "Ink", true);
            Ui.Name(title, null, "history-title");
            detail.Children.Add(title);
            DateTime today = DateTime.Today;
            string day = h.At.Date == today ? "Today" : h.At.Date == today.AddDays(-1) ? "Yesterday" : h.At.ToString("d MMMM", CultureInfo.CurrentCulture);
            List<string> facts = new List<string>();
            facts.Add(day + " " + h.At.ToString("t", CultureInfo.CurrentCulture));
            if (!string.IsNullOrEmpty(h.Mode)) facts.Add(Modes.Title(h.Mode));
            facts.Add(h.Ok ? "Done in " + Ui.Seconds(h.Ms) : "Did not finish, " + Ui.Seconds(h.Ms));
            string from = Origin(h.Origin);
            if (from.Length > 0) facts.Add(from);
            detail.Children.Add(Ui.At(Ui.Text(string.Join(" \u00B7 ", facts.ToArray()), Theme.Callout, "Ink2"), 0, 5, 0, 0));

            Button again = Ui.Button("Primary", "Run again", "history-again", delegate { state.Ask(h.Title); }),
                   replay = Ui.Button("Secondary", "Replay in Dry-run", "history-replay", delegate { state.Ask(h.Title, true); }),
                   copy = null;
            copy = Ui.Button("Secondary", "Copy", "history-copy", delegate { Copying.Copy(Copied(h), copy, "Copy"); });
            replay.ToolTip = "Shows what it would do. Nothing is clicked.";
            detail.Children.Add(Ui.At(Ui.Wrap(8, again, replay, copy), 0, 14, -8, -8));

            if (!string.IsNullOrEmpty(h.Note))
            {
                RichTextBox note = new RichTextBox();
                note.SetResourceReference(StyleProperty, "Reading");
                note.Document = Markdown.Document(h.Note);
                note.Margin = new Thickness(-5, 0, -5, 0);
                note.ContextMenu = Ui.EditMenu(true);
                Ui.Name(note, "What happened", "history-note");
                detail.Children.Add(Ui.At(Ui.Card(note, 13), 0, 16, 0, 0));
            }
            List<StepInfo> steps = state.StepsOf(h);
            if (steps.Count == 0) return;
            detail.Children.Add(Ui.At(Ui.Text(steps.Count == 1 ? "1 step" : steps.Count + " steps", Theme.Callout, "Ink2", true), 0, 20, 0, 8));
            StackPanel lines = new StackPanel();
            for (int i = 0; i < steps.Count; i++)
            {
                StepInfo s = steps[i];
                DockPanel d = new DockPanel();
                StepGlyph glyph = new StepGlyph(s.State);
                glyph.VerticalAlignment = VerticalAlignment.Top;
                glyph.Margin = new Thickness(0, 1, 10, 0);
                TextBlock time = Ui.Line(s.Ms > 0 ? Ui.Seconds(s.Ms) : "", Theme.Caption, "Ink3");
                time.VerticalAlignment = VerticalAlignment.Top;
                time.Margin = new Thickness(12, 2, 0, 0);
                DockPanel.SetDock(glyph, Dock.Left);
                DockPanel.SetDock(time, Dock.Right);
                d.Children.Add(glyph);
                d.Children.Add(time);
                TextBlock words = Ui.Text(s.Text, Theme.Body, "Ink");
                Ui.Name(words, s.Text + ", " + StepGlyph.Word(s.State), "history-step");
                d.Children.Add(words);
                d.Margin = new Thickness(0, 5, 0, 5);
                lines.Children.Add(d);
            }
            detail.Children.Add(Ui.Card(lines, 13, "Card"));
        }

        static string Origin(string origin)
        {
            switch (origin)
            {
                case "voice": case "speech": case "talk": return "Spoken";
                case "live": return "Hands-free";
                case "replay": return "Replay";
                default: return "";
            }
        }

        string Copied(HistoryItem h)
        {
            List<string> lines = new List<string>();
            lines.Add(h.Title);
            if (!string.IsNullOrEmpty(h.Note)) lines.Add(h.Note);
            foreach (StepInfo s in state.StepsOf(h)) lines.Add("- " + s.Text + (s.Ms > 0 ? " (" + Ui.Seconds(s.Ms) + ")" : ""));
            return string.Join("\r\n", lines.ToArray());
        }
    }

    sealed class HistoryWindow : ShellWindow
    {
        public HistoryWindow(AppState state) : base(state, "History", new HistoryView(state), 800, 580, 620, 360)
        {
            Closed += delegate { ((HistoryView)View).Detach(); };
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            if (!e.Handled && e.Key == Key.Escape) Close();
        }
    }
}

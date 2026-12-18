// The answer card: what Freefall wrote, as Markdown that scrolls and can be
// selected, with Copy and Close. The card never takes the keyboard focus, so
// the app the user is in stays the active one. WPF selects text, and shows
// what is selected, only in a focused box, so both are done here.

using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;

namespace Freefall.OnScreen
{
    sealed class AnswerView : Border
    {
        public const double Wide = 380, Tall = 420;
        const double Head = 38;

        /// <summary>The user closed it.</summary>
        public Action Closed;

        string source;
        readonly RichTextBox box;
        readonly TextBlock copyWord, writing;
        readonly Button copy;
        readonly Sheet marks;
        TextPointer from;
        bool selecting;

        public AnswerView(string markdown, Color accent, bool partial)
        {
            source = (markdown ?? "").Trim();
            UseLayoutRounding = true;
            SnapsToDevicePixels = true;
            Focusable = false;
            Width = Wide;
            MaxHeight = Tall;
            CornerRadius = new CornerRadius(14);
            Background = Tint.Of(Palette.Surface);
            BorderBrush = Tint.Of(Tint.Edge);
            BorderThickness = new Thickness(1);
            AutomationProperties.SetName(this, "Freefall's answer");

            DockPanel all = new DockPanel();
            DockPanel head = new DockPanel();
            head.Height = Head;
            head.LastChildFill = false;
            DockPanel.SetDock(head, Dock.Top);
            Sheet sign = new Sheet(delegate(DrawingContext dc) { Ink.SpeechSign(dc, new Point(0, 2), Tint.Readable(accent, Palette.Surface)); });
            sign.Width = 12;
            sign.Height = 15;
            sign.VerticalAlignment = VerticalAlignment.Center;
            sign.Margin = new Thickness(14, 4, 7, 0);
            head.Children.Add(sign);
            TextBlock name = Word("Freefall", Palette.Ink2);
            name.Margin = new Thickness(0, 4, 0, 0);
            head.Children.Add(name);

            Button close = Press("Close the answer", delegate { if (Closed != null) Closed(); });
            Sheet cross = new Sheet(delegate(DrawingContext dc)
            {
                Pen p = Tint.Line(Palette.Ink2, 1.6);
                dc.DrawLine(p, new Point(1, 1), new Point(8, 8));
                dc.DrawLine(p, new Point(8, 1), new Point(1, 8));
            });
            cross.Width = cross.Height = 9;
            close.Content = cross;
            close.Width = 24;
            close.Margin = new Thickness(6, 8, 10, 0);
            DockPanel.SetDock(close, Dock.Right);
            head.Children.Add(close);
            copy = Press("Copy the answer", delegate { Copy(); });
            copyWord = Word("Copy", Palette.Ink2);
            copyWord.Margin = new Thickness(10, 0, 10, 1);
            copy.Content = copyWord;
            copy.Margin = new Thickness(0, 8, 0, 0);
            DockPanel.SetDock(copy, Dock.Right);
            head.Children.Add(copy);
            writing = Word("Writing\u2026", Palette.Ink2);
            writing.Margin = new Thickness(0, 4, 4, 0);
            DockPanel.SetDock(writing, Dock.Right);
            head.Children.Add(writing);
            Mark(partial);
            all.Children.Add(head);

            box = new RichTextBox(Markdown.Render(source, 13));
            box.IsReadOnly = true;
            box.IsDocumentEnabled = false;
            box.IsUndoEnabled = false;
            box.Focusable = false;
            box.IsTabStop = false;
            box.AllowDrop = false;
            box.Background = Brushes.Transparent;
            box.BorderThickness = new Thickness(0);
            box.Padding = new Thickness(0);
            box.Margin = new Thickness(9, 0, 5, 12); // the box adds 5 on both sides of the text
            box.VerticalScrollBarVisibility = ScrollBarVisibility.Auto;
            box.HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled;
            box.MaxHeight = Tall - Head - 14;
            box.Cursor = Cursors.IBeam;
            box.ContextMenuOpening += delegate(object o, ContextMenuEventArgs e) { e.Handled = true; }; // a menu would take the focus
            box.PreviewMouseLeftButtonDown += Start;
            box.PreviewMouseMove += Extend;
            box.PreviewMouseLeftButtonUp += Stop;
            box.LostMouseCapture += delegate { selecting = false; };
            ResourceDictionary looks = Looks;
            if (looks != null)
            {
                Resources.MergedDictionaries.Add(looks);
                Resources["Thumb"] = Tint.Of(Palette.Ink, 0.28);
                box.Template = (ControlTemplate)looks["Page"];
            }
            // What is selected, painted under the text.
            marks = new Sheet(PaintSelection);
            marks.IsHitTestVisible = false;
            marks.ClipToBounds = true;
            marks.Margin = box.Margin;
            box.SelectionChanged += delegate { marks.InvalidateVisual(); };
            box.AddHandler(ScrollViewer.ScrollChangedEvent, new ScrollChangedEventHandler(delegate { if (!box.Selection.IsEmpty) marks.InvalidateVisual(); }));
            Grid page = new Grid();
            page.Children.Add(marks);
            page.Children.Add(box);
            all.Children.Add(page);
            Child = all;
        }

        // Copy is for a whole answer.
        void Mark(bool partial)
        {
            copy.Visibility = partial ? Visibility.Collapsed : Visibility.Visible;
            writing.Visibility = partial ? Visibility.Visible : Visibility.Collapsed;
        }

        /// <summary>
        /// More of the same answer. The reader keeps the place; one who was at the
        /// end stays at the end.
        /// </summary>
        public void Write(string markdown, bool partial)
        {
            Mark(partial);
            string text = (markdown ?? "").Trim();
            if (text == source) return;
            source = text;
            double at = box.VerticalOffset;
            bool end = at + box.ViewportHeight >= box.ExtentHeight - 6;
            selecting = false;
            box.Document = Markdown.Render(source, 13);
            box.UpdateLayout();
            if (end) box.ScrollToEnd();
            else box.ScrollToVerticalOffset(at);
            box.UpdateLayout();
        }

        public bool Writing { get { return writing.Visibility == Visibility.Visible; } }

        /// <summary>The card's height for its text, at most `Tall`.</summary>
        public Size Natural()
        {
            double k = LayoutTransform.Value.M11; // in its window the display's scale is part of the measure
            InvalidateMeasure();
            Measure(new Size(Wide * k, double.PositiveInfinity));
            return new Size(Wide, Math.Min(Tall, Math.Ceiling(DesiredSize.Height / k) + 1));
        }

        /// <summary>What is selected; empty without a selection.</summary>
        public string Selected { get { return box.Selection.Text; } }
        public RichTextBox Box { get { return box; } }
        public bool CanCopy { get { return copy.Visibility == Visibility.Visible; } }

        static TextBlock Word(string s, Color color)
        {
            TextBlock t = new TextBlock();
            t.Text = s;
            t.FontFamily = Words.Ui;
            t.FontSize = 11.5;
            t.Foreground = Tint.Of(color);
            t.VerticalAlignment = VerticalAlignment.Center;
            return t;
        }

        static Button Press(string name, RoutedEventHandler pressed)
        {
            Button b = new Button();
            b.Focusable = false;
            b.Height = 24;
            b.VerticalAlignment = VerticalAlignment.Top;
            b.Cursor = Cursors.Hand;
            AutomationProperties.SetName(b, name);
            b.Click += pressed;
            ResourceDictionary looks = Looks;
            if (looks != null) b.Template = (ControlTemplate)looks["Press"];
            b.Background = Tint.Of(Palette.Ink, 0.07);
            b.BorderBrush = Tint.Of(Palette.Ink, 0.15); // when the pointer is on it
            return b;
        }

        void Copy()
        {
            string text = Selected;
            if (text.Length == 0) text = source;
            try
            {
                Clipboard.SetDataObject(text, true);
                copyWord.Text = "Copied";
            }
            catch (ExternalException) { copyWord.Text = "Busy, try again"; } // another program holds the clipboard
        }

        // ---- selecting ----

        void PaintSelection(DrawingContext dc)
        {
            TextPointer at = box.Selection.Start, end = box.Selection.End;
            Brush b = Tint.Of(Palette.Canopy, 0.35);
            for (int line = 0; line < 400 && at != null && at.CompareTo(end) < 0; line++)
            {
                TextPointer next = at.GetLineStartPosition(1);
                bool last = next == null || next.CompareTo(end) >= 0;
                Rect a = at.GetCharacterRect(LogicalDirection.Forward), z = (last ? end : next.GetPositionAtOffset(-1) ?? next).GetCharacterRect(LogicalDirection.Backward);
                if (a.Top > box.ActualHeight) return;
                double right = Math.Abs(z.Top - a.Top) < a.Height ? z.Right : box.ActualWidth - 16;
                if (a.Bottom > 0 && right > a.Left) dc.DrawRectangle(b, null, new Rect(a.Left, a.Top, right - a.Left, a.Height));
                if (last) return;
                at = next;
            }
        }

        static bool OnScrollBar(object source)
        {
            for (DependencyObject o = source as DependencyObject; o is Visual; o = VisualTreeHelper.GetParent(o))
                if (o is System.Windows.Controls.Primitives.ScrollBar) return true;
            return false;
        }

        void Start(object sender, MouseButtonEventArgs e)
        {
            if (OnScrollBar(e.OriginalSource)) return;
            e.Handled = true;
            TextPointer at = box.GetPositionFromPoint(e.GetPosition(box), true);
            if (at == null) return;
            copyWord.Text = "Copy";
            if (e.ClickCount == 2) Word(at);
            else if (e.ClickCount > 2 && at.Paragraph != null) box.Selection.Select(at.Paragraph.ContentStart, at.Paragraph.ContentEnd);
            else
            {
                from = at;
                box.Selection.Select(at, at);
                selecting = box.CaptureMouse();
            }
        }

        void Extend(object sender, MouseEventArgs e)
        {
            if (!selecting) return;
            e.Handled = true;
            if (e.LeftButton != MouseButtonState.Pressed) { Stop(sender, null); return; }
            Point p = e.GetPosition(box);
            if (p.Y < 0) box.LineUp();
            else if (p.Y > box.ActualHeight) box.LineDown();
            Select(p);
        }

        /// <summary>Extends the selection to a point of the box.</summary>
        void Select(Point p)
        {
            TextPointer to = box.GetPositionFromPoint(p, true);
            if (to != null && from != null) box.Selection.Select(from, to);
        }

        void Stop(object sender, MouseButtonEventArgs e)
        {
            if (!selecting) return;
            selecting = false;
            box.ReleaseMouseCapture();
            if (e != null) e.Handled = true;
        }

        void Word(TextPointer at)
        {
            TextPointer a = at, b = at;
            string before = at.GetTextInRun(LogicalDirection.Backward), after = at.GetTextInRun(LogicalDirection.Forward);
            int left = 0, right = 0;
            while (left < before.Length && Letter(before[before.Length - 1 - left])) left++;
            while (right < after.Length && Letter(after[right])) right++;
            if (left > 0) a = at.GetPositionAtOffset(-left, LogicalDirection.Forward) ?? at;
            if (right > 0) b = at.GetPositionAtOffset(right, LogicalDirection.Backward) ?? at;
            box.Selection.Select(a, b);
        }

        static bool Letter(char c) { return char.IsLetterOrDigit(c) || c == '_' || c == '\'' || c == '\u2019' || char.IsSurrogate(c); }

        /// <summary>For the self-test: selects between two points, as a drag does.</summary>
        public void Drag(Point a, Point b)
        {
            from = box.GetPositionFromPoint(a, true);
            Select(b);
        }

        // ---- templates: no borders, no focus marks, a thin scroll bar ----

        static ResourceDictionary looks;
        static bool tried;

        static ResourceDictionary Looks
        {
            get
            {
                if (tried) return looks;
                tried = true;
                try { looks = (ResourceDictionary)XamlReader.Parse(Xaml); }
                catch (Exception e) { Env.Report("card styles", e); }
                return looks;
            }
        }

        const string Xaml = @"
<ResourceDictionary xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' xmlns:x='http://schemas.microsoft.com/winfx/2006/xaml'>
  <ControlTemplate x:Key='Page' TargetType='RichTextBox'>
    <ScrollViewer x:Name='PART_ContentHost' Focusable='False' Background='Transparent'/>
  </ControlTemplate>
  <ControlTemplate x:Key='Press' TargetType='Button'>
    <Border x:Name='Face' CornerRadius='12' Background='{TemplateBinding Background}'>
      <ContentPresenter HorizontalAlignment='Center' VerticalAlignment='Center'/>
    </Border>
    <ControlTemplate.Triggers>
      <Trigger Property='IsMouseOver' Value='True'>
        <Setter TargetName='Face' Property='Background' Value='{Binding BorderBrush, RelativeSource={RelativeSource TemplatedParent}}'/>
      </Trigger>
    </ControlTemplate.Triggers>
  </ControlTemplate>
  <Style TargetType='ScrollBar'>
    <Setter Property='Width' Value='9'/>
    <Setter Property='MinWidth' Value='9'/>
    <Setter Property='Focusable' Value='False'/>
    <Setter Property='Cursor' Value='Arrow'/>
    <Setter Property='Template'>
      <Setter.Value>
        <ControlTemplate TargetType='ScrollBar'>
          <Border Background='Transparent'>
            <Track x:Name='PART_Track' IsDirectionReversed='True'>
              <Track.DecreaseRepeatButton><RepeatButton Command='ScrollBar.PageUpCommand' Opacity='0' Focusable='False'/></Track.DecreaseRepeatButton>
              <Track.IncreaseRepeatButton><RepeatButton Command='ScrollBar.PageDownCommand' Opacity='0' Focusable='False'/></Track.IncreaseRepeatButton>
              <Track.Thumb>
                <Thumb Focusable='False' MinHeight='24'>
                  <Thumb.Template>
                    <ControlTemplate TargetType='Thumb'>
                      <Border Background='Transparent'><Border CornerRadius='2.5' Margin='2,0' Background='{DynamicResource Thumb}'/></Border>
                    </ControlTemplate>
                  </Thumb.Template>
                </Thumb>
              </Track.Thumb>
            </Track>
          </Border>
        </ControlTemplate>
      </Setter.Value>
    </Setter>
  </Style>
</ResourceDictionary>";
    }
}

// The app's own controls and the small helpers every window is built with.
// Drawn parts (the Drop, icons, glyphs, rings) paint themselves and have no
// place in the accessibility tree; what they show is also said in words.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Automation.Provider;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Shapes;
using System.Windows.Threading;

namespace Freefall.App
{
    /// <summary>Marks an element that draws with theme colours itself.</summary>
    interface IDrawn { }

    static class Ui
    {
        // ---- text ----

        public static TextBlock Text(string text, double size, string brush, bool strong = false)
        {
            TextBlock t = new TextBlock();
            t.Text = text;
            t.FontSize = size;
            t.TextWrapping = TextWrapping.Wrap;
            if (strong) t.FontWeight = FontWeights.SemiBold;
            Paint(t, TextBlock.ForegroundProperty, brush);
            return t;
        }

        /// <summary>One line that ends in an ellipsis when it does not fit.</summary>
        public static TextBlock Line(string text, double size, string brush, bool strong = false)
        {
            TextBlock t = Text(text, size, brush, strong);
            t.TextWrapping = TextWrapping.NoWrap;
            t.TextTrimming = TextTrimming.CharacterEllipsis;
            t.VerticalAlignment = VerticalAlignment.Center;
            return t;
        }

        public static void Paint(FrameworkElement e, DependencyProperty p, string brush)
        {
            e.SetResourceReference(p, brush);
        }

        public static T At<T>(T e, double left, double top, double right, double bottom) where T : FrameworkElement
        {
            e.Margin = new Thickness(left, top, right, bottom);
            return e;
        }

        // ---- names for UI Automation ----

        public static T Name<T>(T e, string name, string id = null, string help = null) where T : DependencyObject
        {
            if (name != null) AutomationProperties.SetName(e, name);
            if (id != null) AutomationProperties.SetAutomationId(e, id);
            if (help != null) AutomationProperties.SetHelpText(e, help);
            return e;
        }

        public static void Live(UIElement e, bool assertive = false)
        {
            AutomationProperties.SetLiveSetting(e, assertive ? AutomationLiveSetting.Assertive : AutomationLiveSetting.Polite);
        }

        /// <summary>Tells a screen reader that a live part says something new.</summary>
        public static void Announce(UIElement e)
        {
            if (!AutomationPeer.ListenerExists(AutomationEvents.LiveRegionChanged)) return;
            AutomationPeer peer = UIElementAutomationPeer.FromElement(e) ?? UIElementAutomationPeer.CreatePeerForElement(e);
            if (peer != null) peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        }

        // ---- buttons ----

        public static Button Button(string style, object content, string id, Action click)
        {
            Button b = new Button();
            b.SetResourceReference(FrameworkElement.StyleProperty, style);
            b.Content = content;
            b.VerticalAlignment = VerticalAlignment.Center;
            string text = content as string;
            Name(b, text, id);
            if (click != null) b.Click += delegate { click(); };
            return b;
        }

        public static Button IconButton(string glyph, string name, string id, Action click)
        {
            Button b = Button("IconButton", new Icon(glyph, 14, "Ink2"), id, click);
            Name(b, name);
            b.ToolTip = name;
            return b;
        }

        /// <summary>An icon and a word.</summary>
        public static StackPanel IconText(string glyph, string text, string brush, double size = 13)
        {
            StackPanel s = Row();
            s.Children.Add(At(new Icon(glyph, size - 1, brush), 0, 0, 7, 0));
            TextBlock t = new TextBlock();
            t.Text = text;
            t.VerticalAlignment = VerticalAlignment.Center;
            s.Children.Add(t);
            return s;
        }

        // ---- layout ----

        public static StackPanel Row(params UIElement[] children)
        {
            StackPanel s = new StackPanel();
            s.Orientation = Orientation.Horizontal;
            foreach (UIElement c in children) s.Children.Add(c);
            return s;
        }

        public static StackPanel Column(params UIElement[] children)
        {
            StackPanel s = new StackPanel();
            foreach (UIElement c in children) s.Children.Add(c);
            return s;
        }

        /// <summary>`main` takes the room that `right` leaves.</summary>
        public static DockPanel Split(UIElement main, params UIElement[] right)
        {
            DockPanel d = new DockPanel();
            for (int i = right.Length - 1; i >= 0; i--)
            {
                DockPanel.SetDock(right[i], Dock.Right);
                d.Children.Add(right[i]);
            }
            d.Children.Add(main);
            return d;
        }

        /// <summary>Children that go to the next line when the row is full.</summary>
        public static WrapPanel Wrap(double gap, params FrameworkElement[] children)
        {
            WrapPanel w = new WrapPanel();
            foreach (FrameworkElement c in children)
            {
                c.Margin = new Thickness(0, 0, gap, gap);
                w.Children.Add(c);
            }
            w.Margin = new Thickness(0, 0, -gap, -gap);
            return w;
        }

        public static Border Card(UIElement child, double padding = 12, string brush = "Sunken")
        {
            Border b = new Border();
            b.CornerRadius = new CornerRadius(10);
            b.Padding = new Thickness(padding);
            b.Child = child;
            Paint(b, Border.BackgroundProperty, brush);
            return b;
        }

        /// <summary>A card with a coloured edge: something needs the user.</summary>
        public static Border Notice(UIElement child, string edge)
        {
            Border b = Card(child);
            b.BorderThickness = new Thickness(1);
            Paint(b, Border.BorderBrushProperty, edge);
            return b;
        }

        public static Border Hairline()
        {
            Border b = new Border();
            b.Height = 1;
            b.SnapsToDevicePixels = true;
            Paint(b, Border.BackgroundProperty, "Hairline");
            return b;
        }

        /// <summary>
        /// Keyboard focus. Never in --test: setting it can bring the window to
        /// the front, away from whatever the user is doing.
        /// </summary>
        public static void Focus(UIElement e)
        {
            if (!ShellWindow.Testing) e.Focus();
        }

        public static void Show(UIElement e, bool visible)
        {
            e.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
        }

        public static TextBox Field(string name, string id, string text)
        {
            TextBox t = new TextBox();
            t.SetResourceReference(FrameworkElement.StyleProperty, "Field");
            t.Text = text;
            t.ContextMenu = EditMenu(false);
            Name(t, name, id);
            return t;
        }

        /// <summary>Cut, Copy, Paste in the app's look (the built-in menu is always light).</summary>
        public static ContextMenu EditMenu(bool readOnly)
        {
            ContextMenu m = new ContextMenu();
            m.SetResourceReference(FrameworkElement.StyleProperty, "Menu");
            if (!readOnly) m.Items.Add(MenuLine("Cut", ApplicationCommands.Cut, "Ctrl+X"));
            m.Items.Add(MenuLine("Copy", ApplicationCommands.Copy, "Ctrl+C"));
            if (!readOnly) m.Items.Add(MenuLine("Paste", ApplicationCommands.Paste, "Ctrl+V"));
            m.Items.Add(MenuLine("Select all", ApplicationCommands.SelectAll, "Ctrl+A"));
            return m;
        }

        static MenuItem MenuLine(string text, RoutedUICommand command, string keys)
        {
            MenuItem i = new MenuItem();
            i.SetResourceReference(FrameworkElement.StyleProperty, "MenuLine");
            i.Header = text;
            i.Command = command;
            i.InputGestureText = keys;
            return i;
        }

        /// <summary>A switch with a title and, under it, what it does.</summary>
        public static CheckBox Switch(string title, string detail, string id, bool on, Action<bool> changed)
        {
            SwitchBox c = new SwitchBox();
            c.SetResourceReference(FrameworkElement.StyleProperty, "Switch");
            StackPanel words = Column(Text(title, Theme.Body, "Ink"));
            if (!string.IsNullOrEmpty(detail)) words.Children.Add(At(Text(detail, Theme.Callout, "Ink2"), 0, 2, 0, 0));
            c.Content = words;
            c.IsChecked = on;
            Name(c, title, id, detail);
            c.Toggled += delegate { changed(c.IsChecked == true); };
            return c;
        }

        /// <summary>The keys of a shortcut, each on its own cap.</summary>
        public static StackPanel Keycaps(string chord)
        {
            StackPanel s = Row();
            s.VerticalAlignment = VerticalAlignment.Center;
            string[] keys = Keys.Names(chord);
            for (int i = 0; i < keys.Length; i++)
            {
                Border b = new Border();
                b.CornerRadius = new CornerRadius(5);
                b.BorderThickness = new Thickness(1, 1, 1, 2);
                b.Padding = new Thickness(6, 1, 6, 1);
                if (i > 0) b.Margin = new Thickness(3, 0, 0, 0);
                Paint(b, Border.BackgroundProperty, "Raised");
                Paint(b, Border.BorderBrushProperty, "HairlineStrong");
                b.Child = Text(keys[i], 11.5, "Ink");
                s.Children.Add(b);
            }
            return s;
        }

        public static ProgressBar Bar(string name, string id)
        {
            ProgressBar p = new ProgressBar();
            p.SetResourceReference(FrameworkElement.StyleProperty, "Bar");
            Name(p, name, id);
            return p;
        }

        // ---- words ----

        public static string Seconds(double ms)
        {
            double s = Math.Max(100, ms) / 1000; // "0.0 s" says nothing
            if (s < 10) return s.ToString("0.0", CultureInfo.InvariantCulture) + " s";
            if (s < 60) return s.ToString("0", CultureInfo.InvariantCulture) + " s";
            if (s < 3600) return (s / 60).ToString("0", CultureInfo.InvariantCulture) + " min";
            return (s / 3600).ToString("0", CultureInfo.InvariantCulture) + " h";
        }

        public static string Clock(double seconds)
        {
            int s = (int)Math.Max(0, seconds);
            return s >= 3600 ? string.Format(CultureInfo.InvariantCulture, "{0}:{1:00}:{2:00}", s / 3600, s / 60 % 60, s % 60)
                : string.Format(CultureInfo.InvariantCulture, "{0}:{1:00}", s / 60, s % 60);
        }

        public static string Ago(DateTime at, DateTime now)
        {
            double s = (now - at).TotalSeconds;
            if (s < 3600) return Math.Max(1, (int)(s / 60)) + " min";
            if (s < 86400) return (int)(s / 3600) + " h";
            if (s < 7 * 86400) return at.ToString("ddd", CultureInfo.CurrentCulture);
            return at.ToString("d MMM", CultureInfo.CurrentCulture);
        }

        /// <summary>Bytes as people say them.</summary>
        public static string Size(double bytes)
        {
            if (bytes <= 0) return "";
            if (bytes >= 1e9) return (bytes / 1e9).ToString("0.0", CultureInfo.InvariantCulture) + " GB";
            return Math.Max(1, Math.Round(bytes / 1e6)).ToString("0", CultureInfo.InvariantCulture) + " MB";
        }

        // ---- the tree ----

        public static T Above<T>(DependencyObject e) where T : class
        {
            while (e != null)
            {
                T found = e as T;
                if (found != null) return found;
                DependencyObject up = e is Visual ? VisualTreeHelper.GetParent(e) : null;
                FrameworkElement f = e as FrameworkElement;
                e = up ?? (f != null ? f.Parent : null);
            }
            return null;
        }

        /// <summary>Every visual under (and with) `root`.</summary>
        public static IEnumerable<DependencyObject> Tree(DependencyObject root)
        {
            yield return root;
            int n = root is Visual ? VisualTreeHelper.GetChildrenCount(root) : 0;
            for (int i = 0; i < n; i++)
                foreach (DependencyObject d in Tree(VisualTreeHelper.GetChild(root, i))) yield return d;
        }

        public static void Repaint(DependencyObject root)
        {
            foreach (DependencyObject d in Tree(root))
                if (d is IDrawn) ((UIElement)d).InvalidateVisual();
        }
    }

    /// <summary>A switch that says when the user flipped it: by mouse, keyboard or screen reader, not by code.</summary>
    sealed class SwitchBox : CheckBox
    {
        public event Action Toggled;

        protected override void OnToggle()
        {
            base.OnToggle();
            Action toggled = Toggled;
            if (toggled != null) toggled();
        }
    }

    /// <summary>One character of Segoe MDL2 Assets, drawn (so a screen reader does not read it).</summary>
    sealed class Icon : FrameworkElement, IDrawn
    {
        string glyph, brush;
        readonly double size;

        public Icon(string glyph, double size, string brush)
        {
            this.glyph = glyph;
            this.size = size;
            this.brush = brush;
            Width = Height = size;
            VerticalAlignment = VerticalAlignment.Center;
        }

        public void Set(string glyph, string brush)
        {
            if (this.glyph == glyph && this.brush == brush) return;
            this.glyph = glyph;
            this.brush = brush;
            InvalidateVisual();
        }

        protected override void OnRender(DrawingContext dc)
        {
            FormattedText t = new FormattedText(glyph, CultureInfo.InvariantCulture, FlowDirection.LeftToRight,
                new Typeface(Theme.Icons, FontStyles.Normal, FontWeights.Normal, FontStretches.Normal), size,
                Theme.Brush(brush), VisualTreeHelper.GetDpi(this).PixelsPerDip);
            dc.DrawText(t, new Point(Math.Round((ActualWidth - t.Width) / 2), Math.Round((ActualHeight - t.Height) / 2)));
        }
    }

    /// <summary>The characters used from Segoe MDL2 Assets.</summary>
    static class Glyphs
    {
        public const string Settings = "\uE713", Close = "\uE8BB", Minimize = "\uE921", Mic = "\uE720", Send = "\uE74A",
            Check = "\uE73E", Cross = "\uE711", Warning = "\uE7BA", Info = "\uE946", Lock = "\uE72E", Shield = "\uEA18",
            Keyboard = "\uE765", Speaker = "\uE767", Download = "\uE896", Delete = "\uE74D", Play = "\uE768", Retry = "\uE72C",
            Down = "\uE70D", Right = "\uE76C", Left = "\uE76B", Copy = "\uE8C8", Globe = "\uE774", Clock = "\uE916", Search = "\uE721",
            Window = "\uE737", Chip = "\uE950", Pin = "\uE718", Bulb = "\uEA80", Apps = "\uE71D", Type = "\uE8D2",
            Sliders = "\uE9E9", Camera = "\uE722", Page = "\uE7C3", Text = "\uE8C1", Help = "\uE897", Folder = "\uE8B7",
            Computer = "\uE977", Eye = "\uE890", Stop = "\uE71A", Add = "\uE710", Link = "\uE8A7", Music = "\uE8D6";
    }

    /// <summary>The Drop (BuddyViews.swift): a circle with a tangent point, in a box of 28.</summary>
    static class DropShape
    {
        static Geometry shape;

        public static Geometry Geometry
        {
            get
            {
                if (shape != null) return shape;
                StreamGeometry g = new StreamGeometry();
                using (StreamGeometryContext c = g.Open())
                {
                    c.BeginFigure(new Point(3, 3), true, true);
                    c.LineTo(new Point(18.43, 7.34), true, true);
                    c.ArcTo(new Point(7.34, 18.43), new Size(9, 9), 0, true, SweepDirection.Clockwise, true, true);
                }
                g.Freeze();
                shape = g;
                return shape;
            }
        }

        public static void Draw(DrawingContext dc, double size, Color hi, Color mid, Color deep, Brush outline, double line, bool shine)
        {
            dc.PushTransform(new ScaleTransform(size / 28, size / 28));
            LinearGradientBrush fill = new LinearGradientBrush();
            fill.StartPoint = new Point(0, 0);
            fill.EndPoint = new Point(1, 1);
            fill.GradientStops.Add(new GradientStop(hi, 0));
            fill.GradientStops.Add(new GradientStop(mid, 0.5));
            fill.GradientStops.Add(new GradientStop(deep, 1));
            fill.Freeze();
            Pen pen = null;
            if (outline != null)
            {
                pen = new Pen(outline, line * 28 / size);
                pen.LineJoin = PenLineJoin.Round;
                pen.Freeze();
            }
            dc.DrawGeometry(fill, pen, Geometry);
            if (shine)
            {
                dc.PushTransform(new RotateTransform(-45, 12.5, 12.5));
                dc.DrawEllipse(new SolidColorBrush(Palette.Fade(Colors.White, 0.35)), null, new Point(12.5, 12.5), 4.5, 3);
                dc.Pop();
            }
            dc.Pop();
        }
    }

    /// <summary>The Drop as the app's mark.</summary>
    sealed class DropMark : FrameworkElement, IDrawn
    {
        readonly double size;
        readonly bool shine;

        public DropMark(double size, bool shine = false)
        {
            this.size = size;
            this.shine = shine;
            Width = Height = size;
            VerticalAlignment = VerticalAlignment.Center;
        }

        protected override void OnRender(DrawingContext dc)
        {
            DropShape.Draw(dc, size, Palette.CanopyHi, Palette.Canopy, Palette.CanopyDeep,
                Palette.Dark || shine ? new SolidColorBrush(Palette.Fade(Colors.White, 0.92)) : null, shine ? 2 : 1, shine);
        }
    }

    /// <summary>A coloured dot next to a word that says the same.</summary>
    sealed class Dot : FrameworkElement, IDrawn
    {
        string brush;

        public Dot(string brush, double size = 7)
        {
            this.brush = brush;
            Width = Height = size;
            VerticalAlignment = VerticalAlignment.Center;
        }

        public void Set(string key)
        {
            if (brush == key) return;
            brush = key;
            InvalidateVisual();
        }

        protected override void OnRender(DrawingContext dc)
        {
            dc.DrawEllipse(Theme.Brush(brush), null, new Point(ActualWidth / 2, ActualHeight / 2), ActualWidth / 2, ActualHeight / 2);
        }
    }

    /// <summary>16 px sign of a step or task: active, waiting, done, failed, queued.</summary>
    sealed class StepGlyph : FrameworkElement, IDrawn
    {
        string state;
        bool dim;

        public StepGlyph(string state)
        {
            this.state = state;
            Width = Height = 16;
            VerticalAlignment = VerticalAlignment.Center;
        }

        public void Set(string value)
        {
            if (state == value) return;
            state = value;
            InvalidateVisual();
        }

        /// <summary>Once a second while something runs: the beat that says it is alive, at no cost.</summary>
        public void Beat()
        {
            if (state != "active") return;
            dim = !dim;
            InvalidateVisual();
        }

        protected override void OnRender(DrawingContext dc)
        {
            Point c = new Point(8, 8);
            switch (state)
            {
                case "done":
                    dc.DrawEllipse(Theme.Brush("CanopySoft"), null, c, 8, 8);
                    Stroke(dc, "Canopy", "M4.8,8.3 L7.1,10.6 L11.3,5.9");
                    break;
                case "failed":
                    dc.DrawEllipse(Theme.Brush("CutawaySoft"), null, c, 8, 8);
                    Stroke(dc, "Cutaway", "M5.6,5.6 L10.4,10.4 M10.4,5.6 L5.6,10.4");
                    break;
                case "waiting":
                    dc.DrawEllipse(null, new Pen(Theme.Brush("Hold"), 2), c, 5.6, 5.6);
                    break;
                case "active":
                    dc.DrawEllipse(Theme.Brush("CanopySoft"), null, c, 8, 8);
                    dc.DrawEllipse(Theme.Brush("Canopy"), null, c, dim ? 2.2 : 3.2, dim ? 2.2 : 3.2);
                    break;
                default:
                    dc.DrawEllipse(null, new Pen(Theme.Brush("Ink3"), 1), c, 5.5, 5.5);
                    break;
            }
        }

        static void Stroke(DrawingContext dc, string brush, string path)
        {
            Pen pen = new Pen(Theme.Brush(brush), 1.6);
            pen.StartLineCap = pen.EndLineCap = PenLineCap.Round;
            pen.LineJoin = PenLineJoin.Round;
            dc.DrawGeometry(null, pen, Geometry.Parse(path));
        }

        public static string Word(string state)
        {
            switch (state)
            {
                case "done": return "done";
                case "failed": return "did not work";
                case "waiting": return "waiting for you";
                case "active": return "working";
                default: return "not started";
            }
        }
    }

    /// <summary>How long a question still waits: a ring that empties, with the seconds in it.</summary>
    sealed class CountRing : FrameworkElement, IDrawn
    {
        double part = 1;
        int seconds;

        public CountRing()
        {
            Width = Height = 30;
            VerticalAlignment = VerticalAlignment.Center;
        }

        public void Set(double left, double total)
        {
            part = total > 0 ? Math.Max(0, Math.Min(1, left / total)) : 0;
            seconds = (int)Math.Ceiling(Math.Max(0, left));
            InvalidateVisual();
        }

        protected override void OnRender(DrawingContext dc)
        {
            Point c = new Point(15, 15);
            const double r = 13;
            dc.DrawEllipse(null, new Pen(Theme.Brush("SwitchOff"), 2.6), c, r, r);
            Pen pen = new Pen(Theme.Brush("Hold"), 2.6);
            pen.StartLineCap = pen.EndLineCap = PenLineCap.Round;
            if (part > 0.999) dc.DrawEllipse(null, pen, c, r, r);
            else if (part > 0.001)
            {
                double a = part * 2 * Math.PI;
                StreamGeometry g = new StreamGeometry();
                using (StreamGeometryContext s = g.Open())
                {
                    s.BeginFigure(new Point(15, 15 - r), false, false);
                    s.ArcTo(new Point(15 + r * Math.Sin(a), 15 - r * Math.Cos(a)), new Size(r, r), 0, part > 0.5,
                        SweepDirection.Clockwise, true, false);
                }
                dc.DrawGeometry(null, pen, g);
            }
            FormattedText t = new FormattedText(seconds.ToString(CultureInfo.InvariantCulture), CultureInfo.InvariantCulture,
                FlowDirection.LeftToRight, new Typeface(Theme.Sans, FontStyles.Normal, FontWeights.SemiBold, FontStretches.Normal), 12,
                Theme.Brush("Ink"), VisualTreeHelper.GetDpi(this).PixelsPerDip);
            dc.DrawText(t, new Point(Math.Round(15 - t.Width / 2), Math.Round(15 - t.Height / 2)));
        }
    }

    /// <summary>
    /// The round microphone button. Press and hold talks while it is held; a
    /// short click turns it on and the next one off. The ring is the level.
    /// </summary>
    sealed class MicButton : Button, IDrawn
    {
        const int HoldMs = 350;
        bool on, pressedOn;
        double level;
        DateTime pressed;

        /// <summary>The user wants the microphone on or off.</summary>
        public event Action<bool> Talk;

        public MicButton(string id)
        {
            Template = null;
            Width = Height = 36;
            Cursor = Cursors.Hand;
            SetResourceReference(FocusVisualStyleProperty, "FocusRing");
            VerticalAlignment = VerticalAlignment.Center;
            Ui.Name(this, "Talk", id);
        }

        public bool On
        {
            get { return on; }
            set
            {
                if (on == value) return;
                on = value;
                if (!on) level = 0;
                Ui.Name(this, on ? "Stop listening" : "Talk");
                InvalidateVisual();
            }
        }

        public double Level
        {
            set
            {
                double v = Math.Max(0, Math.Min(1, value));
                if (Math.Abs(v - level) < 0.02) return;
                level = v;
                if (on) InvalidateVisual();
            }
        }

        void Say(bool value)
        {
            Action<bool> talk = Talk;
            if (talk != null) talk(value);
        }

        // Space, Enter and a screen reader's Invoke.
        protected override void OnClick() { Say(!on); }

        protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
        {
            e.Handled = true;
            pressedOn = on;
            pressed = DateTime.UtcNow;
            CaptureMouse();
            if (!on) Say(true);
            InvalidateVisual();
        }

        protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
        {
            e.Handled = true;
            if (!IsMouseCaptured) return;
            ReleaseMouseCapture();
        }

        // Also when the window loses the mouse: a held microphone never stays open by accident.
        protected override void OnLostMouseCapture(MouseEventArgs e)
        {
            bool held = (DateTime.UtcNow - pressed).TotalMilliseconds >= HoldMs;
            if (pressedOn || held) Say(false);
            InvalidateVisual();
        }

        protected override void OnMouseEnter(MouseEventArgs e) { base.OnMouseEnter(e); InvalidateVisual(); }
        protected override void OnMouseLeave(MouseEventArgs e) { base.OnMouseLeave(e); InvalidateVisual(); }

        protected override Size MeasureOverride(Size constraint) { return new Size(36, 36); }

        protected override HitTestResult HitTestCore(PointHitTestParameters p)
        {
            return (p.HitPoint - new Point(ActualWidth / 2, ActualHeight / 2)).Length <= 18 ? new PointHitTestResult(this, p.HitPoint) : null;
        }

        protected override void OnRender(DrawingContext dc)
        {
            Point c = new Point(ActualWidth / 2, ActualHeight / 2);
            if (!IsEnabled) dc.PushOpacity(0.45);
            if (on)
            {
                // Two rings that open with the voice.
                dc.DrawEllipse(Theme.Brush("CanopySoft"), null, c, 14 + 4 * level, 14 + 4 * level);
                dc.DrawEllipse(Theme.Brush("Canopy"), null, c, 14, 14);
            }
            else
            {
                dc.DrawEllipse(IsMouseOver ? Theme.Brush("CanopySoft") : Brushes.Transparent, new Pen(Theme.Brush("Canopy"), 1.4), c, 13.5, 13.5);
            }
            FormattedText t = new FormattedText(Glyphs.Mic, CultureInfo.InvariantCulture, FlowDirection.LeftToRight,
                new Typeface(Theme.Icons, FontStyles.Normal, FontWeights.Normal, FontStretches.Normal), 14,
                on ? Brushes.White : Theme.Brush("Canopy"), VisualTreeHelper.GetDpi(this).PixelsPerDip);
            dc.DrawText(t, new Point(Math.Round(c.X - t.Width / 2), Math.Round(c.Y - t.Height / 2)));
            if (!IsEnabled) dc.Pop();
        }
    }

    /// <summary>A level meter for the microphone test: bars that light up with the voice.</summary>
    sealed class LevelMeter : FrameworkElement, IDrawn
    {
        const int Count = 24;
        double level;

        public LevelMeter()
        {
            Height = 22;
            Width = Count * 8 - 3;
            VerticalAlignment = VerticalAlignment.Center;
        }

        public double Level
        {
            set
            {
                double v = Math.Max(0, Math.Min(1, value));
                if (Math.Abs(v - level) < 0.01) return;
                level = v;
                InvalidateVisual();
            }
        }

        protected override void OnRender(DrawingContext dc)
        {
            int lit = (int)Math.Round(Math.Sqrt(level) * Count);
            for (int i = 0; i < Count; i++)
                dc.DrawRoundedRectangle(Theme.Brush(i < lit ? "Canopy" : "SwitchOff"), null, new Rect(i * 8, 0, 5, ActualHeight), 2.5, 2.5);
        }
    }

    /// <summary>A few choices side by side, one of them on.</summary>
    sealed class Segments : Border
    {
        readonly Dictionary<string, RadioButton> buttons = new Dictionary<string, RadioButton>();
        readonly UniformGrid grid = new UniformGrid();
        bool setting;

        public event Action<string> Picked;

        public Segments(string name, string id)
        {
            CornerRadius = new CornerRadius(9);
            Padding = new Thickness(2);
            Ui.Paint(this, BackgroundProperty, "Sunken");
            grid.Rows = 1;
            Child = grid;
            KeyboardNavigation.SetTabNavigation(grid, KeyboardNavigationMode.Once);
            KeyboardNavigation.SetDirectionalNavigation(grid, KeyboardNavigationMode.Cycle);
            Ui.Name(this, name, id);
        }

        public Segments Add(string id, string title, string help = null)
        {
            RadioButton b = new RadioButton();
            b.SetResourceReference(StyleProperty, "Segment");
            b.Content = title;
            if (grid.Children.Count > 0) b.Margin = new Thickness(2, 0, 0, 0);
            Ui.Name(b, title, AutomationProperties.GetAutomationId(this) + "-" + id, help);
            ToolTipService.SetShowOnDisabled(b, true);
            if (help != null) b.ToolTip = help;
            b.Checked += delegate
            {
                Action<string> picked = Picked;
                if (!setting && picked != null) picked(id);
            };
            buttons[id] = b;
            grid.Children.Add(b);
            return this;
        }

        public string Value
        {
            set
            {
                RadioButton b;
                if (!buttons.TryGetValue(value, out b) || b.IsChecked == true) return;
                setting = true;
                b.IsChecked = true;
                setting = false;
            }
        }

        public void Allow(string id, bool allowed, string help)
        {
            RadioButton b = buttons[id];
            b.IsEnabled = allowed;
            b.ToolTip = help;
            AutomationProperties.SetHelpText(b, help);
        }
    }

    sealed class Choice
    {
        public readonly string Id, Title, Detail;

        public Choice(string id, string title, string detail = null)
        {
            Id = id;
            Title = title;
            Detail = detail;
        }
    }

    /// <summary>
    /// A drop-down whose list opens inside its own window, so it is never a
    /// window of its own: nothing extra to keep out of captures, and it can be
    /// tested with the window off screen.
    /// </summary>
    sealed class Picker : Button
    {
        readonly TextBlock text;
        readonly string label;
        List<Choice> items = new List<Choice>();
        string selected = "";
        ListBox list;
        ViewBase host;
        bool navigating;

        public event Action<string> Picked;
        /// <summary>The list is about to open: ask for what may have changed.</summary>
        public event Action Opening;
        public double ListWidth;

        public Picker(string label, string id, bool link = false)
        {
            this.label = label;
            SetResourceReference(StyleProperty, link ? "PickerLink" : "PickerButton");
            text = new TextBlock();
            text.TextTrimming = TextTrimming.CharacterEllipsis;
            text.VerticalAlignment = VerticalAlignment.Center;
            DockPanel d = Ui.Split(text, Ui.At(new Icon(Glyphs.Down, 10, "Ink2"), 7, 1, 0, 0));
            Content = d;
            Ui.Name(this, label, id);
            Unloaded += delegate { Close(false); };
        }

        public string Value { get { return selected; } }
        public string ValueText { get { return text.Text; } }
        public bool IsOpen { get { return list != null; } }

        /// <summary>`shown` overrides what the button says (else the title of the selected choice).</summary>
        public void Set(IEnumerable<Choice> choices, string id, string shown = null)
        {
            items = new List<Choice>(choices);
            selected = id ?? "";
            string title = shown;
            if (title == null)
                foreach (Choice c in items) if (c.Id == selected) title = c.Title;
            text.Text = title ?? "";
            Ui.Name(this, label + ": " + text.Text);
            if (list != null) Fill();
        }

        protected override void OnClick()
        {
            if (IsOpen) Close(true);
            else Open();
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            if (!IsOpen && (e.Key == Key.Down || e.Key == Key.Up)) { Open(); e.Handled = true; }
            else base.OnKeyDown(e);
        }

        public void Open()
        {
            if (IsOpen) return;
            Action opening = Opening;
            if (opening != null) opening();
            host = Ui.Above<ViewBase>(this);
            if (host == null) return;
            list = new ListBox();
            list.SetResourceReference(StyleProperty, "PlainList");
            list.SetResourceReference(ItemsControl.ItemContainerStyleProperty, "PlainItem");
            list.Padding = new Thickness(4);
            Ui.Name(list, label, AutomationProperties.GetAutomationId(this) + "-list");
            list.PreviewKeyDown += ListKey;
            list.SelectionChanged += delegate { if (!navigating && list != null && list.SelectedItem != null) Choose(list.SelectedItem as ListBoxItem); };
            Fill();
            host.OpenLayer(this, list, ListWidth);
            Dispatcher.BeginInvoke(DispatcherPriority.Input, (Action)delegate
            {
                if (list == null) return;
                ListBoxItem at = null;
                foreach (ListBoxItem i in list.Items) if (at == null || (string)i.Tag == selected) at = i;
                if (at != null) { at.BringIntoView(); Ui.Focus(at); }
            });
            Say(true);
        }

        void Fill()
        {
            navigating = true;
            list.Items.Clear();
            foreach (Choice c in items)
            {
                ListBoxItem i = new ListBoxItem();
                bool on = c.Id == selected;
                StackPanel words = Ui.Column(Ui.Line(c.Title, Theme.Body, "Ink", on));
                if (!string.IsNullOrEmpty(c.Detail)) words.Children.Add(Ui.Line(c.Detail, Theme.Caption, "Ink3"));
                i.Content = on ? Ui.Split(words, Ui.At(new Icon(Glyphs.Check, 12, "Accent"), 8, 0, 0, 0)) : (UIElement)words;
                i.Padding = new Thickness(10, 5, 10, 5);
                i.Tag = c.Id;
                TextSearch.SetText(i, c.Title);
                Ui.Name(i, string.IsNullOrEmpty(c.Detail) ? c.Title : c.Title + ", " + c.Detail, "choice-" + c.Id);
                i.PreviewMouseLeftButtonUp += delegate(object sender, MouseButtonEventArgs e) { e.Handled = true; Choose((ListBoxItem)sender); };
                list.Items.Add(i);
            }
            navigating = false;
        }

        void ListKey(object sender, KeyEventArgs e)
        {
            switch (e.Key)
            {
                case Key.Escape:
                    Close(true);
                    e.Handled = true;
                    return;
                case Key.Tab:
                    Close(true);
                    return;
                case Key.Enter:
                case Key.Space:
                    ListBoxItem at = Keyboard.FocusedElement as ListBoxItem;
                    if (at != null) Choose(at);
                    e.Handled = true;
                    return;
            }
            // Arrows and letters only move through the list; they choose nothing yet.
            navigating = true;
            Dispatcher.BeginInvoke(DispatcherPriority.Background, (Action)delegate { navigating = false; });
        }

        void Choose(ListBoxItem item)
        {
            if (item == null) return;
            string id = (string)item.Tag;
            Close(true);
            Action<string> picked = Picked;
            if (picked != null && id != selected) picked(id);
        }

        public void Close(bool focus)
        {
            if (list == null) return;
            list = null;
            host.CloseLayer();
            if (focus) Ui.Focus(this);
            Say(false);
        }

        void Say(bool open)
        {
            AutomationPeer peer = UIElementAutomationPeer.FromElement(this);
            if (peer != null)
                peer.RaisePropertyChangedEvent(ExpandCollapsePatternIdentifiers.ExpandCollapseStateProperty,
                    open ? ExpandCollapseState.Collapsed : ExpandCollapseState.Expanded,
                    open ? ExpandCollapseState.Expanded : ExpandCollapseState.Collapsed);
        }

        protected override AutomationPeer OnCreateAutomationPeer() { return new Peer(this); }

        sealed class Peer : ButtonAutomationPeer, IExpandCollapseProvider, IValueProvider
        {
            public Peer(Picker owner) : base(owner) { }

            Picker P { get { return (Picker)Owner; } }
            protected override AutomationControlType GetAutomationControlTypeCore() { return AutomationControlType.ComboBox; }
            protected override string GetClassNameCore() { return "Picker"; }

            public override object GetPattern(PatternInterface pattern)
            {
                return pattern == PatternInterface.ExpandCollapse || pattern == PatternInterface.Value ? this : base.GetPattern(pattern);
            }

            public ExpandCollapseState ExpandCollapseState
            {
                get { return P.IsOpen ? ExpandCollapseState.Expanded : ExpandCollapseState.Collapsed; }
            }
            public void Expand() { P.Open(); }
            public void Collapse() { P.Close(false); }
            public bool IsReadOnly { get { return true; } }
            public string Value { get { return P.ValueText; } }
            public void SetValue(string value) { throw new InvalidOperationException("Choose from the list."); }
        }
    }

    /// <summary>
    /// The root of every window's content: type, and one layer above it all
    /// where a drop-down opens.
    /// </summary>
    class ViewBase : Grid
    {
        readonly Canvas layer = new Canvas();
        Picker opener;

        public ViewBase()
        {
            System.Windows.Documents.TextElement.SetFontFamily(this, Theme.Sans);
            System.Windows.Documents.TextElement.SetFontSize(this, Theme.Body);
            Ui.Paint(this, System.Windows.Documents.TextElement.ForegroundProperty, "Ink");
            Ui.Paint(this, BackgroundProperty, "Surface");
            UseLayoutRounding = true;
            SnapsToDevicePixels = true;
            // Crisp letters at 100 %; the layout-true ones look better from 150 %.
            TextOptions.SetTextFormattingMode(this, TextFormattingMode.Display);
            layer.Background = Brushes.Transparent;
            layer.Visibility = Visibility.Collapsed;
            SetZIndex(layer, 100);
            SetRowSpan(layer, 20);
            SetColumnSpan(layer, 20);
            layer.PreviewMouseDown += delegate(object sender, MouseButtonEventArgs e)
            {
                if (e.OriginalSource == layer && opener != null) { opener.Close(false); e.Handled = true; }
            };
            Children.Add(layer);
        }

        protected override void OnDpiChanged(DpiScale oldDpi, DpiScale newDpi)
        {
            base.OnDpiChanged(oldDpi, newDpi);
            TextOptions.SetTextFormattingMode(this, newDpi.DpiScaleX < 1.5 ? TextFormattingMode.Display : TextFormattingMode.Ideal);
        }

        /// <summary>Shows `content` under `anchor`, or above it when there is more room.</summary>
        public void OpenLayer(Picker anchor, FrameworkElement content, double width)
        {
            CloseLayer();
            opener = anchor;
            Border box = new Border();
            box.CornerRadius = new CornerRadius(9);
            box.BorderThickness = new Thickness(1);
            Ui.Paint(box, Border.BackgroundProperty, "Raised");
            Ui.Paint(box, Border.BorderBrushProperty, "HairlineStrong");
            box.Child = content;
            Point at = anchor.TransformToAncestor(this).Transform(new Point(0, 0));
            double w = Math.Min(Math.Max(width, anchor.ActualWidth), ActualWidth - 16);
            double below = ActualHeight - at.Y - anchor.ActualHeight - 12, above = at.Y - 12;
            box.Width = w;
            box.Measure(new Size(w, double.PositiveInfinity));
            double want = Math.Min(box.DesiredSize.Height, 320);
            bool up = want > below && above > below;
            double h = Math.Max(60, Math.Min(want, up ? above : below));
            box.Height = h;
            Canvas.SetLeft(box, Math.Max(8, Math.Min(at.X, ActualWidth - w - 8)));
            Canvas.SetTop(box, up ? at.Y - h - 4 : at.Y + anchor.ActualHeight + 4);
            layer.Children.Add(box);
            layer.Visibility = Visibility.Visible;
        }

        public void CloseLayer()
        {
            layer.Children.Clear();
            layer.Visibility = Visibility.Collapsed;
            opener = null;
        }

        /// <summary>True when Esc closed something here instead of the window.</summary>
        public bool CloseOpenList()
        {
            if (opener == null) return false;
            opener.Close(true);
            return true;
        }
    }
}

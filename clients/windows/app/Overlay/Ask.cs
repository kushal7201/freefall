// The confirmation: the question, what counts as an answer, and how it looks.
//
// A no always counts. A yes counts only when the person at the computer gave
// it: pressed and released on Allow with a real device, not in the first half
// second (a click already on its way cannot press it), not from a program
// (Freefall's own clicks carry a tag, SendInput and posted messages are told
// apart by Windows), and once. Assistive tools are told the words and where
// the buttons are but get no "invoke" for Allow: they click it, and that
// click is judged like any other.

using System;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;

namespace Freefall.OnScreen
{
    enum Part { None, Body, Cancel, Allow }

    sealed class Question
    {
        /// <summary>No yes counts in the first seconds of a question.</summary>
        public const double Settle = 0.5;
        /// <summary>The engine's clock says no at zero. This long after ours, the question goes by itself.</summary>
        public const double Grace = 2;
        /// <summary>After an answer the window stays this long, so a second click does not fall through it.</summary>
        public const double Linger = 0.35;
        const double HintTime = 2.5;

        public readonly string Id, Text, Detail;
        readonly double seconds, from;
        Part pressed;
        double hintAt = double.NegativeInfinity;
        public double EndedAt = double.PositiveInfinity;

        public Question(string id, string text, string detail, double seconds, double now)
        {
            Id = id ?? "";
            Text = Words.Clean(text, false, 600);
            if (Text.Length == 0) Text = "Allow this?";
            Detail = Words.Clean(detail, true, 600).Trim();
            this.seconds = seconds > 0 && seconds < 86400 ? seconds : 0;
            from = now;
        }

        public bool Open { get { return double.IsInfinity(EndedAt); } }
        /// <summary>False when no time was given: then there is no ring.</summary>
        public bool Timed { get { return seconds > 0; } }
        public double Left(double now) { return Timed ? Math.Max(0, seconds - (now - from)) : double.PositiveInfinity; }
        public double Share(double now) { return Timed ? Tint.Clamp(Left(now) / seconds) : 1; }
        /// <summary>A yes may be given now.</summary>
        public bool Armed(double now) { return Open && now - from >= Settle && Left(now) > 0; }
        public bool Stale(double now) { return Timed && now - from >= seconds + Grace; }
        public Part Pressed { get { return pressed; } }
        /// <summary>Why the last click on Allow did nothing, for a moment.</summary>
        public bool Hinting(double now) { return Open && now - hintAt < HintTime; }

        public void Down(Part part, double now, InputFacts input)
        {
            pressed = Part.None;
            if (!Open) return;
            if (part == Part.Cancel) pressed = part;
            else if (part == Part.Allow && Armed(now))
            {
                if (input.Real) pressed = part;
                else if (!input.Ours) hintAt = now; // a remote-control program: say why nothing happened
            }
        }

        /// <summary>The answer this release gives; null when it gives none.</summary>
        public bool? Up(Part part, double now, InputFacts input)
        {
            Part was = pressed;
            pressed = Part.None;
            if (!Open || part != was) return null;
            if (part == Part.Cancel) { EndedAt = now; return false; }
            if (part != Part.Allow || !Armed(now) || !input.Real) return null;
            EndedAt = now;
            return true;
        }

        /// <summary>The button went up somewhere else.</summary>
        public void LetGo() { pressed = Part.None; }
    }

    /// <summary>The seconds left as a ring with the number in it.</summary>
    sealed class Ring : FrameworkElement
    {
        double share = 1;
        int number = -1;
        readonly double scale;
        FormattedText text;

        public Ring(double scale)
        {
            this.scale = scale;
            Width = Height = 22;
            Focusable = false;
        }

        public void Set(double newShare, int newNumber)
        {
            newShare = Math.Round(newShare, 3);
            if (newShare == share && newNumber == number) return;
            if (newNumber != number) text = null;
            share = newShare;
            number = newNumber;
            InvalidateVisual();
        }

        protected override void OnRender(DrawingContext dc)
        {
            Point c = new Point(11, 11);
            const double r = 9.9;
            dc.DrawEllipse(null, Tint.Line(Palette.Fade(Palette.Ink, 0.13), 2.2), c, r, r);
            Pen pen = Tint.Line(Palette.Hold, 2.2);
            if (share >= 0.999) dc.DrawEllipse(null, pen, c, r, r);
            else if (share > 0.002)
            {
                double a = 2 * Math.PI * share;
                StreamGeometry g = new StreamGeometry();
                using (StreamGeometryContext s = g.Open())
                {
                    s.BeginFigure(new Point(c.X, c.Y - r), false, false);
                    s.ArcTo(new Point(c.X + r * Math.Sin(a), c.Y - r * Math.Cos(a)), new Size(r, r), 0, share > 0.5, SweepDirection.Clockwise, true, true);
                }
                g.Freeze();
                dc.DrawGeometry(null, pen, g);
            }
            if (number < 0) return;
            if (text == null) text = Words.Set(number.ToString(), number > 99 ? 9 : 11, FontWeights.SemiBold, Palette.Ink, 0, 1, scale);
            dc.DrawText(text, new Point(Math.Round(c.X - text.Width / 2), Math.Round(c.Y - text.Height / 2)));
        }
    }

    /// <summary>A capsule with a word. It never takes the focus and offers no way to press it but a click.</summary>
    sealed class Capsule : Border
    {
        readonly TextBlock word;
        readonly string name;

        public Capsule(string text, string name)
        {
            this.name = name;
            Height = 24;
            CornerRadius = new CornerRadius(12);
            Padding = new Thickness(11, 0, 11, 0);
            Focusable = false;
            Cursor = Cursors.Hand;
            VerticalAlignment = VerticalAlignment.Center;
            word = new TextBlock();
            word.Text = text;
            word.FontFamily = Words.Ui;
            word.FontSize = 12;
            word.FontWeight = FontWeights.SemiBold;
            word.VerticalAlignment = VerticalAlignment.Center;
            Child = word;
        }

        public void Dress(Color text, Color back)
        {
            word.Foreground = Tint.Of(text);
            Background = Tint.Of(back);
        }

        protected override AutomationPeer OnCreateAutomationPeer() { return new Peer(this); }

        sealed class Peer : FrameworkElementAutomationPeer
        {
            readonly Capsule owner;
            public Peer(Capsule owner) : base(owner) { this.owner = owner; }
            protected override AutomationControlType GetAutomationControlTypeCore() { return AutomationControlType.Button; }
            protected override string GetClassNameCore() { return "Capsule"; }
            protected override string GetNameCore() { return owner.name; }
            protected override System.Collections.Generic.List<AutomationPeer> GetChildrenCore() { return null; }
            protected override bool IsControlElementCore() { return true; }
            protected override bool IsContentElementCore() { return true; }
        }
    }

    /// <summary>The pill with a question: ring, words, Cancel, Allow.</summary>
    sealed class AskView : Border
    {
        readonly Ring ring;
        readonly TextBlock question, detail, hint;
        readonly Capsule cancel, allow;
        const double Widest = 420;

        public AskView(Question q, double roomForAll, double scale, double now)
        {
            ring = new Ring(scale);
            UseLayoutRounding = true;
            SnapsToDevicePixels = true;
            Focusable = false;
            MinHeight = 34;
            CornerRadius = new CornerRadius(17);
            Background = Tint.Of(Palette.Surface);
            BorderThickness = new Thickness(1);
            Padding = new Thickness(5, 4, 4, 4);
            AutomationProperties.SetName(this, "Freefall asks: " + q.Text);
            AutomationProperties.SetLiveSetting(this, AutomationLiveSetting.Assertive);

            double room = Math.Max(120, Math.Min(Widest, roomForAll - 210));
            question = Line(q.Text, 12, FontWeights.SemiBold, Palette.Ink, room);
            question.MaxHeight = 17 * 5;
            StackPanel text = new StackPanel();
            text.VerticalAlignment = VerticalAlignment.Center;
            text.Margin = new Thickness(8, 0, 10, 1);
            text.Children.Add(question);
            detail = Line(q.Detail, 11.5, FontWeights.Normal, Palette.Ink2, room);
            detail.MaxHeight = 16 * 5;
            if (q.Detail.Length > 0)
            {
                text.Margin = new Thickness(8, 4, 10, 5);
                text.Children.Add(detail);
            }
            hint = Line("Click Allow with this computer's own mouse.", 11.5, FontWeights.Normal, Tint.Readable(Palette.HoldDeep, Palette.Surface), room);
            hint.Visibility = Visibility.Collapsed;
            text.Children.Add(hint);

            Border split = new Border();
            split.Width = 1;
            split.Height = 18;
            split.Background = Tint.Of(Palette.HairlineStrong);
            split.VerticalAlignment = VerticalAlignment.Center;
            cancel = new Capsule("Cancel", "Cancel");
            cancel.Margin = new Thickness(8, 0, 2, 0);
            allow = new Capsule("Allow", "Allow");

            StackPanel row = new StackPanel();
            row.Orientation = Orientation.Horizontal;
            ring.VerticalAlignment = VerticalAlignment.Center;
            ring.Margin = new Thickness(0, 1, 0, 1);
            row.Children.Add(ring);
            row.Children.Add(text);
            row.Children.Add(split);
            row.Children.Add(cancel);
            row.Children.Add(allow);
            Child = row;
            Show(q, now, Part.None, 0);
        }

        protected override AutomationPeer OnCreateAutomationPeer() { return new FrameworkElementAutomationPeer(this); }

        static TextBlock Line(string s, double size, FontWeight weight, Color color, double room)
        {
            TextBlock t = new TextBlock();
            t.Text = s;
            t.FontFamily = Words.Ui;
            t.FontSize = size;
            t.FontWeight = weight;
            t.Foreground = Tint.Of(color);
            t.TextWrapping = TextWrapping.Wrap;
            t.TextTrimming = TextTrimming.CharacterEllipsis;
            t.MaxWidth = room;
            return t;
        }

        /// <summary>Its size, with a little room: on a scaled display lines are a hair higher.</summary>
        public Size Natural()
        {
            InvalidateMeasure();
            Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
            double k = LayoutTransform.Value.M11; // in its window the display's scale is part of the measure
            return new Size(Math.Ceiling(DesiredSize.Width / k) + 1, Math.Ceiling(DesiredSize.Height / k / 2) * 2 + (detail.Text.Length > 0 ? 2 : 0));
        }

        /// <summary>What is under a point of this view. Everything that is not a button is the body.</summary>
        public Part At(Point p)
        {
            if (Holds(cancel, p)) return Part.Cancel;
            if (Holds(allow, p)) return Part.Allow;
            return Part.Body;
        }

        bool Holds(FrameworkElement e, Point p)
        {
            Rect r = Where(e);
            r.Inflate(1, 4); // up to the pill's edge: the same place for the hand and the eye
            return r.Contains(p);
        }

        Rect Where(FrameworkElement e)
        {
            return e.TransformToAncestor(this).TransformBounds(new Rect(0, 0, e.ActualWidth, e.ActualHeight));
        }

        public Rect CancelAt { get { return Where(cancel); } }
        public Rect AllowAt { get { return Where(allow); } }

        /// <summary>
        /// The moment. `room`: how much wider the pill may grow for the hint. True
        /// when the hint came or went: the pill has another size.
        /// </summary>
        public bool Show(Question q, double now, Part hover, double room)
        {
            Visibility wanted = q.Hinting(now) ? Visibility.Visible : Visibility.Collapsed;
            bool resized = hint.Visibility != wanted;
            if (resized && wanted == Visibility.Visible)
                hint.MaxWidth = Math.Min(Widest, Math.Max(question.ActualWidth, detail.ActualWidth) + Math.Max(0, room));
            hint.Visibility = wanted;
            ring.Visibility = q.Timed ? Visibility.Visible : Visibility.Collapsed;
            if (q.Timed) ring.Set(q.Share(now), (int)Math.Ceiling(q.Left(now) - 0.001));
            bool armed = q.Armed(now);
            bool over = hover != Part.None;
            BorderBrush = Tint.Of(over ? Palette.Fade(Palette.Hold, 0.9) : Tint.Edge);
            Part pressed = q.Pressed;
            cancel.Dress(Palette.Ink, Palette.Fade(Palette.Ink, pressed == Part.Cancel ? 0.22 : hover == Part.Cancel ? 0.16 : 0.08));
            Color go = Tint.Readable(Palette.Canopy, Palette.Surface);
            Color back = Palette.Fade(Palette.Canopy, pressed == Part.Allow ? 0.30 : hover == Part.Allow && armed ? 0.18 : 0);
            // On its tinted back the word needs a little more to stay readable.
            if (back.A > 0) go = Tint.Readable(go, Tint.Mix(Palette.Surface, Palette.Canopy, back.A / 255.0));
            allow.Dress(go, back);
            allow.Opacity = armed || !q.Open ? 1 : 0.5;
            return resized;
        }
    }
}

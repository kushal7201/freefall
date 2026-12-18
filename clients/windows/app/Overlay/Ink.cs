// How drawings look and where a click on one counts: the same geometry for
// both, so a click lands on what is drawn. Port of DrawLayer.swift, with
// strokes instead of blur for the halo (a blur is computed again on every
// frame of ink) and words whose colour always reads on their label.

using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;

namespace Freefall.OnScreen
{
    /// <summary>One drawing laid out on its display, in units from the display's corner.</summary>
    sealed class Laid
    {
        public Display Home;
        /// <summary>Where it was asked for, in global physical pixels. On no display, nothing is shown.</summary>
        public Rect Is;
        /// <summary>The whole stroke; null for badges, words and cards.</summary>
        public Geometry Path;
        /// <summary>The stroke as short straight pieces, and how far along each point is.</summary>
        public List<Point> Line;
        public double[] Far;
        public Rect Box;
        /// <summary>The capsule with its words; empty without any.</summary>
        public Rect Label = Rect.Empty;
        public Rect Card = Rect.Empty;
        public Rect Close;
        /// <summary>The arrow's end, and where its last piece comes from.</summary>
        public Point Tip, Before;
        public FormattedText Words;
        /// <summary>Everything it paints.</summary>
        public Rect Reach;
        public bool Dark;

        /// <summary>`Reach` in global physical pixels.</summary>
        public Rect Covers
        {
            get
            {
                double s = Home.Scale;
                return new Rect(Home.Bounds.X + Reach.X * s, Home.Bounds.Y + Reach.Y * s, Reach.Width * s, Reach.Height * s);
            }
        }
    }

    static class Ink
    {
        const double Badge = 26, CloseSize = 18, Mark = 14, MarkSpan = 18, CardText = 224, CardHead = 20;

        // ---- layout ----

        public static Laid Lay(Drawing d, Display home)
        {
            Laid l = new Laid();
            l.Home = home;
            l.Dark = Palette.Dark;
            double s = home.Scale;
            Rect all = new Rect(0, 0, home.Bounds.Width / s, home.Bounds.Height / s);
            Point at = To(home, d.X, d.Y);
            l.Is = Asked(d, 24 * s);
            switch (d.Shape)
            {
                case Shape.Box:
                    l.Box = new Rect(at.X, at.Y, d.W / s, d.H / s);
                    l.Path = Round(l.Box, Math.Min(8, Math.Min(l.Box.Width, l.Box.Height) / 3), l.Line = new List<Point>());
                    break;
                case Shape.Ellipse:
                    l.Box = new Rect(at.X, at.Y, d.W / s, d.H / s);
                    l.Path = Oval(l.Box, l.Line = new List<Point>());
                    break;
                case Shape.Circle:
                    l.Box = new Rect(at.X - d.W / s, at.Y - d.W / s, 2 * d.W / s, 2 * d.W / s);
                    l.Path = Oval(l.Box, l.Line = new List<Point>());
                    break;
                case Shape.Line:
                case Shape.Arrow:
                {
                    Point a = To(home, d.Points[0]), b = To(home, d.Points[d.Points.Count - 1]);
                    l.Tip = b;
                    l.Before = a;
                    l.Line = new List<Point>();
                    l.Line.Add(a);
                    StreamGeometry g = new StreamGeometry();
                    using (StreamGeometryContext c = g.Open())
                    {
                        c.BeginFigure(a, false, false);
                        if (d.Shape == Shape.Arrow && !d.Straight && (b - a).Length > 1)
                        {
                            l.Before = Bend(a, b);
                            c.QuadraticBezierTo(l.Before, b, true, true);
                            // The same curve as a cubic one.
                            Curve(l.Line, a, a + (l.Before - a) * (2 / 3.0), b + (l.Before - b) * (2 / 3.0), b);
                        }
                        else
                        {
                            c.LineTo(b, true, true);
                            l.Line.Add(b);
                        }
                    }
                    g.Freeze();
                    l.Path = g;
                    l.Box = new Rect(a, b);
                    break;
                }
                case Shape.Stroke:
                case Shape.Pen:
                case Shape.Marker:
                    l.Path = Smooth(d.Points, home, l.Line = new List<Point>());
                    l.Box = l.Path.Bounds;
                    break;
                case Shape.Step:
                    l.Box = new Rect(at.X - Badge / 2, at.Y - Badge / 2, Badge, Badge);
                    break;
                case Shape.Label:
                    l.Words = LabelWords(d, s);
                    l.Label = Inside(new Rect(new Point(at.X - LabelSize(l.Words).Width / 2, at.Y), LabelSize(l.Words)), all, 4);
                    l.Box = l.Label;
                    break;
                case Shape.Text:
                    l.Words = Words.Set(d.Words, 15, FontWeights.SemiBold, Colors.White, 420, 3, s);
                    l.Box = new Rect(at.X, at.Y - l.Words.Height / 2, MarkSpan + Math.Ceiling(l.Words.WidthIncludingTrailingWhitespace), l.Words.Height);
                    l.Box = Inside(l.Box, all, 4);
                    break;
                case Shape.Card:
                {
                    l.Words = Words.Set(d.Words, 12.5, FontWeights.Normal, Palette.Ink, CardText, 24, s);
                    Size size = new Size(Math.Max(120, Math.Ceiling(l.Words.WidthIncludingTrailingWhitespace) + 36), Math.Ceiling(l.Words.Height) + 24 + CardHead);
                    l.Card = Beside(size, new Rect(at.X - 1, at.Y - 1, 2, 2), all, 8, 8);
                    l.Box = l.Card;
                    l.Tip = at;
                    break;
                }
            }
            if (l.Path != null)
            {
                l.Far = new double[l.Line.Count];
                for (int i = 1; i < l.Line.Count; i++) l.Far[i] = l.Far[i - 1] + (l.Line[i] - l.Line[i - 1]).Length;
            }
            if (d.Words.Length > 0 && (l.Path != null || d.Shape == Shape.Step))
            {
                l.Words = LabelWords(d, s);
                l.Label = Inside(LabelBeside(d, l, all, LabelSize(l.Words)), all, 4);
            }
            l.Close = CloseAt(d, l, at, all);
            Rect reach = l.Box;
            double wide = d.LineWidth / 2 + (l.Path != null ? 12 + (d.Shape == Shape.Arrow ? 14 : 0) : 16);
            reach.Inflate(wide, wide);
            if (!l.Label.IsEmpty) reach.Union(Rect.Inflate(l.Label, 16, 16));
            if (!l.Card.IsEmpty) reach.Union(Rect.Inflate(new Rect(l.Tip, l.Tip), 6, 6));
            reach.Union(Rect.Inflate(l.Close, 8, 8));
            l.Reach = reach;
            return l;
        }

        static Rect Asked(Drawing d, double around)
        {
            Rect r = new Rect(d.X, d.Y, 0, 0);
            if (d.Shape == Shape.Box || d.Shape == Shape.Ellipse) r = new Rect(d.X, d.Y, d.W, d.H);
            else if (d.Shape == Shape.Circle) r.Inflate(d.W, d.W);
            else if (d.Points != null) foreach (Point p in d.Points) r.Union(p);
            else r.Inflate(around, around);
            return r;
        }

        static Point To(Display home, double x, double y)
        {
            return new Point((x - home.Bounds.X) / home.Scale, (y - home.Bounds.Y) / home.Scale);
        }

        static Point To(Display home, Point p) { return To(home, p.X, p.Y); }

        static Rect Inside(Rect r, Rect all, double margin)
        {
            r.X = Math.Max(all.Left + margin, Math.Min(r.X, all.Right - margin - r.Width));
            r.Y = Math.Max(all.Top + margin, Math.Min(r.Y, all.Bottom - margin - r.Height));
            return r;
        }

        static FormattedText LabelWords(Drawing d, double scale)
        {
            Color fill, words;
            Tint.Label(d.Color, out fill, out words);
            return Words.Set(d.Words, 12.5, FontWeights.SemiBold, words, 280, 4, scale);
        }

        static Size LabelSize(FormattedText t)
        {
            return new Size(Math.Ceiling(t.WidthIncludingTrailingWhitespace) + 20 + MarkSpan, Math.Max(22, Math.Ceiling(t.Height) + 7));
        }

        // Beside the shape when there is room, else under it, else over it. Beside
        // covers the least of an app: lists and forms run down, not across.
        static Rect LabelBeside(Drawing d, Laid l, Rect all, Size size)
        {
            switch (d.Shape)
            {
                case Shape.Line:
                case Shape.Arrow:
                {
                    Point a = l.Line[0];
                    bool up = a.Y <= l.Tip.Y; // at the tail, away from the head
                    return new Rect(new Point(a.X - size.Width / 2, up ? a.Y - size.Height - 8 : a.Y + 8), size);
                }
                case Shape.Step:
                {
                    Point c = new Point(l.Box.X + Badge / 2, l.Box.Y + Badge / 2);
                    double left = c.X - Badge / 2 - 6 - size.Width;
                    return new Rect(new Point(left >= all.Left + 8 ? left : c.X + Badge / 2 + 6, c.Y - size.Height / 2), size);
                }
                default:
                    if (l.Box.Right + 10 + size.Width <= all.Right - 8)
                        return new Rect(new Point(l.Box.Right + 10, l.Box.Y + (l.Box.Height - size.Height) / 2), size);
                    double middle = l.Box.X + (l.Box.Width - size.Width) / 2;
                    if (l.Box.Bottom + 8 + size.Height + 8 <= all.Bottom) return new Rect(new Point(middle, l.Box.Bottom + 8), size);
                    return new Rect(new Point(middle, l.Box.Y - size.Height - 8), size);
            }
        }

        /// <summary>A card next to a place: right of it, else left, else under it, then kept on the display.</summary>
        public static Rect Beside(Size size, Rect near, Rect all, double margin, double top)
        {
            Rect area = new Rect(all.X + margin, all.Y + top, Math.Max(1, all.Width - 2 * margin), Math.Max(1, all.Height - top - margin));
            double x = near.Right + 14, y = near.Y;
            if (x + size.Width > area.Right)
            {
                if (near.X - 14 - size.Width >= area.X) x = near.X - 14 - size.Width;
                else { x = near.X; y = near.Bottom + 14; }
            }
            x = Math.Min(Math.Max(x, area.X), Math.Max(area.X, area.Right - size.Width));
            y = Math.Min(Math.Max(y, area.Y), Math.Max(area.Y, area.Bottom - size.Height));
            return new Rect(Math.Round(x), Math.Round(y), size.Width, size.Height);
        }

        static Rect CloseAt(Drawing d, Laid l, Point at, Rect all)
        {
            Point corner;
            if (d.Shape == Shape.Line || d.Shape == Shape.Arrow) corner = l.Line[0];
            else if (d.Shape == Shape.Step) corner = new Point(at.X + 14, at.Y - 14);
            else corner = l.Box.TopRight;
            return Inside(new Rect(corner.X - CloseSize / 2, corner.Y - CloseSize / 2, CloseSize, CloseSize), all, 1);
        }

        // ---- shapes ----

        // Every shape is made twice: the exact path, and points along it for
        // drawing it on and for clicks (WPF flattens no path that is not filled).

        // Clockwise from the top left, the way a hand would draw it.
        static Geometry Round(Rect r, double q, List<Point> line)
        {
            StreamGeometry g = new StreamGeometry();
            Size corner = new Size(q, q);
            Point[] to = { new Point(r.Right - q, r.Y), new Point(r.Right, r.Bottom - q), new Point(r.X + q, r.Bottom), new Point(r.X, r.Y + q) };
            Point[] turned = { new Point(r.Right, r.Y + q), new Point(r.Right - q, r.Bottom), new Point(r.X, r.Bottom - q), new Point(r.X + q, r.Y) };
            Point[] middle = { new Point(r.Right - q, r.Y + q), new Point(r.Right - q, r.Bottom - q), new Point(r.X + q, r.Bottom - q), new Point(r.X + q, r.Y + q) };
            using (StreamGeometryContext c = g.Open())
            {
                c.BeginFigure(new Point(r.X + q, r.Y), true, true);
                line.Add(new Point(r.X + q, r.Y));
                for (int i = 0; i < 4; i++)
                {
                    c.LineTo(to[i], true, true);
                    c.ArcTo(turned[i], corner, 0, false, SweepDirection.Clockwise, true, true);
                    line.Add(to[i]);
                    Arc(line, middle[i], q, q, -90 + 90 * i, 90, 5);
                }
            }
            g.Freeze();
            return g;
        }

        // From the top, clockwise.
        static Geometry Oval(Rect r, List<Point> line)
        {
            StreamGeometry g = new StreamGeometry();
            Size half = new Size(Math.Max(0.1, r.Width / 2), Math.Max(0.1, r.Height / 2));
            Point middle = new Point(r.X + r.Width / 2, r.Y + r.Height / 2);
            using (StreamGeometryContext c = g.Open())
            {
                c.BeginFigure(new Point(middle.X, r.Y), true, true);
                c.ArcTo(new Point(middle.X, r.Bottom), half, 0, false, SweepDirection.Clockwise, true, true);
                c.ArcTo(new Point(middle.X, r.Y), half, 0, false, SweepDirection.Clockwise, true, true);
            }
            g.Freeze();
            line.Add(new Point(middle.X, r.Y));
            Arc(line, middle, half.Width, half.Height, -90, 360, 72);
            return g;
        }

        static void Arc(List<Point> line, Point c, double rx, double ry, double from, double sweep, int pieces)
        {
            for (int i = 1; i <= pieces; i++)
            {
                double a = (from + sweep * i / pieces) * Math.PI / 180;
                line.Add(new Point(c.X + rx * Math.Cos(a), c.Y + ry * Math.Sin(a)));
            }
        }

        static void Curve(List<Point> line, Point a, Point b, Point c, Point d)
        {
            double far = (b - a).Length + (c - b).Length + (d - c).Length;
            int pieces = (int)Math.Min(60, Math.Max(1, Math.Ceiling(far / 5)));
            for (int i = 1; i <= pieces; i++)
            {
                double t = (double)i / pieces, u = 1 - t;
                double p = u * u * u, q = 3 * u * u * t, r = 3 * u * t * t, s = t * t * t;
                line.Add(new Point(p * a.X + q * b.X + r * c.X + s * d.X, p * a.Y + q * b.Y + r * c.Y + s * d.Y));
            }
        }

        /// <summary>Where a curved arrow bends to: the side that points up the screen, like the companion's flight.</summary>
        static Point Bend(Point a, Point b)
        {
            Vector way = b - a;
            double d = way.Length;
            Vector n = new Vector(-way.Y / d, way.X / d);
            if (n.Y > 0 || n.Y == 0 && n.X > 0) n = -n;
            return new Point((a.X + b.X) / 2, (a.Y + b.Y) / 2) + n * Math.Min(d * 0.2, 80);
        }

        // A smooth curve through every point (Catmull-Rom).
        static Geometry Smooth(List<Point> from, Display home, List<Point> line)
        {
            line.Add(To(home, from[0]));
            StreamGeometry g = new StreamGeometry();
            using (StreamGeometryContext c = g.Open())
            {
                c.BeginFigure(To(home, from[0]), false, false);
                for (int i = 0; i + 1 < from.Count; i++)
                {
                    Point p0 = To(home, from[Math.Max(0, i - 1)]), p1 = To(home, from[i]), p2 = To(home, from[i + 1]),
                        p3 = To(home, from[Math.Min(from.Count - 1, i + 2)]);
                    Point a = p1 + (p2 - p0) / 6, b = p2 - (p3 - p1) / 6;
                    c.BezierTo(a, b, p2, true, true);
                    Curve(line, p1, a, b, p2);
                }
            }
            g.Freeze();
            return g;
        }

        /// <summary>The first `part` of the stroke.</summary>
        static Geometry Begin(Laid l, double part)
        {
            double end = l.Far[l.Far.Length - 1] * part;
            StreamGeometry g = new StreamGeometry();
            using (StreamGeometryContext c = g.Open())
            {
                c.BeginFigure(l.Line[0], false, false);
                for (int i = 1; i < l.Line.Count; i++)
                {
                    if (l.Far[i] <= end) { c.LineTo(l.Line[i], true, true); continue; }
                    double piece = l.Far[i] - l.Far[i - 1];
                    if (piece > 0) c.LineTo(l.Line[i - 1] + (l.Line[i] - l.Line[i - 1]) * ((end - l.Far[i - 1]) / piece), true, true);
                    break;
                }
            }
            g.Freeze();
            return g;
        }

        // ---- painting ----

        /// <summary>The drawing with `k` of it drawn. Its fading is the caller's.</summary>
        public static void Paint(DrawingContext dc, Drawing d, Laid l, double k, bool still)
        {
            Color color = d.Color;
            switch (d.Shape)
            {
                case Shape.Step: Step(dc, d, l, k, still); return;
                case Shape.Label: Capsule(dc, l.Label, l.Words, color); return;
                case Shape.Text: Text(dc, d, l, color); return;
                case Shape.Card: Card(dc, d, l, color); return;
            }
            Geometry path = k < 1 ? Begin(l, k) : l.Path;
            double w = d.LineWidth;
            if (d.Shape == Shape.Marker)
            {
                dc.DrawGeometry(null, Tint.Line(Palette.Fade(color, 0.38 * color.A / 255.0), w), path);
            }
            else
            {
                if (d.Shape == Shape.Box && k >= 1) dc.DrawGeometry(Tint.Of(color, 0.08), null, l.Path);
                Halo(dc, path, color, w);
                dc.DrawGeometry(null, Tint.Line(Palette.Fade(Colors.Black, 0.28 * color.A / 255.0), w + 2.5), path);
                dc.DrawGeometry(null, Tint.Line(color, w), path);
                if (d.Shape == Shape.Arrow && k > 0.8)
                {
                    dc.PushOpacity(Math.Min(1, (k - 0.8) / 0.2));
                    Head(dc, l, color, w);
                    dc.Pop();
                }
            }
            if (!l.Label.IsEmpty && k > 0.6)
            {
                dc.PushOpacity(Math.Min(1, (k - 0.6) / 0.4));
                Capsule(dc, l.Label, l.Words, color);
                dc.Pop();
            }
        }

        // Soft light around the ink: wide faint strokes under narrower ones.
        static void Halo(DrawingContext dc, Geometry path, Color color, double w)
        {
            double[] grow = { 17, 13.5, 10.5, 7.5, 5 }, alpha = { 0.035, 0.05, 0.075, 0.11, 0.15 };
            for (int i = 0; i < grow.Length; i++)
                dc.DrawGeometry(null, Tint.Line(Palette.Fade(color, alpha[i] * color.A / 255.0), w + grow[i]), path);
        }

        static void Head(DrawingContext dc, Laid l, Color color, double w)
        {
            double angle = Math.Atan2(l.Tip.Y - l.Before.Y, l.Tip.X - l.Before.X), size = 11 + w * 1.6, spread = Math.PI / 7;
            StreamGeometry g = new StreamGeometry();
            using (StreamGeometryContext c = g.Open())
            {
                c.BeginFigure(l.Tip, true, true);
                c.LineTo(new Point(l.Tip.X - Math.Cos(angle - spread) * size, l.Tip.Y - Math.Sin(angle - spread) * size), true, true);
                c.LineTo(new Point(l.Tip.X - Math.Cos(angle + spread) * size, l.Tip.Y - Math.Sin(angle + spread) * size), true, true);
            }
            g.Freeze();
            dc.DrawGeometry(null, Tint.Line(Palette.Fade(Colors.Black, 0.28 * color.A / 255.0), 2.5), g);
            dc.DrawGeometry(Tint.Of(color), null, g);
        }

        static void Capsule(DrawingContext dc, Rect r, FormattedText words, Color color)
        {
            Color fill, ink;
            Tint.Label(color, out fill, out ink);
            double round = Math.Min(11.5, r.Height / 2);
            Art.Shadow(dc, r, round, 1.3);
            dc.DrawRoundedRectangle(Tint.Of(fill), Tint.Line(Palette.Fade(Colors.White, 0.85), 1), r, round, round);
            TheMark(dc, new Point(r.X + 8 + Mark / 2, r.Y + r.Height / 2), ink, fill);
            dc.DrawText(words, new Point(Math.Round(r.X + 8 + MarkSpan + 2), Math.Round(r.Y + (r.Height - words.Height) / 2)));
        }

        /// <summary>
        /// The Freefall mark, a disc with an F. It starts every drawn word, so
        /// none passes for Windows' own or another app's.
        /// </summary>
        static void TheMark(DrawingContext dc, Point c, Color disc, Color letter)
        {
            dc.DrawEllipse(Tint.Of(disc), null, c, Mark / 2, Mark / 2);
            FormattedText f = Words.Set("F", 10, FontWeights.Bold, letter, 0, 1, 2);
            dc.DrawText(f, new Point(c.X - f.Width / 2 + 0.3, c.Y - f.Height / 2 - 0.2));
        }

        // Words straight on the app below: an edge all around keeps them readable on anything.
        static void Text(DrawingContext dc, Drawing d, Laid l, Color color)
        {
            Color edge = Tint.Luminance(color) > 0.18 ? Palette.Hex(0x15171C) : Colors.White;
            Color ink = Tint.Readable(color, edge), fill, letter;
            Tint.Label(color, out fill, out letter);
            Point at = new Point(l.Box.X + MarkSpan, l.Box.Y);
            Geometry g = l.Words.BuildGeometry(at);
            dc.DrawGeometry(null, Tint.Line(Palette.Fade(Colors.Black, 0.10), 8), g);
            dc.DrawGeometry(null, Tint.Line(Palette.Fade(edge, 0.94), 3.6), g);
            dc.DrawGeometry(Tint.Of(ink), null, g);
            dc.DrawEllipse(Tint.Of(edge, 0.94), null, new Point(l.Box.X + Mark / 2, l.Box.Y + l.Box.Height / 2), Mark / 2 + 1.8, Mark / 2 + 1.8);
            TheMark(dc, new Point(l.Box.X + Mark / 2, l.Box.Y + l.Box.Height / 2), fill, letter);
        }

        static void Step(DrawingContext dc, Drawing d, Laid l, double k, bool still)
        {
            Point c = new Point(l.Box.X + Badge / 2, l.Box.Y + Badge / 2);
            double pop = still ? 1 : k < 0.7 ? 0.6 + 0.48 * k / 0.7 : 1.08 - 0.08 * (k - 0.7) / 0.3; // a small pop
            double r = Badge / 2 * pop;
            Color fill, ink;
            Tint.Label(d.Color, out fill, out ink);
            Art.Shadow(dc, new Rect(c.X - r, c.Y - r, 2 * r, 2 * r), r, 1.3);
            dc.DrawEllipse(Tint.Of(fill), Tint.Line(Colors.White, 2), c, r, r);
            string number = d.Number.ToString();
            FormattedText n = Words.Set(number, (number.Length > 2 ? 10 : 13) * pop, FontWeights.Bold, ink, 0, 1, pop == 1 ? l.Home.Scale : 2);
            dc.DrawText(n, new Point(c.X - n.Width / 2, c.Y - n.Height / 2));
            if (!l.Label.IsEmpty && k > 0.5) Capsule(dc, l.Label, l.Words, d.Color);
        }

        static void Card(DrawingContext dc, Drawing d, Laid l, Color color)
        {
            Rect r = l.Card;
            // A thin dashed line to what it is about.
            Point from = EdgePoint(r, l.Tip);
            if ((from - l.Tip).Length > 12)
            {
                Pen dash = new Pen(Tint.Of(color, 0.8), 1.5);
                dash.DashStyle = new DashStyle(new double[] { 2.7, 2.7 }, 0);
                dash.DashCap = PenLineCap.Round;
                dash.Freeze();
                dc.DrawLine(dash, from, l.Tip);
                dc.DrawEllipse(Tint.Of(color), null, l.Tip, 3, 3);
            }
            Art.Shadow(dc, r, 10, 1);
            Art.Surface(dc, r, 10, 0.96);
            dc.DrawRoundedRectangle(Tint.Of(Tint.Solid(color)), null, new Rect(r.X + 4, r.Y + 8, 3, r.Height - 16), 1.5, 1.5);
            SpeechSign(dc, new Point(r.X + 14, r.Y + 13), Tint.Readable(color, Palette.Surface));
            FormattedText head = Words.Set("Freefall", 11, FontWeights.Normal, Palette.Ink2, 0, 1, l.Home.Scale);
            dc.DrawText(head, new Point(Math.Round(r.X + 30), Math.Round(r.Y + 11)));
            dc.DrawText(l.Words, new Point(Math.Round(r.X + 15), Math.Round(r.Y + 11 + CardHead)));
        }

        /// <summary>A small speech bubble, 12 wide, for the head of a card.</summary>
        public static void SpeechSign(DrawingContext dc, Point at, Color color)
        {
            dc.DrawRoundedRectangle(Tint.Of(color), null, new Rect(at.X, at.Y, 12, 9), 2.6, 2.6);
            StreamGeometry g = new StreamGeometry();
            using (StreamGeometryContext c = g.Open())
            {
                c.BeginFigure(new Point(at.X + 2.6, at.Y + 8), true, true);
                c.LineTo(new Point(at.X + 6.6, at.Y + 8), true, true);
                c.LineTo(new Point(at.X + 2.6, at.Y + 12), true, true);
            }
            g.Freeze();
            dc.DrawGeometry(Tint.Of(color), null, g);
        }

        // Where the way from `p` to the middle of `r` enters `r`.
        static Point EdgePoint(Rect r, Point p)
        {
            Point c = new Point(r.X + r.Width / 2, r.Y + r.Height / 2);
            Vector v = p - c;
            if (v.X == 0 && v.Y == 0) return c;
            double t = Math.Min(1, Math.Min(v.X == 0 ? 9 : r.Width / 2 / Math.Abs(v.X), v.Y == 0 ? 9 : r.Height / 2 / Math.Abs(v.Y)));
            return c + v * t;
        }

        public static void CloseButton(DrawingContext dc, Rect r, bool hot)
        {
            Point c = new Point(r.X + r.Width / 2, r.Y + r.Height / 2);
            Art.Shadow(dc, r, r.Width / 2, 1);
            dc.DrawEllipse(Tint.Of(Palette.Surface), Tint.Line(hot ? Palette.Ink2 : Palette.HairlineStrong, 1), c, r.Width / 2, r.Height / 2);
            Pen x = Tint.Line(Palette.Ink, 1.6);
            dc.DrawLine(x, new Point(c.X - 3.4, c.Y - 3.4), new Point(c.X + 3.4, c.Y + 3.4));
            dc.DrawLine(x, new Point(c.X + 3.4, c.Y - 3.4), new Point(c.X - 3.4, c.Y + 3.4));
        }

        // ---- clicks ----

        static double Band(Drawing d) { return Math.Max(12, d.LineWidth + 8); }

        // One 255th: nobody sees it, and Windows gives the click to the window.
        static readonly Color faint = Color.FromArgb(1, 0, 0, 0);

        /// <summary>
        /// Where a click on the drawing counts: its outline, words, badge, the
        /// whole card. The inside of a box stays the app's.
        /// </summary>
        public static void PaintHit(DrawingContext dc, Drawing d, Laid l)
        {
            Brush b = Tint.Of(faint);
            if (l.Path != null)
            {
                Pen p = new Pen(b, Band(d));
                p.StartLineCap = p.EndLineCap = PenLineCap.Round;
                p.LineJoin = PenLineJoin.Round;
                p.Freeze();
                dc.DrawGeometry(null, p, l.Path);
            }
            else dc.DrawRectangle(b, null, l.Box);
            if (!l.Label.IsEmpty) dc.DrawRoundedRectangle(b, null, l.Label, l.Label.Height / 2, l.Label.Height / 2);
        }

        public static bool Hit(Drawing d, Laid l, Point p)
        {
            if (!l.Label.IsEmpty && l.Label.Contains(p)) return true;
            if (l.Path == null) return l.Box.Contains(p);
            double near = Band(d) / 2 + 1;
            Rect all = l.Box;
            all.Inflate(near + 80, near + 80); // a curved arrow leaves its box
            if (!all.Contains(p)) return false;
            for (int i = 1; i < l.Line.Count; i++)
                if (Distance(p, l.Line[i - 1], l.Line[i]) <= near) return true;
            return false;
        }

        static double Distance(Point p, Point a, Point b)
        {
            Vector ab = b - a, ap = p - a;
            double whole = ab.LengthSquared;
            double t = whole == 0 ? 0 : Tint.Clamp((ap.X * ab.X + ap.Y * ab.Y) / whole);
            return (p - (a + ab * t)).Length;
        }
    }

    /// <summary>Drawings as separate pictures, so that one that moves or fades paints nothing but itself.</summary>
    sealed class Easel : FrameworkElement
    {
        sealed class Picture
        {
            public DrawingVisual Visual;
            public Laid Laid;
            public double Done = -1;
            public bool Seen;
        }

        readonly VisualCollection visuals;
        readonly Dictionary<Drawing, Picture> pictures = new Dictionary<Drawing, Picture>();
        readonly bool hits;
        DrawingVisual close;
        Rect closeAt;

        public Easel(bool hits)
        {
            this.hits = hits;
            visuals = new VisualCollection(this);
            Focusable = false;
            if (hits) Cursor = Cursors.Hand;
        }

        protected override int VisualChildrenCount { get { return visuals.Count; } }
        protected override Visual GetVisualChild(int index) { return visuals[index]; }

        /// <summary>Shows these drawings, in order, on `here`.</summary>
        public void Show(IList<Drawing> drawings, IDictionary<Drawing, Laid> laid, Display here, double now, bool still)
        {
            foreach (Picture old in pictures.Values) old.Seen = false;
            int at = 0;
            foreach (Drawing d in drawings)
            {
                Laid l;
                if (!laid.TryGetValue(d, out l) || now < d.Start || !l.Covers.IntersectsWith(here.Bounds)) continue;
                if (hits && !d.Solid(now)) continue;
                Picture p;
                if (!pictures.TryGetValue(d, out p))
                {
                    p = new Picture();
                    p.Visual = new DrawingVisual();
                    pictures[d] = p;
                    visuals.Insert(at, p.Visual);
                }
                else if (at >= visuals.Count || visuals[at] != p.Visual)
                {
                    visuals.Remove(p.Visual);
                    visuals.Insert(at, p.Visual);
                }
                p.Seen = true;
                at++;
                double done = hits ? 1 : d.Progress(now, still);
                if (p.Laid != l || p.Done != done)
                {
                    p.Laid = l;
                    p.Done = done;
                    using (DrawingContext dc = p.Visual.RenderOpen())
                    {
                        if (hits) Ink.PaintHit(dc, d, l);
                        else Ink.Paint(dc, d, l, done, still);
                    }
                    p.Visual.Transform = Place(l, here);
                }
                double alpha = hits ? 1 : Math.Round(d.Alpha(now), 2);
                if (p.Visual.Opacity != alpha) p.Visual.Opacity = alpha;
            }
            List<Drawing> gone = null;
            foreach (KeyValuePair<Drawing, Picture> pair in pictures)
                if (!pair.Value.Seen)
                {
                    if (gone == null) gone = new List<Drawing>();
                    gone.Add(pair.Key);
                }
            if (gone == null) return;
            foreach (Drawing d in gone)
            {
                visuals.Remove(pictures[d].Visual);
                pictures.Remove(d);
            }
        }

        // From the units of the drawing's own display to those of `here`.
        static Transform Place(Laid l, Display here)
        {
            if (l.Home.Same(here)) return Transform.Identity;
            double k = l.Home.Scale / here.Scale;
            MatrixTransform t = new MatrixTransform(k, 0, 0, k, (l.Home.Bounds.X - here.Bounds.X) / here.Scale, (l.Home.Bounds.Y - here.Bounds.Y) / here.Scale);
            t.Freeze();
            return t;
        }

        /// <summary>The close button of the drawing under the pointer; empty takes it away.</summary>
        public void ShowClose(Rect at, bool hot)
        {
            if (at.IsEmpty)
            {
                if (close != null) visuals.Remove(close);
                close = null;
                return;
            }
            if (close == null)
            {
                close = new DrawingVisual();
                visuals.Add(close);
            }
            else if (visuals[visuals.Count - 1] != close)
            {
                visuals.Remove(close);
                visuals.Add(close);
            }
            closeAt = at;
            using (DrawingContext dc = close.RenderOpen())
            {
                // A little larger than it looks, so it is easy to hit.
                dc.DrawEllipse(Tint.Of(Color.FromArgb(1, 0, 0, 0)), null, new Point(at.X + at.Width / 2, at.Y + at.Height / 2), at.Width / 2 + 4, at.Height / 2 + 4);
                Ink.CloseButton(dc, closeAt, hot);
            }
        }

        public void Empty()
        {
            visuals.Clear();
            pictures.Clear();
            close = null;
        }
    }
}

// Every drawing on the screen: what the engine sent, how long each stays, and
// the limits. No windows and no clock here (DrawBoard and DrawItem in
// DrawGeometry.swift). Anything that cannot be drawn is dropped, and any
// number of events leaves at most `Most` drawings and a few that fade.

using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.Windows;
using System.Windows.Media;

namespace Freefall.OnScreen
{
    enum Shape { Box, Ellipse, Circle, Line, Arrow, Stroke, Pen, Marker, Step, Label, Card, Text, Answer }

    sealed class Drawing
    {
        public const double Life = 6, FadeIn = 0.15, FadeOut = 0.8;

        /// <summary>The engine's number, for `erase` and `move`.</summary>
        public string Key;
        /// <summary>The model's name for it; null without one.</summary>
        public string Id;
        public Shape Shape;
        /// <summary>Global physical pixels. Circle: the centre, and the radius in W.</summary>
        public double X, Y, W, H;
        public List<Point> Points;
        public string Words = "";
        public int Number = 1;
        public Color? Own;
        /// <summary>0: as wide as the shape usually is.</summary>
        public double Width;
        /// <summary>Pixels a second the ink takes; 0: the usual.</summary>
        public double Speed;
        public bool Keep, Straight;
        /// <summary>The answer has a place of its own.</summary>
        public bool Placed;
        /// <summary>The answer is still being written: more of the same text follows.</summary>
        public bool Partial;

        public double Start, DrawTime = 0.45;
        /// <summary>When it starts to fade.</summary>
        public double Until = double.PositiveInfinity;
        /// <summary>Pushed out by a newer one: it fades fast and is not counted.</summary>
        public bool Leaving;

        public Color Color { get { return Own ?? Palette.Canopy; } }
        public bool Ink { get { return Shape == Shape.Pen || Shape == Shape.Marker; } }
        /// <summary>Drawn along its points, at an even pace.</summary>
        public bool Paced { get { return Ink || Shape == Shape.Stroke; } }

        public double LineWidth
        {
            get
            {
                if (Width > 0) return Width;
                if (Shape == Shape.Marker) return 16;
                return Shape == Shape.Arrow || Shape == Shape.Stroke || Shape == Shape.Pen ? 3.5 : 3;
            }
        }

        public void Begin(double at)
        {
            Start = at;
            Until = Keep || Shape == Shape.Answer ? double.PositiveInfinity : at + DrawTime + Life;
        }

        double Out { get { return Leaving ? 0.25 : FadeOut; } }

        public double Alpha(double now)
        {
            double a = Tint.Clamp((now - Start) / FadeIn);
            return double.IsInfinity(Until) ? a : a * Tint.Clamp((Until + Out - now) / Out);
        }

        /// <summary>How much of the shape is drawn, 0 to 1.</summary>
        public double Progress(double now, bool still)
        {
            if (still || DrawTime <= 0) return 1;
            double u = Tint.Clamp((now - Start) / DrawTime);
            return Paced ? u : 1 - Math.Pow(1 - u, 3);
        }

        public bool Gone(double now) { return now >= Until + Out; }

        /// <summary>A click on it counts: it can be seen and is not on its way out.</summary>
        public bool Solid(double now) { return !Leaving && now >= Start && Alpha(now) > 0.3; }

        public void Shift(double dx, double dy)
        {
            X += dx;
            Y += dy;
            if (Points == null) return;
            for (int i = 0; i < Points.Count; i++) Points[i] = new Point(Points[i].X + dx, Points[i].Y + dy);
        }

        /// <summary>The point that decides which display it belongs to.</summary>
        public Point Anchor
        {
            get
            {
                if (Shape == Shape.Box || Shape == Shape.Ellipse) return new Point(X + W / 2, Y + H / 2);
                if (Points != null && Points.Count > 0)
                {
                    if (Shape == Shape.Line || Shape == Shape.Arrow) return Points[Points.Count - 1];
                    return Points[Points.Count / 2];
                }
                return new Point(X, Y);
            }
        }

        // ---- reading an event ----

        const int MostPoints = 1024;

        /// <summary>A drawing from the `shape` of an event; null when it cannot be drawn.</summary>
        public static Drawing Read(IDictionary<string, object> m)
        {
            if (m == null) return null;
            string kind = (Field.Text(m, "kind") ?? "").Trim().ToLowerInvariant();
            Drawing d = new Drawing();
            switch (kind)
            {
                case "box": case "rect": case "rectangle": case "highlight": d.Shape = Shape.Box; break;
                case "ellipse": case "oval": d.Shape = Shape.Ellipse; break;
                case "circle": d.Shape = Shape.Circle; break;
                case "line": d.Shape = Shape.Line; break;
                case "arrow": d.Shape = Shape.Arrow; break;
                case "stroke": d.Shape = Shape.Stroke; break;
                case "pen": d.Shape = Shape.Pen; break;
                case "marker": d.Shape = Shape.Marker; break;
                case "step": d.Shape = Shape.Step; break;
                case "label": d.Shape = Shape.Label; break;
                case "card": d.Shape = Shape.Card; break;
                case "text": d.Shape = Shape.Text; break;
                case "answer": d.Shape = Shape.Answer; break;
                default: return null;
            }
            d.Key = Field.Text(m, "key");
            d.Id = Field.Text(m, "id");
            if (string.IsNullOrEmpty(d.Id)) d.Id = null;
            d.Keep = Field.Yes(m, "keep");
            d.Straight = Field.Yes(m, "straight");
            d.Partial = Field.Yes(m, "partial");
            d.Own = Field.Colour(m, "color");
            double n;
            if (Field.Number(m, "width", out n) && n > 0) d.Width = Math.Min(48, Math.Max(0.5, n));
            if (Field.Number(m, "speed", out n) && n > 0) d.Speed = Math.Min(20000, Math.Max(20, n));
            if (Field.Number(m, "n", out n)) d.Number = (int)Math.Min(999, Math.Max(0, n));
            bool x = Field.Number(m, "x", out d.X), y = Field.Number(m, "y", out d.Y);
            bool w = Field.Number(m, "w", out d.W), h = Field.Number(m, "h", out d.H);
            string label = Field.Text(m, "label"), text = Field.Text(m, "text");
            switch (d.Shape)
            {
                case Shape.Box:
                case Shape.Ellipse:
                    if (!x || !y || !w || !h || d.W <= 0 || d.H <= 0) return null;
                    break;
                case Shape.Circle:
                    if (!x || !y || !w || d.W <= 0) return null;
                    break;
                case Shape.Line:
                case Shape.Arrow:
                case Shape.Stroke:
                case Shape.Pen:
                case Shape.Marker:
                    d.Points = Field.Points(m, "points", MostPoints);
                    if (d.Points.Count < 2) return null;
                    bool same = true;
                    foreach (Point p in d.Points) if ((p - d.Points[0]).Length > 0.5) { same = false; break; }
                    if (same) return null;
                    d.X = d.Points[0].X;
                    d.Y = d.Points[0].Y;
                    break;
                case Shape.Answer:
                    d.Placed = x && y;
                    break;
                default:
                    if (!x || !y) return null;
                    break;
            }
            bool words = d.Shape == Shape.Label || d.Shape == Shape.Card || d.Shape == Shape.Text || d.Shape == Shape.Answer;
            string said = words ? (string.IsNullOrEmpty(text) ? label : text) : (string.IsNullOrEmpty(label) ? text : label);
            int most = d.Shape == Shape.Answer ? 6000 : d.Shape == Shape.Card ? 600 : 120; // the engine allows 4000, 600 and 120
            d.Words = OnScreen.Words.Clean(said, d.Shape == Shape.Card || d.Shape == Shape.Answer, most).Trim();
            if (words && d.Words.Length == 0) return null;
            return d;
        }
    }

    /// <summary>Reads that never throw: a value that is missing or of another type is no value.</summary>
    static class Field
    {
        static object Value(IDictionary<string, object> m, string key)
        {
            object v;
            return m != null && m.TryGetValue(key, out v) ? v : null;
        }

        public static IDictionary<string, object> Map(IDictionary<string, object> m, string key)
        {
            return Value(m, key) as IDictionary<string, object>;
        }

        /// <summary>A string, or a number written as one (keys are numbers); null for the rest.</summary>
        public static string Text(IDictionary<string, object> m, string key)
        {
            object v = Value(m, key);
            string s = v as string;
            if (s != null) return s;
            double n;
            return Number(v, out n) ? n.ToString("R", CultureInfo.InvariantCulture) : null;
        }

        public static bool Yes(IDictionary<string, object> m, string key)
        {
            object v = Value(m, key);
            return v is bool && (bool)v;
        }

        // Far enough for any wall of displays, near enough that nothing overflows.
        const double Far = 60000;

        public static bool Number(IDictionary<string, object> m, string key, out double n)
        {
            return Number(Value(m, key), out n) && n >= -Far && n <= Far;
        }

        static bool Number(object v, out double n)
        {
            n = 0;
            if (v is double) n = (double)v;
            else if (v is int) n = (int)v;
            else if (v is long) n = (long)v;
            else if (v is decimal) n = (double)(decimal)v;
            else if (v is float) n = (float)v;
            else return false;
            return !double.IsNaN(n) && !double.IsInfinity(n);
        }

        public static List<Point> Points(IDictionary<string, object> m, string key, int most)
        {
            List<Point> found = new List<Point>();
            IEnumerable all = Value(m, key) as IEnumerable;
            if (all == null || all is string) return found;
            foreach (object pair in all)
            {
                IEnumerable two = pair as IEnumerable;
                if (two == null || two is string || two is IDictionary) continue;
                double x = double.NaN, y = double.NaN, n;
                int at = 0;
                foreach (object o in two)
                {
                    if (!Number(o, out n) || Math.Abs(n) > Far) { at = 9; break; }
                    if (at == 0) x = n;
                    else if (at == 1) y = n;
                    if (++at > 1) break;
                }
                if (at != 2) continue;
                found.Add(new Point(x, y));
                if (found.Count >= most) break;
            }
            return found;
        }

        static readonly Dictionary<string, int> names = new Dictionary<string, int>
        {
            { "red", 0xFF3B30 }, { "orange", 0xFF9500 }, { "yellow", 0xFFCC00 }, { "green", 0x34C759 }, { "mint", 0x00C7BE },
            { "teal", 0x30B0C7 }, { "cyan", 0x32ADE6 }, { "blue", 0x007AFF }, { "indigo", 0x5856D6 }, { "purple", 0xAF52DE },
            { "pink", 0xFF2D55 }, { "brown", 0xA2845E }, { "gray", 0x8E8E93 }, { "white", 0xFFFFFF }, { "black", 0x000000 },
        };

        /// <summary>#RRGGBB, #RRGGBBAA or one of the model's colour names. Never fainter than a quarter.</summary>
        public static Color? Colour(IDictionary<string, object> m, string key)
        {
            string s = Value(m, key) as string;
            if (s == null) return null;
            s = s.Trim().ToLowerInvariant();
            int named;
            if (names.TryGetValue(s, out named)) return Palette.Hex(named);
            uint v;
            if (s.Length != 7 && s.Length != 9 || s[0] != '#'
                || !uint.TryParse(s.Substring(1), NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out v)) return null;
            if (s.Length == 7) return Palette.Hex((int)v);
            Color c = Palette.Hex((int)(v >> 8));
            c.A = (byte)Math.Max(0x40, v & 0xFF);
            return c;
        }
    }

    /// <summary>The drawings in the order they came, with the limits.</summary>
    sealed class Board
    {
        /// <summary>On the screen at once. The oldest one that is not kept goes first.</summary>
        public const int Most = 24;
        const int MostLeaving = 6;

        readonly List<Drawing> items = new List<Drawing>();

        public IList<Drawing> Items { get { return items; } }
        public int Count { get { return items.Count; } }

        public int Standing
        {
            get
            {
                int n = 0;
                foreach (Drawing d in items) if (!d.Leaving) n++;
                return n;
            }
        }

        /// <summary>Adds a drawing, or puts it in the place of one with the same id or key. False: no room, every one is kept.</summary>
        public bool Add(Drawing d, double now)
        {
            int at = items.FindIndex(delegate(Drawing o) { return !o.Leaving && Same(o, d); });
            if (at >= 0)
            {
                items[at] = d;
                // A name and a number could point at two different ones.
                items.RemoveAll(delegate(Drawing o) { return o != d && !o.Leaving && Same(o, d); });
                return true;
            }
            while (Standing >= Most)
            {
                Drawing old = items.Find(delegate(Drawing o) { return !o.Leaving && !o.Keep; });
                if (old == null) return false;
                old.Leaving = true;
                old.Until = Math.Min(old.Until, now);
            }
            items.Add(d);
            // In a storm only the last few are seen to go.
            int leaving = items.Count - Standing;
            for (int i = 0; i < items.Count && leaving > MostLeaving; )
            {
                if (!items[i].Leaving) { i++; continue; }
                items.RemoveAt(i);
                leaving--;
            }
            return true;
        }

        static bool Same(Drawing a, Drawing b)
        {
            return a.Id != null && a.Id == b.Id || a.Key != null && a.Key == b.Key;
        }

        public Drawing Find(string key)
        {
            return key == null ? null : items.Find(delegate(Drawing d) { return d.Key == key; });
        }

        public bool Remove(Drawing d) { return items.Remove(d); }

        /// <summary>Takes everything away. The names of what could be seen, and how many that were.</summary>
        public int Clear(List<string> names)
        {
            int n = 0;
            foreach (Drawing d in items)
            {
                if (d.Leaving) continue;
                n++;
                if (d.Id != null) names.Add(d.Id);
            }
            items.Clear();
            return n;
        }

        /// <summary>True when some are gone.</summary>
        public bool Step(double now)
        {
            return items.RemoveAll(delegate(Drawing d) { return d.Gone(now); }) > 0;
        }

        /// <summary>Seconds until the next change; infinity when all stand still.</summary>
        public double Next(double now, bool still)
        {
            double next = double.PositiveInfinity;
            foreach (Drawing d in items)
            {
                if (now < d.Start) next = Math.Min(next, d.Start - now);
                else if (now < d.Start + Drawing.FadeIn || !still && now < d.Start + d.DrawTime || now >= d.Until) return 0.04;
                else if (!double.IsInfinity(d.Until)) next = Math.Min(next, d.Until - now);
            }
            return Math.Max(0, next);
        }
    }
}

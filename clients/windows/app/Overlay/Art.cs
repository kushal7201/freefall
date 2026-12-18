// How Freefall looks on the screen: colours that stay readable, words, the
// Drop, the pill, the bubble. The numbers are the Mac app's (Theme.swift,
// BuddyViews.swift). Every method paints at one moment in time and keeps
// nothing, so the live windows and the test pictures show the same thing.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using System.Windows;
using System.Windows.Media;

namespace Freefall.OnScreen
{
    /// <summary>Colours as frozen brushes and pens, and contrast.</summary>
    static class Tint
    {
        /// <summary>Text reads from this contrast on (WCAG AA).</summary>
        public const double Enough = 4.5;

        static readonly Dictionary<Color, SolidColorBrush> brushes = new Dictionary<Color, SolidColorBrush>();

        public static SolidColorBrush Of(Color c)
        {
            SolidColorBrush b;
            if (brushes.TryGetValue(c, out b)) return b;
            if (brushes.Count > 400) brushes.Clear(); // a model can name any colour
            b = new SolidColorBrush(c);
            b.Freeze();
            brushes[c] = b;
            return b;
        }

        public static SolidColorBrush Of(Color c, double alpha) { return Of(Palette.Fade(c, Clamp(alpha) * c.A / 255.0)); }

        public static Pen Line(Color c, double width)
        {
            Pen p = new Pen(Of(c), width);
            p.StartLineCap = p.EndLineCap = PenLineCap.Round;
            p.LineJoin = PenLineJoin.Round;
            p.Freeze();
            return p;
        }

        public static double Clamp(double v) { return v >= 1 ? 1 : v > 0 ? v : 0; }

        public static Color Solid(Color c) { return Color.FromRgb(c.R, c.G, c.B); }

        public static Color Mix(Color a, Color b, double k)
        {
            return Color.FromRgb(Part(a.R, b.R, k), Part(a.G, b.G, k), Part(a.B, b.B, k));
        }

        static byte Part(byte a, byte b, double k) { return (byte)Math.Round(a + (b - a) * Clamp(k)); }

        public static double Luminance(Color c)
        {
            return 0.2126 * Channel(c.R) + 0.7152 * Channel(c.G) + 0.0722 * Channel(c.B);
        }

        static double Channel(byte v)
        {
            double c = v / 255.0;
            return c <= 0.03928 ? c / 12.92 : Math.Pow((c + 0.055) / 1.055, 2.4);
        }

        public static double Contrast(Color a, Color b)
        {
            double x = Luminance(a), y = Luminance(b);
            return (Math.Max(x, y) + 0.05) / (Math.Min(x, y) + 0.05);
        }

        /// <summary>`c` for text on `on`: the same hue, moved away from `on` until it reads.</summary>
        public static Color Readable(Color c, Color on)
        {
            Color from = Solid(c), away = Luminance(on) > 0.18 ? Colors.Black : Colors.White;
            for (int i = 0; i <= 25; i++)
            {
                Color tried = Mix(from, away, i / 25.0);
                if (Contrast(tried, on) >= Enough) return tried;
            }
            return away;
        }

        static readonly Color dark = Palette.Hex(0x15171C);

        /// <summary>
        /// A filled label in colour `c`: white words, the fill a little deeper when
        /// they would not read, or dark words on a light colour such as yellow.
        /// </summary>
        public static void Label(Color c, out Color fill, out Color words)
        {
            fill = Solid(c);
            words = Colors.White;
            if (Contrast(fill, words) >= Enough) return;
            if (Luminance(fill) > 0.35) words = dark;
            else fill = Readable(fill, words);
        }

        /// <summary>More edge for people who asked Windows for contrast.</summary>
        public static Color Edge
        {
            get { return SystemParameters.HighContrast ? Palette.Fade(Palette.Ink, 0.6) : Palette.Hairline; }
        }
    }

    static class Words
    {
        public static readonly FontFamily Ui = new FontFamily("Segoe UI, Segoe UI Symbol, Segoe UI Emoji");
        public static readonly FontFamily Mono = new FontFamily("Cascadia Mono, Consolas, Segoe UI Symbol, Segoe UI Emoji");

        /// <summary>
        /// Text ready to paint on a display of this scale. At 1 the letters sit on
        /// whole pixels; larger ones look better where they belong. `width` 0 and
        /// `lines` 0 mean no limit.
        /// </summary>
        public static FormattedText Set(string text, double size, FontWeight weight, Color color, double width, int lines, double scale)
        {
            FormattedText t = new FormattedText(text ?? "", CultureInfo.CurrentUICulture, FlowDirection.LeftToRight,
                new Typeface(Ui, FontStyles.Normal, weight, FontStretches.Normal), size, Tint.Of(color), null,
                scale == 1 ? TextFormattingMode.Display : TextFormattingMode.Ideal, scale);
            if (width > 0)
            {
                t.MaxTextWidth = width;
                t.Trimming = TextTrimming.CharacterEllipsis;
            }
            if (lines > 0) t.MaxLineCount = lines;
            return t;
        }

        /// <summary>The direction of the first letter that has one.</summary>
        public static FlowDirection Reading(string text)
        {
            if (text != null)
                for (int i = 0; i < text.Length && i < 200; i++)
                {
                    char c = text[i];
                    if (c >= '\u0590' && c <= '\u08FF' || c >= '\uFB1D' && c <= '\uFDFF' || c >= '\uFE70' && c <= '\uFEFC')
                        return FlowDirection.RightToLeft;
                    if (char.IsLetter(c)) break;
                }
            return FlowDirection.LeftToRight;
        }

        /// <summary>
        /// Text as it may be shown: no control characters, and none of the marks
        /// that turn the reading direction and can make one thing look like another.
        /// </summary>
        public static string Clean(string text, bool keepLines, int limit)
        {
            if (string.IsNullOrEmpty(text)) return "";
            bool cut = text.Length > limit;
            StringBuilder s = new StringBuilder(Math.Min(text.Length, limit) + 1);
            for (int i = 0; i < text.Length && s.Length < limit; i++)
            {
                char c = text[i];
                if (c == '\r')
                {
                    if (i + 1 < text.Length && text[i + 1] == '\n') continue;
                    c = '\n';
                }
                if (c == '\u2028' || c == '\u2029' || c == '\u0085') c = '\n';
                if (c == '\n') s.Append(keepLines ? '\n' : ' ');
                else if (c == '\t') s.Append(keepLines ? "    " : " ");
                else if (c < ' ' || c >= '\u007F' && c < '\u00A0') continue;
                else if (c >= '\u202A' && c <= '\u202E' || c >= '\u2066' && c <= '\u2069' || c == '\uFEFF' || c == '\uFFFE' || c == '\uFFFF') continue;
                else if (char.IsHighSurrogate(c))
                {
                    if (i + 1 < text.Length && char.IsLowSurrogate(text[i + 1])) s.Append(c).Append(text[++i]);
                }
                else if (!char.IsLowSurrogate(c)) s.Append(c);
            }
            if (cut) s.Append('\u2026');
            return keepLines ? s.ToString() : s.ToString().Trim();
        }

        /// <summary>One line of at most `limit` characters: whole words, then an ellipsis (CompanionNotice.fit).</summary>
        public static string Fit(string text, int limit)
        {
            string[] words = Clean(text, false, 4000).Split(new char[] { ' ' }, StringSplitOptions.RemoveEmptyEntries);
            string one = string.Join(" ", words);
            if (one.Length <= limit) return one;
            string kept = "";
            foreach (string word in words)
            {
                string next = kept.Length == 0 ? word : kept + " " + word;
                if (next.Length > limit - 1) break;
                kept = next;
            }
            if (kept.Length == 0) // one long word
            {
                int n = limit - 1;
                if (char.IsHighSurrogate(one[n - 1])) n--;
                kept = one.Substring(0, n);
            }
            return kept.TrimEnd(',', ';', ':', '-') + "\u2026";
        }

        public static int Count(string text)
        {
            return (text ?? "").Split(new char[] { ' ', '\n' }, StringSplitOptions.RemoveEmptyEntries).Length;
        }
    }

    enum Mood { Idle, Listening, Thinking, Working, Waiting, Paused, Error, Done }

    /// <summary>The Drop at one moment. Distances are from the centre of its body.</summary>
    struct DropLook
    {
        public Mood Mood, Was;
        /// <summary>How far the colour has changed from `Was`, 0 to 1.</summary>
        public double Turned;
        /// <summary>Degrees the body is turned: 0 has the tip up and to the left.</summary>
        public double Face;
        /// <summary>Degrees of lean in flight. The sign inside leans too, and is never upside down.</summary>
        public double Lean;
        public double Size, Alpha;
        /// <summary>Microphone level 0 to 1.</summary>
        public double Level;
        /// <summary>The light band's way across, 0 to 1; below 0 without one.</summary>
        public double Sweep;
        /// <summary>The green ring of `done`, 0 to 1; below 0 without one.</summary>
        public double Burst;
        /// <summary>The landing ring, 0 to 1 at `RippleAt`; below 0 without one.</summary>
        public double Ripple;
        public Point RippleAt;
        /// <summary>The pointer rests on it and a click would count.</summary>
        public bool Hot;
        /// <summary>No ring that grows, no band.</summary>
        public bool Still;
    }

    struct TrailDot
    {
        public Point At;
        public double Size, Alpha;
    }

    static class Art
    {
        /// <summary>Half the window the Drop is painted in: room for rings, glow, ripple and trail.</summary>
        public const double Reach = 100;

        // ---- the Drop ----

        static readonly Geometry drop = MakeDrop();

        // A circle (radius 9 around 16,16 in a box of 28) with its tangent point at 3,3.
        static Geometry MakeDrop()
        {
            StreamGeometry g = new StreamGeometry();
            using (StreamGeometryContext c = g.Open())
            {
                c.BeginFigure(new Point(3, 3), true, true);
                c.LineTo(new Point(18.43, 7.34), true, true);
                c.ArcTo(new Point(7.34, 18.43), new Size(9, 9), 0, true, SweepDirection.Clockwise, true, true);
            }
            g.Freeze();
            return g;
        }

        static Color[] Body(Mood m)
        {
            if (m == Mood.Waiting || m == Mood.Paused)
                return new Color[] { Tint.Mix(Palette.Hold, Colors.White, 0.12), Palette.Hold, Palette.HoldDeep };
            if (m == Mood.Error) return new Color[] { Tint.Mix(Palette.Cutaway, Colors.White, 0.12), Palette.Cutaway, Palette.Cutaway };
            return new Color[] { Palette.CanopyHi, Palette.Canopy, Palette.CanopyDeep };
        }

        static Brush Fill(Mood m)
        {
            Color[] c = Body(m);
            LinearGradientBrush b = new LinearGradientBrush();
            b.MappingMode = BrushMappingMode.Absolute;
            b.StartPoint = new Point(0, 0);
            b.EndPoint = new Point(28, 28);
            b.GradientStops.Add(new GradientStop(c[0], 0));
            b.GradientStops.Add(new GradientStop(c[1], 0.5));
            b.GradientStops.Add(new GradientStop(c[2], 1));
            b.Freeze();
            return b;
        }

        static Brush Glow(Color c, double alpha)
        {
            RadialGradientBrush b = new RadialGradientBrush();
            // Close to a Gaussian, so the light has no edge.
            foreach (double at in new double[] { 0, 0.2, 0.4, 0.55, 0.7, 0.85, 1 })
                b.GradientStops.Add(new GradientStop(Palette.Fade(c, at == 1 ? 0 : alpha * Math.Exp(-4.2 * at * at)), at));
            b.Freeze();
            return b;
        }

        /// <summary>The whole companion around `centre`, the centre of its body.</summary>
        public static void Drop(DrawingContext dc, Point centre, DropLook look, IList<TrailDot> trail)
        {
            if (trail != null)
                foreach (TrailDot d in trail)
                    dc.DrawEllipse(Tint.Of(Palette.Canopy, d.Alpha * look.Alpha), null, centre + (Vector)d.At, d.Size / 2, d.Size / 2);
            if (look.Ripple >= 0 && look.Ripple < 1)
            {
                double r = 13 * (0.4 + 1.2 * look.Ripple);
                dc.DrawEllipse(null, Tint.Line(Palette.Fade(Palette.Canopy, 0.7 * (1 - look.Ripple)), 2), centre + (Vector)look.RippleAt, r, r);
            }
            if (look.Alpha <= 0.004) return;
            bool faded = look.Alpha < 0.996;
            if (faded) dc.PushOpacity(look.Alpha);
            if (look.Mood == Mood.Listening) Rings(dc, centre, look);
            if (look.Burst >= 0 && look.Burst < 1)
            {
                double r = 11 * (0.6 + 1.6 * look.Burst);
                dc.DrawEllipse(null, Tint.Line(Palette.Fade(Palette.Landed, 0.5 * (1 - look.Burst)), 2), centre, r, r);
            }
            Color light = look.Mood == Mood.Waiting || look.Mood == Mood.Paused ? Palette.Hold : look.Mood == Mood.Error ? Palette.Cutaway : Palette.Canopy;
            bool busy = look.Mood == Mood.Working;
            double glow = look.Hot ? 34 : busy ? 34 : 26;
            dc.DrawEllipse(Glow(light, look.Hot ? 0.8 : busy ? 0.75 : 0.6), null, centre + new Vector(0, busy ? 5 : 4), glow, glow);

            dc.PushTransform(new TranslateTransform(centre.X, centre.Y));
            double size = look.Size * (look.Hot ? 1.1 : 1);
            if (size != 1) dc.PushTransform(new ScaleTransform(size, size));
            dc.PushTransform(new RotateTransform(look.Face + look.Lean));
            dc.PushTransform(new TranslateTransform(-16, -16));
            if (look.Turned < 1 && look.Was != look.Mood)
            {
                dc.DrawGeometry(Fill(look.Was), null, drop);
                dc.PushOpacity(Tint.Clamp(look.Turned));
                dc.DrawGeometry(Fill(look.Mood), null, drop);
                dc.Pop();
            }
            else dc.DrawGeometry(Fill(look.Mood), null, drop);
            if (look.Sweep >= 0) Band(dc, look.Sweep);
            dc.PushTransform(new RotateTransform(-45, 12.5, 12.5));
            dc.DrawEllipse(Tint.Of(Colors.White, 0.35), null, new Point(12.5, 12.5), 4.5, 3);
            dc.Pop();
            if (SystemParameters.HighContrast) dc.DrawGeometry(null, Tint.Line(Palette.Fade(Palette.Ink, 0.6), 2.6), drop);
            dc.DrawGeometry(null, Outline(), drop);
            dc.Pop();
            dc.Pop();
            if (look.Lean != 0) dc.PushTransform(new RotateTransform(look.Lean));
            double k = look.Was == look.Mood ? 1 : Tint.Clamp(look.Turned);
            Sign(dc, look.Mood, k);
            if (look.Lean != 0) dc.Pop();
            if (size != 1) dc.Pop();
            dc.Pop();
            if (faded) dc.Pop();
        }

        static Pen Outline()
        {
            Pen p = new Pen(Tint.Of(Colors.White, 0.95), 1.6);
            p.LineJoin = PenLineJoin.Miter;
            p.MiterLimit = 4;
            p.Freeze();
            return p;
        }

        static void Rings(DrawingContext dc, Point centre, DropLook look)
        {
            double level = Tint.Clamp(look.Level);
            if (look.Still)
            {
                dc.DrawEllipse(null, Tint.Line(Palette.Fade(Palette.Canopy, 0.25 + level * 0.5), 2), centre, 14.3, 14.3);
                return;
            }
            double inner = 11 * (1 + level * 0.9), outer = 11 * (1.3 + level * 1.3);
            dc.DrawEllipse(null, Tint.Line(Palette.Fade(Palette.Canopy, 0.24), 2.8), centre, outer, outer);
            dc.DrawEllipse(null, Tint.Line(Palette.Fade(Palette.Canopy, 0.58), 2.8), centre, inner, inner);
        }

        // A light band crosses the body every 1.1 s while it thinks.
        static void Band(DrawingContext dc, double way)
        {
            dc.PushClip(drop);
            dc.PushTransform(new TranslateTransform(-24 + 48 * way, 0));
            dc.PushTransform(new RotateTransform(25, 14, 14));
            LinearGradientBrush b = new LinearGradientBrush();
            b.StartPoint = new Point(0, 0);
            b.EndPoint = new Point(1, 0);
            b.GradientStops.Add(new GradientStop(Palette.Fade(Colors.White, 0), 0));
            b.GradientStops.Add(new GradientStop(Palette.Fade(Colors.White, 0.8), 0.34));
            b.GradientStops.Add(new GradientStop(Palette.Fade(Palette.Sky, 0.5), 0.67));
            b.GradientStops.Add(new GradientStop(Palette.Fade(Palette.Sky, 0), 1));
            b.Freeze();
            dc.DrawRectangle(b, null, new Rect(7, -10, 14, 48));
            dc.Pop();
            dc.Pop();
            dc.Pop();
        }

        // Bars, "!" or a check, upright, around 0,0.
        static void Sign(DrawingContext dc, Mood mood, double k)
        {
            if (mood != Mood.Waiting && mood != Mood.Paused && mood != Mood.Error && mood != Mood.Done) return;
            if (k < 1)
            {
                dc.PushOpacity(k);
                dc.PushTransform(new ScaleTransform(0.4 + 0.6 * k, 0.4 + 0.6 * k));
            }
            Brush white = Brushes.White;
            if (mood == Mood.Error)
            {
                dc.DrawRoundedRectangle(white, null, new Rect(-1.05, -4.6, 2.1, 5.6), 1, 1);
                dc.DrawEllipse(white, null, new Point(0, 3.4), 1.25, 1.25);
            }
            else if (mood == Mood.Done)
            {
                Pen p = Tint.Line(Colors.White, 2);
                dc.DrawLine(p, new Point(-3.4, 0.3), new Point(-1.0, 2.8));
                dc.DrawLine(p, new Point(-1.0, 2.8), new Point(3.5, -2.6));
            }
            else
            {
                dc.DrawRoundedRectangle(white, null, new Rect(-3.3, -3.5, 2.2, 7), 0.8, 0.8);
                dc.DrawRoundedRectangle(white, null, new Rect(1.1, -3.5, 2.2, 7), 0.8, 0.8);
            }
            if (k < 1)
            {
                dc.Pop();
                dc.Pop();
            }
        }

        // ---- surfaces ----

        // The layers of a shadow from the outside in: together they fall off like a blur.
        static readonly double[] layers = MakeLayers();

        static double[] MakeLayers()
        {
            double[] part = new double[14];
            double sum = 0;
            for (int i = 0; i < part.Length; i++) sum += part[i] = Math.Exp(-Math.Pow((i - 7.5) / 4.2, 2));
            for (int i = 0; i < part.Length; i++) part[i] /= sum;
            return part;
        }

        /// <summary>A soft shadow under a rounded rectangle, without an effect to compute on every repaint.</summary>
        public static void Shadow(DrawingContext dc, Rect r, double radius, double strength)
        {
            for (int i = 0; i < layers.Length; i++)
            {
                double grow = 10.5 - i * 1.15;
                Rect at = new Rect(r.X - grow, r.Y - grow + 5, Math.Max(0, r.Width + 2 * grow), Math.Max(0, r.Height + 2 * grow));
                double round = Math.Min(Math.Max(0, radius + grow), Math.Min(at.Width, at.Height) / 2);
                dc.DrawRoundedRectangle(Tint.Of(Colors.Black, strength * 0.20 * layers[i]), null, at, round, round);
            }
            Rect close = r;
            close.Inflate(0.7, 0.7);
            close.Offset(0, 0.8);
            dc.DrawRoundedRectangle(Tint.Of(Colors.Black, strength * 0.07), null, close, radius + 0.7, radius + 0.7);
        }

        /// <summary>How far a shadow reaches past its rectangle.</summary>
        public const double ShadowReach = 16;

        /// <summary>A panel's face: the surface colour and a hairline just inside its edge.</summary>
        public static void Surface(DrawingContext dc, Rect r, double radius, double alpha)
        {
            dc.DrawRoundedRectangle(Tint.Of(Palette.Surface, alpha), null, r, radius, radius);
            Rect edge = r;
            edge.Inflate(-0.5, -0.5);
            dc.DrawRoundedRectangle(null, Tint.Line(Tint.Edge, 1), edge, Math.Max(0, radius - 0.5), Math.Max(0, radius - 0.5));
        }

        // ---- the pill ----

        public static Color Dot(Mood m)
        {
            if (m == Mood.Waiting || m == Mood.Paused) return Palette.Hold;
            if (m == Mood.Error) return Palette.Cutaway;
            if (m == Mood.Done) return Palette.Landed;
            return Palette.Canopy;
        }

        public const double PillText = 280;

        /// <summary>How large a pill with these words is. One line is 26 high.</summary>
        public static Size PillSize(FormattedText words, bool stop)
        {
            double wide = Math.Ceiling(words.WidthIncludingTrailingWhitespace);
            bool one = words.Height < 24;
            return new Size(10 + 6 + 7 + wide + (stop ? 7 + 18 + 4 : 12), one ? 26 : Math.Ceiling(words.Height) + 10);
        }

        public static FormattedText PillWords(string text, double scale)
        {
            return Words.Set(text, 12, FontWeights.SemiBold, Palette.Ink, PillText, 2, scale);
        }

        /// <summary>The stop button inside a pill at `r`.</summary>
        public static Rect StopAt(Rect r) { return new Rect(r.Right - 4 - 18, r.Y + (r.Height - 18) / 2, 18, 18); }

        /// <summary>What of a pill stands still. Its dot and the light over its words are PillLive.</summary>
        public static void Pill(DrawingContext dc, Rect r, FormattedText words, bool stop)
        {
            double round = Math.Min(13, r.Height / 2);
            Shadow(dc, r, round, 1);
            Surface(dc, r, round, 1);
            dc.DrawText(words, WordsAt(r, words));
            if (stop) Stop(dc, StopAt(r), false);
        }

        static Point WordsAt(Rect r, FormattedText words) { return Snap(new Point(r.X + 23, r.Y + (r.Height - words.Height) / 2 - 0.5)); }

        public static void PillLive(DrawingContext dc, Rect r, FormattedText words, Mood mood, double dot, double sweep)
        {
            dc.DrawEllipse(Tint.Of(Dot(mood), dot), null, new Point(r.X + 13, r.Y + r.Height / 2), 3, 3);
            Point at = WordsAt(r, words);
            if (sweep >= 0)
            {
                // The same words in blue, seen through a band that moves with the one on the Drop.
                double wide = Math.Max(1, words.WidthIncludingTrailingWhitespace);
                LinearGradientBrush b = new LinearGradientBrush();
                b.MappingMode = BrushMappingMode.Absolute;
                double middle = at.X + wide * (sweep * 1.5 - 0.25);
                b.StartPoint = new Point(middle - wide * 0.25 - 6, 0);
                b.EndPoint = new Point(middle + wide * 0.25 + 6, 0);
                Color sky = Tint.Readable(Palette.Sky, Palette.Surface);
                b.GradientStops.Add(new GradientStop(Palette.Fade(sky, 0), 0));
                b.GradientStops.Add(new GradientStop(sky, 0.5));
                b.GradientStops.Add(new GradientStop(Palette.Fade(sky, 0), 1));
                b.Freeze();
                dc.PushClip(new RectangleGeometry(new Rect(at.X - 1, r.Y, wide + 2, r.Height)));
                words.SetForegroundBrush(b);
                dc.DrawText(words, at);
                words.SetForegroundBrush(Tint.Of(Palette.Ink));
                dc.Pop();
            }
        }

        public static void Stop(DrawingContext dc, Rect r, bool hot)
        {
            Point c = new Point(r.X + r.Width / 2, r.Y + r.Height / 2);
            dc.DrawEllipse(Tint.Of(Palette.Ink, hot ? 0.24 : 0.12), null, c, r.Width / 2, r.Height / 2);
            dc.DrawRoundedRectangle(Tint.Of(Palette.Ink), null, new Rect(c.X - 3.5, c.Y - 3.5, 7, 7), 1.5, 1.5);
        }

        static Point Snap(Point p) { return new Point(Math.Round(p.X), Math.Round(p.Y)); }

        // ---- the bubble ----

        public const double BubbleText = 216, Tail = 8;

        public static FormattedText BubbleWords(string text, double scale)
        {
            return Words.Set(text, 13.5, FontWeights.Normal, Palette.Ink, BubbleText, 4, scale);
        }

        /// <summary>The bubble without its tail.</summary>
        public static Size BubbleSize(FormattedText words)
        {
            return new Size(Math.Ceiling(words.WidthIncludingTrailingWhitespace) + 24, Math.Ceiling(words.Height) + 17);
        }

        /// <summary>
        /// A bubble at `r` whose tail points at the Drop: to the left of it when
        /// `tailLeft`, at height `tailY`. Words after the first `shown` are kept
        /// blank, so lines do not jump while it types.
        /// </summary>
        public static void Bubble(DrawingContext dc, Rect r, FormattedText words, int length, int shown, bool tailLeft, double tailY)
        {
            double round = Math.Min(14, r.Height / 2);
            double y = Math.Min(Math.Max(tailY, r.Y + round + 1), r.Bottom - round - 1);
            if (r.Height < 2 * round + 12) y = Math.Min(Math.Max(tailY, r.Y + 6), r.Bottom - 6);
            Shadow(dc, r, round, 1);
            double edge = tailLeft ? r.X : r.Right, way = tailLeft ? -1 : 1;
            StreamGeometry tail = new StreamGeometry();
            using (StreamGeometryContext c = tail.Open())
            {
                c.BeginFigure(new Point(edge - way * 3, y - 5.5), true, true);
                c.LineTo(new Point(edge, y - 5.5), true, true);
                c.QuadraticBezierTo(new Point(edge + way * 2, y - 1), new Point(edge + way * Tail, y), true, true);
                c.QuadraticBezierTo(new Point(edge + way * 2, y + 1), new Point(edge, y + 5.5), true, true);
                c.LineTo(new Point(edge - way * 3, y + 5.5), true, true);
            }
            Rect body = r;
            body.Inflate(-0.5, -0.5);
            Geometry all = Geometry.Combine(new RectangleGeometry(body, round, round), tail, GeometryCombineMode.Union, null);
            all.Freeze();
            dc.DrawGeometry(Tint.Of(Palette.Surface), Tint.Line(Tint.Edge, 1), all);
            if (shown < length)
            {
                words.SetForegroundBrush(Brushes.Transparent, shown, length - shown);
                if (shown > 0) words.SetForegroundBrush(Tint.Of(Palette.Ink), 0, shown);
            }
            else if (length > 0) words.SetForegroundBrush(Tint.Of(Palette.Ink), 0, length);
            dc.DrawText(words, Snap(new Point(r.X + 12, r.Y + 8)));
        }
    }
}

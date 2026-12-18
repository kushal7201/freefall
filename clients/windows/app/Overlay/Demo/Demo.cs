// The on-screen layer without the app and without an engine.
//
//   Demo --shots DIR      pictures of every state, question and drawing, rendered off-screen
//   Demo --selftest       drives the layer with a fake clock; exits 1 on a failure
//   Demo --idle SECONDS   processor time and memory of the companion, in windows off every display
//   Demo --screen SECONDS the real thing on the real screen: only when somebody wants to see it
//
// build.ps1 compiles this with ../*.cs and ../../Contract.cs. The app's own
// build takes only those, never this folder.

using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Freefall.OnScreen;

[assembly: System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.8")]

namespace Freefall.Demo
{
    static class Program
    {
        [DllImport("user32.dll")]
        static extern bool SetProcessDpiAwarenessContext(IntPtr context);

        [STAThread]
        static int Main(string[] args)
        {
            try { SetProcessDpiAwarenessContext(new IntPtr(-4)); } // as the app's manifest says
            catch (EntryPointNotFoundException) { }
            string what = args.Length > 0 ? args[0] : "";
            string value = args.Length > 1 ? args[1] : "";
            if (what == "--shots" && value.Length > 0) return Shots.All(value);
            if (what == "--selftest") return Tests.All();
            if (what == "--idle") return Measure.Idle(Seconds(value, 20));
            if (what == "--screen") return Measure.Screen(Seconds(value, 20));
            Console.WriteLine("Demo --shots DIR | --selftest | --idle SECONDS | --screen SECONDS");
            return 2;
        }

        static double Seconds(string s, double otherwise)
        {
            double v;
            return double.TryParse(s, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out v) && v > 0 ? v : otherwise;
        }
    }

    /// <summary>A layer with a clock, a pointer and displays that the test moves by hand.</summary>
    sealed class Fake : IDisposable
    {
        public double Time = 100;
        public Point Pointer = new Point(200, 200);
        public List<Display> Displays = new List<Display>();
        public InputFacts Input = InputFacts.User;
        public readonly Overlay Overlay;
        public readonly List<string> Heard = new List<string>();

        public Fake(double width, double height, double scale) : this(new Rect(0, 0, width, height), scale) { }

        public Fake(Rect display, double scale)
        {
            Displays.Add(Screen(display, scale));
            Env e = new Env();
            e.Now = delegate { return Time; };
            e.Cursor = delegate { return Pointer; };
            e.Displays = delegate { return new List<Display>(Displays); };
            e.Input = delegate { return Input; };
            e.Post = delegate(Action a) { a(); };
            Overlay = new Overlay(e);
            Overlay.Answered += delegate(string id, bool yes) { Heard.Add("answer " + id + " " + (yes ? "yes" : "no")); };
            Overlay.StopClicked += delegate { Heard.Add("stop"); };
            Overlay.Clicked += delegate { Heard.Add("click"); };
            Overlay.DrawEvent += delegate(string kind, string[] ids) { Heard.Add(kind + " [" + string.Join(",", ids) + "]"); };
        }

        public static Display Screen(Rect bounds, double scale)
        {
            Display d = new Display();
            d.Bounds = bounds;
            d.Work = new Rect(bounds.X, bounds.Y, bounds.Width, bounds.Height - 40 * scale);
            d.Scale = scale;
            return d;
        }

        public Stage Stage { get { return Overlay.Stage; } }

        /// <summary>Lets time pass, a step at each frame. The last answer of Step.</summary>
        public double Run(double seconds)
        {
            double next = Stage.Step();
            for (double end = Time + seconds; Time < end - 1e-9; )
            {
                Time = Math.Min(end, Time + 1 / 60.0);
                next = Stage.Step();
            }
            return next;
        }

        /// <summary>Lets time pass as the timer would: a step only when one was asked for. How many there were.</summary>
        public int Sleep(double seconds)
        {
            int steps = 0;
            double end = Time + seconds;
            while (true)
            {
                double next = Math.Max(0.010, Stage.Step());
                steps++;
                if (Time + next >= end) { Time = end; return steps; }
                Time += next;
            }
        }

        public void Draw(params object[] shape)
        {
            Dictionary<string, object> ev = new Dictionary<string, object>();
            ev["ev"] = "draw";
            ev["op"] = "add";
            ev["shape"] = Map(shape);
            Overlay.Draw(ev);
        }

        public void Order(string op, params object[] pairs)
        {
            Dictionary<string, object> ev = Map(pairs);
            ev["op"] = op;
            Overlay.Draw(ev);
        }

        public static Dictionary<string, object> Map(params object[] pairs)
        {
            Dictionary<string, object> m = new Dictionary<string, object>();
            for (int i = 0; i + 1 < pairs.Length; i += 2) m[(string)pairs[i]] = pairs[i + 1];
            return m;
        }

        /// <summary>Points as JSON gives them: arrays of arrays of numbers.</summary>
        public static object[] Points(params double[] xy)
        {
            object[] all = new object[xy.Length / 2];
            for (int i = 0; i < all.Length; i++) all[i] = new object[] { (int)xy[2 * i], (decimal)xy[2 * i + 1] };
            return all;
        }

        /// <summary>Everything that is shown, over `back`.</summary>
        public RenderTargetBitmap Picture(Action<DrawingContext> back)
        {
            Rect all = Displays[0].Bounds;
            foreach (Display d in Displays) all.Union(d.Bounds);
            DrawingVisual v = new DrawingVisual();
            using (DrawingContext dc = v.RenderOpen())
            {
                if (back != null) back(dc);
                foreach (Pane p in Stage.ShownPanes())
                {
                    Rect r = p.Bounds;
                    r.Offset(-all.X, -all.Y);
                    dc.DrawImage(p.Picture(), r);
                }
            }
            RenderTargetBitmap b = new RenderTargetBitmap((int)all.Width, (int)all.Height, 96, 96, PixelFormats.Pbgra32);
            b.Render(v);
            return b;
        }

        /// <summary>The colour of one pixel of a window, at a global place. Alpha 0: a click passes.</summary>
        public Color Pixel(Pane p, Point at)
        {
            BitmapSource b = p.Picture();
            int x = (int)(at.X - p.Bounds.X), y = (int)(at.Y - p.Bounds.Y);
            if (x < 0 || y < 0 || x >= b.PixelWidth || y >= b.PixelHeight) return Colors.Transparent;
            byte[] px = new byte[4];
            b.CopyPixels(new Int32Rect(x, y, 1, 1), px, 4, 0);
            return Color.FromArgb(px[3], px[2], px[1], px[0]);
        }

        public void Dispose() { Overlay.Dispose(); }
    }

    /// <summary>Pictures for people to look at.</summary>
    static class Shots
    {
        static string folder;
        static int count;

        public static int All(string to)
        {
            folder = Directory.CreateDirectory(to).FullName;
            foreach (bool dark in new bool[] { true, false })
            {
                Palette.Dark = dark;
                string theme = dark ? "-dark" : "-light";
                States("states" + theme, 2);
                if (dark) States("states-dark-100", 1);
                FlightShot("flight" + theme);
                Confirms("confirm" + theme);
                Drawings("drawings" + theme);
                Labels("labels" + theme);
                Answers("answer" + theme);
                Edges("edges" + theme);
                Bubbles("bubbles" + theme);
            }
            Console.WriteLine(count + " pictures in " + folder);
            return 0;
        }

        static void Save(string name, BitmapSource picture)
        {
            PngBitmapEncoder png = new PngBitmapEncoder();
            png.Frames.Add(BitmapFrame.Create(picture));
            using (FileStream f = File.Create(Path.Combine(folder, name + ".png"))) png.Save(f);
            count++;
        }

        static Brush Wallpaper()
        {
            LinearGradientBrush b = Palette.Dark
                ? new LinearGradientBrush(Palette.Hex(0x1B2033), Palette.Hex(0x0E1222), 60)
                : new LinearGradientBrush(Palette.Hex(0xCBDCF2), Palette.Hex(0xF7D8C2), 60);
            b.Freeze();
            return b;
        }

        static void Back(DrawingContext dc, double w, double h) { dc.DrawRectangle(Wallpaper(), null, new Rect(0, 0, w, h)); }

        static void Say(DrawingContext dc, string s, double size, Color c, double x, double y, bool strong)
        {
            dc.DrawText(Words.Set(s, size, strong ? FontWeights.SemiBold : FontWeights.Normal, c, 0, 0, 1), new Point(x, y));
        }

        // An app window to draw on: a search field, a button, results, Send.
        static void App(DrawingContext dc, Rect r, double s)
        {
            Color face = Palette.Dark ? Palette.Hex(0x262A33) : Colors.White, ink = Palette.Dark ? Palette.Hex(0xE6E8EE) : Palette.Hex(0x22252C);
            dc.DrawRectangle(Tint.Of(face), Tint.Line(Palette.HairlineStrong, 1), r);
            dc.DrawRectangle(Tint.Of(Palette.Dark ? Palette.Hex(0x30343F) : Palette.Hex(0xEEF0F4)), null, new Rect(r.X, r.Y, r.Width, 30 * s));
            Say(dc, "Directory", 12 * s, ink, r.X + 12 * s, r.Y + 7 * s, false);
            dc.DrawRectangle(null, Tint.Line(Palette.Ink3, 1), new Rect(r.X + 20 * s, r.Y + 58 * s, 300 * s, 26 * s));
            Say(dc, "invoice", 13 * s, ink, r.X + 28 * s, r.Y + 62 * s, false);
            dc.DrawRectangle(Tint.Of(Palette.Fade(Palette.Ink, 0.12)), null, new Rect(r.X + 330 * s, r.Y + 58 * s, 72 * s, 26 * s));
            Say(dc, "Search", 13 * s, ink, r.X + 345 * s, r.Y + 62 * s, false);
            Say(dc, "3 results", 12 * s, ink, r.X + 20 * s, r.Y + 98 * s, false);
            for (int i = 1; i <= 3; i++) Say(dc, "Invoice result " + i, 13 * s, ink, r.X + 20 * s, r.Y + (96 + 30 * i) * s, false);
            dc.DrawRectangle(Tint.Of(Palette.Fade(Palette.Ink, 0.12)), null, new Rect(r.X + 20 * s, r.Y + 260 * s, 58 * s, 26 * s));
            Say(dc, "Send", 13 * s, ink, r.X + 34 * s, r.Y + 264 * s, false);
        }

        static void States(string name, double s)
        {
            string[] states = { "idle", "listening", "thinking", "working", "waiting", "paused", "error", "done" };
            string[] notes = { "Follows your pointer", "Rings follow your voice", "A light shimmer", "Flies, leaves a trail", "Asks first", "Amber and still", "One shake, plain words", "Landed" };
            double w = 250, h = 190;
            DrawingVisual v = new DrawingVisual();
            using (DrawingContext dc = v.RenderOpen())
            {
                dc.DrawRectangle(Tint.Of(Palette.Dark ? Palette.Hex(0x15171C) : Palette.Hex(0xE9ECF1)), null, new Rect(0, 0, 4 * w * s, 2 * h * s));
                for (int i = 0; i < states.Length; i++)
                {
                    using (Fake f = new Fake(w * s, (h - 40) * s + 40 * s, s))
                    {
                        f.Pointer = new Point((w / 2 - 37) * s, 30 * s);
                        f.Run(0.5);
                        f.Overlay.Activity(states[i], states[i] == "error" ? "Can't find Search" : states[i] == "working" ? "Typing in Search" : "");
                        f.Overlay.Level(0.55);
                        f.Run(states[i] == "done" ? 0.3 : states[i] == "thinking" ? 0.72 : 1);
                        if (states[i] == "done") f.Run(0.02);
                        Point at = new Point(i % 4 * w * s, i / 4 * h * s);
                        dc.PushTransform(new TranslateTransform(at.X, at.Y));
                        dc.DrawImage(f.Picture(null), new Rect(0, 0, w * s, h * s));
                        Say(dc, char.ToUpper(states[i][0]) + states[i].Substring(1), 13 * s, Palette.Ink, 14 * s, (h - 44) * s, true);
                        Say(dc, notes[i], 12 * s, Palette.Ink2, 14 * s, (h - 25) * s, false);
                        dc.Pop();
                    }
                }
            }
            RenderTargetBitmap b = new RenderTargetBitmap((int)(4 * w * s), (int)(2 * h * s), 96, 96, PixelFormats.Pbgra32);
            b.Render(v);
            Save(name, b);
        }

        // One flight at several moments, in one picture.
        static void FlightShot(string name)
        {
            const double s = 2;
            const int w = 620, h = 330;
            DrawingVisual v = new DrawingVisual();
            using (DrawingContext dc = v.RenderOpen())
            {
                dc.PushTransform(new ScaleTransform(1, 1));
                Back(dc, w * s, h * s);
                App(dc, new Rect(90 * s, 20 * s, 430 * s, 300 * s), s);
                foreach (double at in new double[] { 0.14, 0.34, 0.5, 0.64, 0.8, 1.12 })
                    using (Fake f = new Fake(w * s, h * s, s))
                    {
                        f.Pointer = new Point(30 * s, 220 * s);
                        f.Overlay.Activity("working", "Pressing Search");
                        f.Run(0.5);
                        f.Overlay.Fly(456 * s, 92 * s, "Search", "act");
                        double time = 0.604; // what Flight gives this distance
                        f.Run(at * time);
                        foreach (Pane p in f.Stage.ShownPanes())
                            if (at > 1 || p.Bounds.Width == 2 * Art.Reach * s) dc.DrawImage(p.Picture(), p.Bounds);
                    }
                dc.Pop();
            }
            RenderTargetBitmap b = new RenderTargetBitmap((int)(w * s), (int)(h * s), 96, 96, PixelFormats.Pbgra32);
            b.Render(v);
            Save(name, b);
        }

        static void Confirms(string name)
        {
            const double s = 2;
            using (Fake f = new Fake(720 * s, 380 * s, s))
            {
                f.Pointer = new Point(40 * s, 300 * s);
                f.Run(0.5);
                f.Overlay.Fly(456 * s, 92 * s, "Search", "preview");
                f.Run(1.5);
                f.Overlay.Confirm("a", "Press Search in Directory?", "", 30);
                f.Run(6.3);
                Save(name, f.Picture(delegate(DrawingContext dc) { Back(dc, 720 * s, 380 * s); App(dc, new Rect(90 * s, 20 * s, 430 * s, 300 * s), s); }));

                // With a detail, the pointer on Allow.
                f.Overlay.Confirm("b", "Send the message to everyone in Finance?", "Mail, Send button. 12 people get \"Invoice 4021\".", 15);
                f.Run(1);
                Pane ask = f.Stage.AskPane;
                Rect allow = f.Stage.AskView.AllowAt;
                ask.Mouse(Touch.Move, new Point(allow.X + allow.Width / 2, allow.Y + allow.Height / 2), InputFacts.User);
                f.Run(3);
                Save(name + "-detail", f.Picture(delegate(DrawingContext dc) { Back(dc, 720 * s, 380 * s); App(dc, new Rect(90 * s, 20 * s, 430 * s, 300 * s), s); }));

                // A program clicked Allow: the pill says what counts.
                f.Overlay.Confirm("c", "Delete 3 files?", "", 15);
                f.Run(1);
                allow = f.Stage.AskView.AllowAt;
                InputFacts program = new InputFacts();
                f.Stage.AskPane.Mouse(Touch.Down, new Point(allow.X + 5, allow.Y + 5), program);
                f.Run(0.2);
                Save(name + "-hint", f.Picture(delegate(DrawingContext dc) { Back(dc, 720 * s, 380 * s); }));
            }
            // Without the companion, at the bottom.
            using (Fake f = new Fake(720, 380, 1))
            {
                OverlaySettings o = new OverlaySettings();
                o.ShowBuddy = false;
                f.Overlay.Apply(o);
                f.Overlay.Confirm("d", "Press Pay now in the shop window? This buys one ticket for 24.50 EUR with the card that is saved there.", "Chrome, Pay now", 60);
                f.Run(1.2);
                Save(name + "-alone-100", f.Picture(delegate(DrawingContext dc) { Back(dc, 720, 380); }));
            }
        }

        static void Drawings(string name)
        {
            const double s = 2;
            Rect app = new Rect(250 * s, 60 * s, 430 * s, 300 * s);
            Func<double, double> X = delegate(double x) { return app.X + x * s; }, Y = delegate(double y) { return app.Y + y * s; };
            Action<DrawingContext> back = delegate(DrawingContext dc) { Back(dc, 960 * s, 520 * s); App(dc, app, s); };
            using (Fake f = new Fake(960 * s, 520 * s, s))
            {
                f.Pointer = new Point(60 * s, 440 * s);
                f.Draw("key", 1, "kind", "box", "x", X(326), "y", Y(54), "w", 80 * s, "h", 34 * s, "label", "Click Search");
                f.Draw("key", 2, "kind", "ellipse", "x", X(10), "y", Y(150), "w", 130 * s, "h", 32 * s, "label", "This one", "color", "#AF52DE");
                f.Draw("key", 3, "kind", "circle", "x", X(49), "y", Y(273), "w", 34 * s, "color", "#34C759", "label", "Then here");
                f.Draw("key", 4, "kind", "arrow", "points", Fake.Points(X(250), Y(190), X(84), Y(268)), "label", "Send it");
                f.Draw("key", 5, "kind", "arrow", "points", Fake.Points(X(-110), Y(20), X(14), Y(68)), "label", "Type here", "color", "#007AFF", "straight", true);
                f.Draw("key", 6, "kind", "marker", "points", Fake.Points(X(18), Y(134), X(112), Y(134)), "color", "#FFCC00");
                f.Draw("key", 7, "kind", "stroke", "points", Fake.Points(X(20), Y(116), X(60), Y(119), X(100), Y(115), X(140), Y(118)));
                f.Draw("key", 8, "kind", "line", "points", Fake.Points(X(150), Y(226), X(330), Y(226)), "width", 2, "color", "#8E8E93");
                f.Draw("key", 9, "kind", "card", "x", X(402), "y", Y(160), "text", "Sends to the whole team.\nCheck the recipients first, then press Send.", "color", "#FF9500");
                f.Draw("key", 10, "kind", "text", "x", X(160), "y", Y(105), "text", "3 results, newest first");
                f.Run(2.5);
                Save(name, f.Picture(back));
                f.Stage.Draw(Fake.Map("op", "clear"));
                f.Draw("key", 11, "kind", "pen", "id", "ink", "points", Fake.Points(X(30), Y(96), X(80), Y(101), X(130), Y(94), X(180), Y(101), X(230), Y(95), X(290), Y(99)), "speed", 300 * s);
                f.Draw("key", 12, "kind", "box", "x", X(326), "y", Y(54), "w", 80 * s, "h", 34 * s, "label", "Click Search");
                f.Draw("key", 13, "kind", "step", "x", X(0), "y", Y(150), "n", 2, "label", "Open the newest");
                f.Run(0.25);
                Save(name + "-drawn-in", f.Picture(back));
                f.Run(1.25);
                Pane hit = f.Stage.HitPane(new Point(10, 10));
                hit.Mouse(Touch.Move, new Point((X(326)) / s, Y(60) / s), InputFacts.User);
                f.Run(0.05);
                Save(name + "-pen-and-close", f.Picture(back));
            }
        }

        static void Labels(string name)
        {
            const double s = 2;
            string[] colors = { null, "#FF3B30", "#FF9500", "#FFCC00", "#34C759", "#00C7BE", "#30B0C7", "#32ADE6", "#007AFF", "#5856D6", "#AF52DE", "#FF2D55", "#A2845E", "#8E8E93", "#FFFFFF", "#000000" };
            using (Fake f = new Fake(900 * s, 330 * s, s))
            {
                OverlaySettings o = new OverlaySettings();
                o.ShowBuddy = false;
                f.Overlay.Apply(o);
                for (int i = 0; i < colors.Length; i++)
                {
                    double x = 120 + 220 * (i % 4), y = 12 + 34 * (i / 4);
                    f.Draw("key", i, "kind", "label", "x", x * s, "y", y * s, "text", colors[i] ?? "The usual colour", "color", colors[i]);
                }
                for (int i = 0; i < 6; i++)
                {
                    f.Draw("key", 50 + i, "kind", "text", "x", (20 + 145 * i) * s, "y", 170 * s, "text", "Over anything", "color", colors[i * 3 % 16]);
                }
                for (int i = 1; i <= 3; i++) f.Draw("key", 80 + i, "kind", "step", "x", 180.0 * i * s, "y", 220 * s, "n", i, "label", i == 2 ? "\u0916\u094B\u091C\u0947\u0902 and \u691C\u7D22" : "Step " + i, "color", colors[i]);
                f.Run(1.5);
                Save(name, f.Picture(delegate(DrawingContext dc)
                {
                    Back(dc, 900 * s, 330 * s);
                    // The worst case for words straight on the screen: a busy picture.
                    for (int i = 0; i < 90; i++)
                        dc.DrawRectangle(i % 2 == 0 ? Brushes.White : Brushes.Black, null, new Rect(i * 10 * s, 150 * s, 10 * s, 40 * s));
                }));
            }
        }

        public const string LongAnswer = "## Export the search results as a PDF\n\nYou can do it from this window in four steps:\n\n"
            + "1. Type what you want in the **Search** field (it already says `invoice`).\n2. Click **Search**. The list shows *3 invoices*.\n"
            + "   - The newest is on top.\n   - Click a column to sort.\n3. Open the one you need.\n4. Press `Ctrl+P`, then choose **Microsoft Print to PDF**.\n\n"
            + "### Good to know\n\n- Large results take about 2 seconds.\n- Nothing is sent until you click **Send**.\n\n"
            + "```\nFile > Print > Microsoft Print to PDF\n```\n\n> If the printer is missing, turn it on in Windows Features.\n\n"
            + "| Key | What it does |\n|---|---|\n| Ctrl+P | Print |\n| Ctrl+S | Save |\n\nMore in the [manual](https://example.com/manual/pdf).";

        static void Answers(string name)
        {
            const double s = 2;
            using (Fake f = new Fake(960 * s, 560 * s, s))
            {
                f.Pointer = new Point(120 * s, 380 * s);
                f.Draw("key", 1, "kind", "answer", "text", LongAnswer);
                f.Draw("key", 2, "kind", "answer", "text", "The **Search** button is right of the field. Type a name, then click it.", "x", 150 * s, "y", 120 * s, "color", "#007AFF");
                f.Run(0.5);
                f.Stage.CardView(0).Drag(new Point(20, 60), new Point(200, 90));
                f.Run(0.1);
                Save(name, f.Picture(delegate(DrawingContext dc) { Back(dc, 960 * s, 560 * s); }));
                f.Draw("key", 2, "kind", "answer", "text", "The **Search** button is right of the field. Type a na", "x", 150 * s, "y", 120 * s, "color", "#007AFF", "partial", true);
                f.Stage.CardView(0).Box.ScrollToEnd();
                f.Run(0.1);
                Save(name + "-end", f.Picture(delegate(DrawingContext dc) { Back(dc, 960 * s, 560 * s); }));
            }
            using (Fake f = new Fake(420, 500, 1))
            {
                f.Draw("key", 1, "kind", "answer", "text", LongAnswer);
                f.Run(0.5);
                Save(name + "-100", f.Picture(delegate(DrawingContext dc) { Back(dc, 420, 500); }));
            }
        }

        // The companion at the edges of a display: it changes sides.
        static void Edges(string name)
        {
            const double s = 1.5;
            const int w = 400, h = 240;
            Point[] at = { new Point(6, 6), new Point(390, 8), new Point(200, 100), new Point(8, 190), new Point(392, 192), new Point(200, 228) };
            DrawingVisual v = new DrawingVisual();
            using (DrawingContext dc = v.RenderOpen())
                for (int i = 0; i < at.Length; i++)
                    using (Fake f = new Fake(w * s, h * s, s))
                    {
                        f.Pointer = new Point(at[i].X * s, at[i].Y * s);
                        f.Run(0.3);
                        f.Overlay.Activity("thinking", "");
                        f.Overlay.Say(i % 2 == 0 ? "Found it. Two results." : "On it.");
                        f.Run(1.4);
                        dc.PushTransform(new TranslateTransform(i % 3 * (w + 8) * s, i / 3 * (h + 8) * s));
                        Back(dc, w * s, h * s);
                        dc.DrawRectangle(Tint.Of(Palette.Fade(Palette.Ink, 0.2)), null, new Rect(0, (h - 40) * s, w * s, 40 * s));
                        dc.DrawImage(f.Picture(null), new Rect(0, 0, w * s, h * s));
                        // The pointer.
                        StreamGeometry g = new StreamGeometry();
                        using (StreamGeometryContext c = g.Open())
                        {
                            c.BeginFigure(f.Pointer, true, true);
                            c.LineTo(f.Pointer + new Vector(0, 16 * s), true, true);
                            c.LineTo(f.Pointer + new Vector(11 * s, 11 * s), true, true);
                        }
                        dc.DrawGeometry(Brushes.White, Tint.Line(Colors.Black, 1), g);
                        dc.Pop();
                    }
            RenderTargetBitmap b = new RenderTargetBitmap((int)((3 * w + 16) * s), (int)((2 * h + 8) * s), 96, 96, PixelFormats.Pbgra32);
            b.Render(v);
            Save(name, b);
        }

        static void Bubbles(string name)
        {
            const double s = 2;
            using (Fake f = new Fake(620 * s, 250 * s, s))
            {
                f.Pointer = new Point(60 * s, 60 * s);
                f.Run(0.3);
                f.Overlay.Activity("done", "");
                f.Overlay.Say("Found Jev. One result, and it is the one you opened last week \U0001F44D. I left the window open so you can read it.");
                f.Run(1.5);
                Action<DrawingContext> back = delegate(DrawingContext dc) { Back(dc, 620 * s, 250 * s); };
                Save(name, f.Picture(back));
            }
            using (Fake f = new Fake(620, 250, 1))
            {
                f.Pointer = new Point(60, 60);
                f.Run(0.3);
                f.Overlay.Fly(150, 70, "Click here to open the File menu, then choose Export", "point");
                f.Run(2);
                Save(name + "-point-100", f.Picture(delegate(DrawingContext dc) { Back(dc, 620, 250); }));
                OverlaySettings o = new OverlaySettings();
                o.ShowBuddy = false;
                f.Overlay.Apply(o);
                f.Overlay.Fly(400, 90, "It is here", "point");
                f.Run(0.2);
                Save(name + "-point-alone-100", f.Picture(delegate(DrawingContext dc) { Back(dc, 620, 250); }));
            }
        }
    }
}

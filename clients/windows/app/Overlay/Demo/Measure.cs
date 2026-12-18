// The real windows: checked and measured on a display that does not exist, far
// off every real one, so nothing is seen and nothing is in anybody's way.
// Only `Demo --screen` shows something.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation.Peers;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using Freefall.OnScreen;

namespace Freefall.Demo
{
    static class Off
    {
        [DllImport("user32.dll")]
        public static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")]
        public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
        [DllImport("user32.dll")]
        public static extern IntPtr GetFocus();
        [DllImport("user32.dll")]
        public static extern bool GetWindowRect(IntPtr hwnd, out Win32.Box box);
        [DllImport("user32.dll")]
        public static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern bool IsWindow(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern IntPtr GetWindow(IntPtr hwnd, int which);
        [DllImport("user32.dll")]
        public static extern bool PostMessage(IntPtr hwnd, int message, IntPtr wide, IntPtr low);
        [DllImport("user32.dll")]
        public static extern IntPtr SendMessage(IntPtr hwnd, int message, IntPtr wide, IntPtr low);
        delegate bool Found(IntPtr hwnd, IntPtr data);
        [DllImport("user32.dll")]
        static extern bool EnumThreadWindows(int thread, Found found, IntPtr data);
        [DllImport("kernel32.dll")]
        static extern int GetCurrentThreadId();
        [DllImport("kernel32.dll")]
        static extern bool QueryProcessCycleTime(IntPtr process, out ulong cycles);
        [DllImport("user32.dll")]
        public static extern int GetGuiResources(IntPtr process, int what);
        [DllImport("user32.dll")]
        static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, int flags);
        [DllImport("gdi32.dll")]
        static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")]
        static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32.dll")]
        static extern IntPtr SelectObject(IntPtr dc, IntPtr o);
        [DllImport("gdi32.dll")]
        static extern bool DeleteObject(IntPtr o);
        [DllImport("gdi32.dll")]
        static extern IntPtr CreateDIBSection(IntPtr dc, ref Header h, int usage, out IntPtr bits, IntPtr section, int offset);

        [StructLayout(LayoutKind.Sequential)]
        struct Header
        {
            public int Size, Width, Height;
            public short Planes, Bits;
            public int Compression, ImageSize, X, Y, Used, Important, Colors;
        }

        /// <summary>Where no display is.</summary>
        public static readonly Rect Place = new Rect(-9000, -9000, 1366, 768);

        public static Env Env(Func<Point> cursor)
        {
            Env e = OnScreen.Env.Live();
            e.Cursor = cursor;
            e.Displays = delegate
            {
                List<Display> one = new List<Display>();
                one.Add(Fake.Screen(Place, 1));
                return one;
            };
            return e;
        }

        public static void Pump(double seconds)
        {
            DispatcherFrame f = new DispatcherFrame();
            DispatcherTimer t = new DispatcherTimer(DispatcherPriority.Send);
            t.Interval = TimeSpan.FromSeconds(seconds);
            t.Tick += delegate { t.Stop(); f.Continue = false; };
            t.Start();
            Dispatcher.PushFrame(f);
        }

        /// <summary>Processor cycles this process used, in milliseconds of one core.</summary>
        public static double Used()
        {
            ulong c;
            QueryProcessCycleTime(Process.GetCurrentProcess().Handle, out c);
            return c / Rate;
        }

        static double rate;

        // Cycles a millisecond, from the registry's nominal speed of the processor.
        static double Rate
        {
            get
            {
                if (rate > 0) return rate;
                object mhz = Microsoft.Win32.Registry.GetValue(@"HKEY_LOCAL_MACHINE\HARDWARE\DESCRIPTION\System\CentralProcessor\0", "~MHz", 2000);
                rate = (mhz is int ? (int)mhz : 2000) * 1000.0;
                return rate;
            }
        }

        public static List<IntPtr> Windows()
        {
            List<IntPtr> found = new List<IntPtr>();
            EnumThreadWindows(GetCurrentThreadId(), delegate(IntPtr hwnd, IntPtr data) { found.Add(hwnd); return true; }, IntPtr.Zero);
            return found;
        }

        public static bool Ours(IntPtr hwnd)
        {
            int pid;
            GetWindowThreadProcessId(hwnd, out pid);
            return hwnd != IntPtr.Zero && pid == Process.GetCurrentProcess().Id;
        }

        /// <summary>The brightest pixel Windows hands out for a window: 0 when it is left out of captures.</summary>
        public static int Seen(Pane p)
        {
            int w = (int)p.Bounds.Width, h = (int)p.Bounds.Height;
            IntPtr dc = CreateCompatibleDC(IntPtr.Zero), bits;
            Header head = new Header();
            head.Size = 40;
            head.Width = w;
            head.Height = -h;
            head.Planes = 1;
            head.Bits = 32;
            IntPtr bitmap = CreateDIBSection(dc, ref head, 0, out bits, IntPtr.Zero, 0), old = SelectObject(dc, bitmap);
            PrintWindow(p.Handle, dc, 2); // what the desktop's composer has for it
            byte[] all = new byte[w * h * 4];
            Marshal.Copy(bits, all, 0, all.Length);
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            int most = 0;
            for (int i = 0; i < all.Length; i++) if (i % 4 != 3) most = Math.Max(most, all[i]);
            return most;
        }
    }

    static partial class Tests
    {
        static IntPtr Under(double x, double y)
        {
            Win32.Pt p = new Win32.Pt();
            p.X = (int)x;
            p.Y = (int)y;
            return Win32.WindowFromPoint(p);
        }

        static void TestWindows()
        {
            Point pointer = new Point(Off.Place.X + 300, Off.Place.Y + 300);
            List<string> heard = new List<string>();
            Overlay o = new Overlay(Off.Env(delegate { return pointer; }));
            try
            {
                o.Answered += delegate(string id, bool yes) { heard.Add(id + (yes ? " yes" : " no")); };
                o.StopClicked += delegate { heard.Add("stop"); };
                o.DrawEvent += delegate(string kind, string[] ids) { heard.Add(kind); };
                Stage s = o.Stage;
                Off.Pump(0.6);
                o.Activity("thinking", "");
                o.Say("Hello");
                o.Draw(Fake.Map("op", "add", "shape", Fake.Map("key", 1, "kind", "box", "x", Off.Place.X + 600, "y", Off.Place.Y + 400, "w", 300, "h", 120, "keep", true)));
                o.Draw(Fake.Map("op", "add", "shape", Fake.Map("key", 2, "kind", "answer", "text", "An **answer** to read.")));
                Off.Pump(1.2);

                List<Pane> panes = s.ShownPanes();
                Check(panes.Count >= 7, "windows are up: " + panes.Count);
                foreach (Pane p in panes)
                {
                    int ex = Win32.ExStyle(p.Handle);
                    string name = "window " + p.Layer + ": ";
                    Check(Off.IsWindowVisible(p.Handle), name + "shown");
                    Check((ex & Win32.ExNoActivate) != 0 && (ex & Win32.ExToolWindow) != 0, name + "never active, not in Alt+Tab or the taskbar");
                    Check((ex & Win32.ExTopmost) != 0, name + "on top");
                    Check((ex & Win32.ExLayered) != 0, name + "per-pixel");
                    Equal((ex & Win32.ExTransparent) != 0, !p.TakesClicks, name + "click-through unless it takes clicks");
                    Equal((int)Win32.Affinity(p.Handle), p.Layer <= 3 ? 0 : 0x11, name + "in captures only when it is a drawing");
                    Win32.Box b;
                    Off.GetWindowRect(p.Handle, out b);
                    Check(b.Left == p.Bounds.Left && b.Top == p.Bounds.Top && b.Right - b.Left == p.Bounds.Width, name + "where it should be");
                }
                // Higher layers are nearer the top.
                Dictionary<IntPtr, int> layers = new Dictionary<IntPtr, int>();
                foreach (Pane p in panes) layers[p.Handle] = p.Layer;
                int last = 99;
                bool ordered = true;
                for (IntPtr w = Off.GetWindow(panes[0].Handle, 0); w != IntPtr.Zero; w = Off.GetWindow(w, 2))
                {
                    int layer;
                    if (!layers.TryGetValue(w, out layer)) continue;
                    ordered &= layer <= last;
                    last = layer;
                }
                Check(ordered, "the windows are stacked in order");

                // Where clicks go, as Windows decides it.
                Rect pill = s.PillPlace;
                Check(!Off.Ours(Under(pill.X + 30, pill.Y + 13)), "a click on the pill's words passes");
                Equal(Under(pill.Right - 13, pill.Y + 13), s.StopPad.Handle, "one on the stop button does not");
                Point body = s.Companion.Body;
                Check(!Off.Ours(Under(body.X, body.Y)), "one on the Drop passes");
                Pane hits = s.HitPane(new Point(Off.Place.X + 5, Off.Place.Y + 5));
                Equal(Under(Off.Place.X + 600, Off.Place.Y + 460), hits.Handle, "one on the outline of a box is for the box");
                Check(!Off.Ours(Under(Off.Place.X + 750, Off.Place.Y + 460)), "one inside the box passes");
                Check(!Off.Ours(Under(Off.Place.X + 100, Off.Place.Y + 600)), "one beside everything passes");

                // Left out of captures, in fact and not only by its setting.
                Pane drop = panes.Find(delegate(Pane p) { return p.Layer == 6; });
                Equal(Off.Seen(drop), 0, "the companion is black to a capture");
                Pane pictures = panes.Find(delegate(Pane p) { return p.Layer == 0; });
                Check(Off.Seen(pictures) > 100, "the drawings can be seen in one");
                OverlaySettings other = new OverlaySettings();
                other.LetModelSeeFreefall = true;
                other.DrawingsVisible = false;
                o.Apply(other);
                Off.Pump(0.6);
                panes = s.ShownPanes();
                foreach (Pane p in panes) Equal((int)Win32.Affinity(p.Handle), p.Layer <= 3 ? 0x11 : 0, "window " + p.Layer + " after the settings changed");
                drop = panes.Find(delegate(Pane p) { return p.Layer == 6; });
                Check(Off.Seen(drop) > 100, "the companion can be seen when the user allows it");
                pictures = panes.Find(delegate(Pane p) { return p.Layer == 0; });
                Equal(Off.Seen(pictures), 0, "and drawings can be left out");
                o.Apply(new OverlaySettings());

                // Moved without WPF, it stays where it was put when WPF paints again.
                o.Activity("idle", "");
                pointer = new Point(Off.Place.X + 800, Off.Place.Y + 250);
                Off.Pump(1.5);
                o.Activity("thinking", "");
                Off.Pump(0.5);
                foreach (Pane p in s.ShownPanes())
                {
                    Win32.Box b;
                    Off.GetWindowRect(p.Handle, out b);
                    Check(b.Left == p.Bounds.Left && b.Top == p.Bounds.Top, "window " + p.Layer + " is where it was moved to");
                }

                // A question. Messages that no device made never allow.
                o.Confirm("a", "Press Send?", "", 15);
                Off.Pump(0.8);
                Pane ask = s.AskPane;
                Rect allow = s.AskView.AllowAt, cancel = s.AskView.CancelAt, was = ask.Bounds;
                Equal(Under(ask.Bounds.X + allow.X + 10, ask.Bounds.Y + allow.Y + 10), ask.Handle, "the question takes clicks");
                Check(Under(ask.Bounds.X, ask.Bounds.Y) != ask.Handle, "its round corners do not");
                IntPtr at = new IntPtr(((int)(allow.Y + 10) << 16) | (int)(allow.X + 10));
                Off.PostMessage(ask.Handle, Win32.WmLeftDown, new IntPtr(1), at);
                Off.PostMessage(ask.Handle, Win32.WmLeftUp, IntPtr.Zero, at);
                Off.Pump(0.2);
                Off.SendMessage(ask.Handle, Win32.WmLeftDown, new IntPtr(1), at);
                Off.SendMessage(ask.Handle, Win32.WmLeftUp, IntPtr.Zero, at);
                Off.Pump(0.2);
                Equal(string.Join("|", heard.ToArray()), "", "posted and sent clicks on Allow are no answer");
                Rect after = s.AskView.AllowAt;
                Near(ask.Bounds.X + after.X, was.X + allow.X, 1, "the hint does not move the button under the pointer");
                Near(ask.Bounds.Y + after.Y, was.Y + allow.Y, 1, "neither up nor down");
                Check(s.AskPlace.Width > was.Width, "though the pill has grown for it");
                allow = after;
                cancel = s.AskView.CancelAt;
                DependencyObject button = VisualTreeHelper.HitTest(s.AskView, new Point(allow.X + 6, allow.Y + 12)).VisualHit;
                while (button != null && !(button is Capsule)) button = VisualTreeHelper.GetParent(button);
                AutomationPeer peer = UIElementAutomationPeer.CreatePeerForElement((UIElement)button);
                Check(peer.GetName() == "Allow" && peer.GetAutomationControlType() == AutomationControlType.Button, "assistive tools find the button");
                Check(peer.GetPattern(PatternInterface.Invoke) == null, "but cannot press it by a call");
                at = new IntPtr(((int)(cancel.Y + 10) << 16) | (int)(cancel.X + 10));
                Off.PostMessage(ask.Handle, Win32.WmLeftDown, new IntPtr(1), at);
                Off.PostMessage(ask.Handle, Win32.WmLeftUp, IntPtr.Zero, at);
                Off.Pump(0.2);
                Equal(string.Join("|", heard.ToArray()), "a no", "Cancel always counts");
                heard.Clear();
                Off.Pump(0.4);

                // A close message to every window, as a polite taskkill sends, closes none of them.
                foreach (Pane p in s.ShownPanes()) Off.SendMessage(p.Handle, Win32.WmClose, IntPtr.Zero, IntPtr.Zero);
                foreach (Pane p in s.ShownPanes()) Check(Off.IsWindow(p.Handle), "window " + p.Layer + " is not closed from outside");

                Check(!Off.Ours(Off.GetForegroundWindow()), "none of it ever became the active window");
                Equal(Off.GetFocus(), IntPtr.Zero, "nor took the keyboard");
                Check(Keyboard.FocusedElement == null, "nothing in it has the focus");
            }
            finally { o.Dispose(); }
            Off.Pump(0.2);
            int left = 0;
            foreach (IntPtr w in Off.Windows()) if (Off.IsWindowVisible(w)) left++;
            Equal(left, 0, "no window is left");
        }
    }

    static class Measure
    {
        static void Line(string what, double seconds, double before)
        {
            double used = Off.Used() - before;
            Console.WriteLine("{0,-44} {1,7:0.00} ms/s  {2,6:0.00}% of a core  {3,6:0.000}% of the computer", what, used / seconds, used / seconds / 10,
                used / seconds / 10 / Environment.ProcessorCount);
        }

        static void Run(string what, double seconds)
        {
            Off.Pump(0.7);
            double before = Off.Used();
            Off.Pump(seconds);
            Line(what, seconds, before);
        }

        public static int Idle(double seconds)
        {
            Process me = Process.GetCurrentProcess();
            Off.Pump(1);
            double before = Off.Used();
            Off.Pump(5);
            Line("nothing: the program without the layer", 5, before);

            Point middle = new Point(Off.Place.X + 600, Off.Place.Y + 350), pointer = middle;
            Stopwatch clock = Stopwatch.StartNew();
            bool circling = false;
            Overlay o = new Overlay(Off.Env(delegate
            {
                double t = clock.Elapsed.TotalSeconds * 3;
                return circling ? middle + new Vector(200 * Math.Cos(t), 150 * Math.Sin(t)) : pointer;
            }));
            o.Level(0);
            Off.Pump(2);
            TimeSpan cpu = me.TotalProcessorTime;
            before = Off.Used();
            Off.Pump(seconds);
            Line("idle, shown, the pointer rests (" + seconds.ToString("0") + " s)", seconds, before);
            me.Refresh();
            Console.WriteLine("    by the process clock {0:0} ms in {1:0} s", (me.TotalProcessorTime - cpu).TotalMilliseconds, seconds);
            Console.WriteLine("    working set {0} MB, private {1} MB, {2} threads, {3} GDI and {4} user objects", me.WorkingSet64 >> 20, me.PrivateMemorySize64 >> 20,
                me.Threads.Count, Off.GetGuiResources(me.Handle, 0), Off.GetGuiResources(me.Handle, 1));
            circling = true;
            Run("idle, the pointer moves all the time", 5);
            circling = false;
            o.Activity("thinking", "");
            Run("thinking", 5);
            o.Activity("listening", "");
            DispatcherTimer voice = new DispatcherTimer();
            voice.Interval = TimeSpan.FromMilliseconds(50);
            voice.Tick += delegate { o.Level(0.5 + 0.5 * Math.Sin(clock.Elapsed.TotalSeconds * 7)); };
            voice.Start();
            Run("listening, 20 levels a second", 5);
            voice.Stop();
            o.Activity("idle", "");
            o.Confirm("q", "Press Send in Mail?", "To everyone in Finance", 60);
            Run("a question is up", 5);
            o.ConfirmEnd("q");
            for (int i = 0; i < 8; i++)
                o.Draw(Fake.Map("op", "add", "shape", Fake.Map("key", i, "kind", "box", "x", Off.Place.X + 40 + 160 * i, "y", Off.Place.Y + 200, "w", 120, "h", 60, "label", "Box " + i, "keep", true)));
            Run("8 kept drawings stand still", 5);
            o.ClearDrawings();
            Off.Pump(1);
            o.Draw(Fake.Map("op", "add", "shape", Fake.Map("key", 99, "kind", "pen", "points",
                Fake.Points(Off.Place.X + 100, Off.Place.Y + 300, Off.Place.X + 500, Off.Place.Y + 200, Off.Place.X + 900, Off.Place.Y + 500, Off.Place.X + 1200, Off.Place.Y + 250), "speed", 300)));
            Run("ink is drawn across the display", 3);
            o.ClearDrawings();
            o.Draw(Fake.Map("op", "add", "shape", Fake.Map("key", 100, "kind", "answer", "text", Shots.LongAnswer)));
            Run("an answer card is open", 5);
            o.ClearDrawings();
            OverlaySettings hidden = new OverlaySettings();
            hidden.FollowCursor = false;
            o.Apply(hidden);
            Off.Pump(3);
            Run("not following, idle: hidden", 5);
            me.Refresh();
            Console.WriteLine("    working set {0} MB, private {1} MB at the end", me.WorkingSet64 >> 20, me.PrivateMemorySize64 >> 20);
            o.Dispose();
            return 0;
        }

        /// <summary>A tour on the real screen, for somebody who wants to look.</summary>
        public static int Screen(double seconds)
        {
            Overlay o = new Overlay();
            o.Answered += delegate(string id, bool yes) { Console.WriteLine("answered " + id + ": " + yes); o.Activity(yes ? "done" : "idle", ""); };
            o.StopClicked += delegate { Console.WriteLine("stop"); };
            o.Clicked += delegate { Console.WriteLine("clicked the companion"); };
            o.DrawEvent += delegate(string kind, string[] ids) { Console.WriteLine(kind + " " + string.Join(",", ids)); };
            double x = SystemParameters.PrimaryScreenWidth / 2, y = SystemParameters.PrimaryScreenHeight / 2;
            Off.Pump(2);
            o.Activity("listening", "");
            for (int i = 0; i < 30; i++) { o.Level(0.5 + 0.5 * Math.Sin(i)); Off.Pump(0.06); }
            o.Activity("thinking", "");
            Off.Pump(2.5);
            o.Activity("working", "Looking for Search");
            o.Fly(x, y, "Search", "preview");
            Off.Pump(1.5);
            o.Draw(Fake.Map("op", "add", "shape", Fake.Map("key", 1, "kind", "box", "x", x - 60, "y", y - 20, "w", 120, "h", 40, "label", "A box to click away")));
            o.Draw(Fake.Map("op", "add", "shape", Fake.Map("key", 2, "kind", "answer", "text", Shots.LongAnswer)));
            o.Confirm("demo", "Press the button in the middle?", "Nothing happens either way", 12);
            Off.Pump(Math.Max(1, seconds - 10));
            o.ConfirmEnd("demo");
            o.Dispose();
            return 0;
        }
    }
}

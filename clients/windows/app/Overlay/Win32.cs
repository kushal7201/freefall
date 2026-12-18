// What the on-screen layer asks Windows: the displays, the pointer, where an
// input message came from, and the window calls that never take focus. Every
// coordinate here is a global physical pixel, whatever DPI awareness the
// process has.

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Windows;

namespace Freefall.OnScreen
{
    static class Win32
    {
        [StructLayout(LayoutKind.Sequential)]
        public struct Pt
        {
            public int X, Y;
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct Box
        {
            public int Left, Top, Right, Bottom;
        }

        [StructLayout(LayoutKind.Sequential)]
        struct MonitorInfo
        {
            public int Size;
            public Box Monitor, Work;
            public int Flags;
        }

        [StructLayout(LayoutKind.Sequential)]
        struct MessageSource
        {
            public int Device, Origin;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct VersionInfo
        {
            public int Size, Major, Minor, Build, Platform;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)]
            public string Pack;
        }

        delegate bool MonitorFound(IntPtr monitor, IntPtr dc, IntPtr rect, IntPtr data);

        public const int StylePopup = unchecked((int)0x80000000);
        public const int ExTopmost = 0x8, ExTransparent = 0x20, ExToolWindow = 0x80, ExLayered = 0x80000, ExNoActivate = 0x08000000;
        public const int SwpNoSize = 0x1, SwpNoMove = 0x2, SwpNoZOrder = 0x4, SwpNoActivate = 0x10, SwpShow = 0x40, SwpHide = 0x80,
            SwpNoOwnerZOrder = 0x200;
        public const int WmDestroy = 0x2, WmClose = 0x10, WmSettingChange = 0x1A, WmMouseActivate = 0x21, WmStyleChanging = 0x7C,
            WmDisplayChange = 0x7E, WmTimer = 0x113, WmMouseMove = 0x200, WmLeftDown = 0x201, WmLeftUp = 0x202, WmLeftDouble = 0x203,
            WmRightDown = 0x204, WmRightUp = 0x205, WmMouseLeave = 0x2A3, WmDpiChanged = 0x2E0;
        public static readonly IntPtr Topmost = new IntPtr(-1);
        const int GwlExStyle = -20;
        const uint ExcludeFromCapture = 0x11;

        /// <summary>The tag on every input event Freefall itself sends (EVENT_TAG in clients/core).</summary>
        public const int OurTag = 0x05C7D1FE;

        [DllImport("user32.dll", SetLastError = true)]
        public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, int flags);
        [DllImport("user32.dll", EntryPoint = "GetWindowLongW")]
        static extern int GetWindowLong(IntPtr hwnd, int index);
        [DllImport("user32.dll", EntryPoint = "SetWindowLongW")]
        static extern int SetWindowLong(IntPtr hwnd, int index, int value);
        [DllImport("user32.dll", SetLastError = true)]
        static extern bool SetWindowDisplayAffinity(IntPtr hwnd, uint affinity);
        [DllImport("user32.dll")]
        static extern bool GetWindowDisplayAffinity(IntPtr hwnd, out uint affinity);
        [DllImport("user32.dll", SetLastError = true)]
        static extern bool UpdateLayeredWindow(IntPtr hwnd, IntPtr screen, ref Pt to, IntPtr size, IntPtr picture, IntPtr from, int key,
            IntPtr blend, int flags);
        [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SetPropW")]
        static extern bool SetProp(IntPtr hwnd, string name, IntPtr value);
        [DllImport("user32.dll")]
        static extern bool GetCursorPos(out Pt p);
        [DllImport("user32.dll")]
        static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, MonitorFound found, IntPtr data);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern bool GetMonitorInfoW(IntPtr monitor, ref MonitorInfo info);
        [DllImport("shcore.dll")]
        static extern int GetDpiForMonitor(IntPtr monitor, int type, out uint x, out uint y);
        [DllImport("user32.dll")]
        static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
        [DllImport("user32.dll")]
        static extern IntPtr GetMessageExtraInfo();
        [DllImport("user32.dll")]
        static extern bool GetCurrentInputMessageSource(out MessageSource source);
        [DllImport("user32.dll")]
        public static extern IntPtr SetTimer(IntPtr hwnd, IntPtr id, int milliseconds, IntPtr proc);
        [DllImport("user32.dll")]
        public static extern bool KillTimer(IntPtr hwnd, IntPtr id);
        [DllImport("user32.dll")]
        public static extern IntPtr WindowFromPoint(Pt p);
        [DllImport("ntdll.dll")]
        static extern int RtlGetVersion(ref VersionInfo info);

        /// <summary>The build of Windows as it is, whatever the program's manifest says.</summary>
        public static int Build()
        {
            VersionInfo v = new VersionInfo();
            v.Size = Marshal.SizeOf(typeof(VersionInfo));
            return RtlGetVersion(ref v) == 0 ? v.Build : 0;
        }

        // ---- displays and the pointer ----

        static bool noDpiContext;

        /// <summary>Inside, every coordinate is a physical pixel, in windows made there too.</summary>
        public static IntPtr EnterPhysical()
        {
            if (noDpiContext) return IntPtr.Zero;
            try { return SetThreadDpiAwarenessContext(new IntPtr(-4)); } // per monitor, version 2
            catch (EntryPointNotFoundException)
            {
                noDpiContext = true; // before Windows 10 1607
                return IntPtr.Zero;
            }
        }

        public static void LeavePhysical(IntPtr before)
        {
            if (before != IntPtr.Zero) SetThreadDpiAwarenessContext(before);
        }

        public static Point Cursor()
        {
            IntPtr before = EnterPhysical();
            try
            {
                Pt p;
                return GetCursorPos(out p) ? new Point(p.X, p.Y) : new Point(double.NaN, double.NaN); // a locked desktop has none
            }
            finally { LeavePhysical(before); }
        }

        public static List<Display> Displays()
        {
            List<Display> found = new List<Display>();
            IntPtr before = EnterPhysical();
            try
            {
                EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, delegate(IntPtr monitor, IntPtr dc, IntPtr rect, IntPtr data)
                {
                    MonitorInfo info = new MonitorInfo();
                    info.Size = Marshal.SizeOf(typeof(MonitorInfo));
                    if (!GetMonitorInfoW(monitor, ref info)) return true;
                    Display d = new Display();
                    d.Bounds = ToRect(info.Monitor);
                    d.Work = ToRect(info.Work);
                    d.Scale = ScaleOf(monitor);
                    if (d.Bounds.Width > 0 && d.Bounds.Height > 0) found.Add(d);
                    return true;
                }, IntPtr.Zero);
            }
            finally { LeavePhysical(before); }
            return found;
        }

        static Rect ToRect(Box b)
        {
            return new Rect(b.Left, b.Top, Math.Max(0, b.Right - b.Left), Math.Max(0, b.Bottom - b.Top));
        }

        static double ScaleOf(IntPtr monitor)
        {
            try
            {
                uint x, y;
                if (GetDpiForMonitor(monitor, 0, out x, out y) == 0 && x >= 48) return x / 96.0;
            }
            catch (DllNotFoundException) { }
            catch (EntryPointNotFoundException) { }
            return 1;
        }

        // ---- windows ----

        public static int ExStyle(IntPtr hwnd) { return GetWindowLong(hwnd, GwlExStyle); }

        public static void SetExStyle(IntPtr hwnd, int style) { SetWindowLong(hwnd, GwlExStyle, style); }

        /// <summary>0x11 while the window is left out of screen captures.</summary>
        public static uint Affinity(IntPtr hwnd)
        {
            uint now;
            return GetWindowDisplayAffinity(hwnd, out now) ? now : 0;
        }

        /// <summary>
        /// Keeps a window out of every screen capture. Windows refuses this for a
        /// window with the layered style (error 8), and every per-pixel window has
        /// it: the caller takes the style off for this call. The setting then stays.
        /// </summary>
        public static bool Exclude(IntPtr hwnd)
        {
            return SetWindowDisplayAffinity(hwnd, ExcludeFromCapture);
        }

        /// <summary>
        /// Moves a per-pixel window and nothing else: a fifth of what
        /// SetWindowPos costs, because WPF does not hear of it. It has to before it
        /// paints again (Pane.Settle): every picture carries the place it knows.
        /// </summary>
        public static bool MoveLayered(IntPtr hwnd, int x, int y)
        {
            Pt to = new Pt();
            to.X = x;
            to.Y = y;
            return UpdateLayeredWindow(hwnd, IntPtr.Zero, ref to, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, 0, IntPtr.Zero, 0);
        }

        /// <summary>A window as large as the display is not a full-screen app: the taskbar stays on top of it.</summary>
        public static void NotFullScreen(IntPtr hwnd) { SetProp(hwnd, "NonRudeHWND", new IntPtr(1)); }

        // ---- where a click came from ----

        static bool noSource;

        /// <summary>The input message being handled now, as far as Windows tells.</summary>
        public static InputFacts ReadInput()
        {
            InputFacts f = new InputFacts();
            f.Ours = unchecked((int)GetMessageExtraInfo().ToInt64()) == OurTag;
            f.Device = true;
            if (noSource) return f;
            try
            {
                // 1 a device, 2 SendInput of a program, 4 Windows itself (touch);
                // 0 when nothing typed or clicked it: a posted message.
                MessageSource s;
                f.Device = GetCurrentInputMessageSource(out s) && (s.Origin == 1 || s.Origin == 4);
            }
            catch (EntryPointNotFoundException) { noSource = true; } // Windows 7
            return f;
        }
    }

    /// <summary>Who made an input message.</summary>
    struct InputFacts
    {
        /// <summary>It carries Freefall's own tag.</summary>
        public bool Ours;
        /// <summary>A mouse, pad, pen or screen made it, not a program.</summary>
        public bool Device;

        /// <summary>The person at the computer did this.</summary>
        public bool Real { get { return Device && !Ours; } }

        public static InputFacts User
        {
            get
            {
                InputFacts f = new InputFacts();
                f.Device = true;
                return f;
            }
        }
    }

    /// <summary>One display, in global physical pixels.</summary>
    sealed class Display
    {
        public Rect Bounds, Work;
        public double Scale = 1;

        public bool Has(Point p)
        {
            return p.X >= Bounds.Left && p.X < Bounds.Right && p.Y >= Bounds.Top && p.Y < Bounds.Bottom;
        }

        /// <summary>The display with `p` on it, else the nearest one. Null only without displays.</summary>
        public static Display At(IList<Display> all, Point p)
        {
            Display best = null;
            double least = double.MaxValue;
            foreach (Display d in all)
            {
                if (d.Has(p)) return d;
                double dx = Math.Max(Math.Max(d.Bounds.Left - p.X, 0), p.X - d.Bounds.Right);
                double dy = Math.Max(Math.Max(d.Bounds.Top - p.Y, 0), p.Y - d.Bounds.Bottom);
                double far = dx * dx + dy * dy;
                if (best == null || far < least) { best = d; least = far; }
            }
            return best;
        }

        public bool Same(Display other)
        {
            return other != null && Bounds == other.Bounds && Work == other.Work && Scale == other.Scale;
        }
    }
}

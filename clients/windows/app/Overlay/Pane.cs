// One small window on the screen: per-pixel transparent, always on top, never
// active, not in Alt+Tab or the taskbar, and left out of screen captures
// unless the user says otherwise. Two kinds: pictures, which every click
// passes through, and windows that take clicks, which hold nothing but what
// can be clicked. Windows passes a click on a fully transparent pixel to the
// window below by itself, so nothing here watches the pointer to switch a
// style, and a fast click never lands on the wrong side of such a switch.
//
// WPF paints these windows in software. That is cheaper than its hardware
// path for small pictures (no read-back from the graphics card) and costs by
// what changed, not by the size of the window.

using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Freefall.OnScreen
{
    enum Touch { Move, Down, Up, Leave }

    /// <summary>The root of a window: its content at the display's scale.</summary>
    sealed class Host : Decorator
    {
        double factor = 1;

        public Host()
        {
            UseLayoutRounding = true;
            SnapsToDevicePixels = true;
            Focusable = false;
            TextOptions.SetTextFormattingMode(this, TextFormattingMode.Display);
        }

        public double Factor
        {
            get { return factor; }
            set
            {
                if (Math.Abs(value - factor) < 0.001 || value <= 0) return;
                factor = value;
                Fit();
            }
        }

        public void Put(UIElement content)
        {
            if (Child == content) return;
            Child = content;
            Fit();
        }

        void Fit()
        {
            FrameworkElement e = Child as FrameworkElement;
            if (e != null) e.LayoutTransform = factor == 1 ? Transform.Identity : new ScaleTransform(factor, factor);
            TextOptions.SetTextFormattingMode(this, factor == 1 ? TextFormattingMode.Display : TextFormattingMode.Ideal);
        }
    }

    /// <summary>An element one method paints. A picture that cannot be painted stays empty.</summary>
    sealed class Sheet : FrameworkElement
    {
        readonly Action<DrawingContext> paint;

        public Sheet(Action<DrawingContext> paint)
        {
            this.paint = paint;
            Focusable = false;
        }

        protected override void OnRender(DrawingContext dc)
        {
            try { paint(dc); }
            catch (Exception e) { Env.Report("paint", e); }
        }

        // A name makes it readable to screen readers (Stage.Announce).
        protected override AutomationPeer OnCreateAutomationPeer() { return new FrameworkElementAutomationPeer(this); }
    }

    sealed class Pane : IDisposable
    {
        public readonly bool TakesClicks;
        /// <summary>Panes are stacked by this number, the highest on top.</summary>
        public readonly int Layer;
        /// <summary>Clicks and moves, in units of the content, from a window that takes them.</summary>
        public Action<Touch, Point, InputFacts> Mouse;
        /// <summary>Handle button messages here; false leaves them to the content (the answer card).</summary>
        public bool OwnButtons = true;
        /// <summary>As large as a display.</summary>
        public bool Wide;
        /// <summary>Moves often: the cheap way is worth it. Its content is painted again only by Repaint.</summary>
        public bool Light;

        readonly Env env;
        readonly Host host = new Host();
        readonly HwndSourceHook hook;
        HwndSource source;
        bool inFrames, styling, painting, strayed;
        double paintedAt = double.NegativeInfinity;
        int x, y, w, h;

        public Pane(Env env, int layer, bool takesClicks, UIElement content)
        {
            this.env = env;
            Layer = layer;
            TakesClicks = takesClicks;
            hook = Hook;
            host.Put(content);
        }

        public bool Shown { get; private set; }
        public double Scale { get; private set; }
        public UIElement Content { get { return host.Child; } set { host.Put(value); } }
        public Rect Bounds { get { return new Rect(x, y, w, h); } }
        public IntPtr Handle { get { return source == null ? IntPtr.Zero : source.Handle; } }
        public Host Root { get { return host; } }

        /// <summary>
        /// Puts the window at a place in global physical pixels, showing it when
        /// it was hidden. True when it was hidden: the caller restacks.
        /// </summary>
        public bool Show(Rect at, double scale, bool visibleInFrames)
        {
            int nx = (int)Math.Round(at.X), ny = (int)Math.Round(at.Y);
            int nw = Math.Max(1, (int)Math.Ceiling(at.Width - 0.01)), nh = Math.Max(1, (int)Math.Ceiling(at.Height - 0.01));
            bool sized = nw != w || nh != h, moved = nx != x || ny != y, first = !Shown;
            Scale = scale;
            if (!env.Windows)
            {
                x = nx; y = ny; w = nw; h = nh;
                host.Factor = scale;
                Shown = true;
                if (first || sized || !host.IsArrangeValid || !host.IsMeasureValid || !host.Child.IsArrangeValid) Arrange();
                return first;
            }
            IntPtr before = Win32.EnterPhysical();
            try
            {
                if (source != null && inFrames != visibleInFrames) Close(); // this changes only with a new window
                if (source == null)
                {
                    inFrames = visibleInFrames;
                    Open(nx, ny, nw, nh);
                    first = true;
                }
                host.Factor = scale / source.CompositionTarget.TransformToDevice.M11;
                const int quiet = Win32.SwpNoActivate | Win32.SwpNoOwnerZOrder;
                if (first) Win32.SetWindowPos(source.Handle, Win32.Topmost, nx, ny, nw, nh, quiet | Win32.SwpShow);
                else if (sized) Win32.SetWindowPos(source.Handle, IntPtr.Zero, nx, ny, nw, nh, quiet | Win32.SwpNoZOrder);
                // A picture that is still on its way would put the window back, so not right after one.
                else if (moved && Light && !painting && env.Now() - paintedAt > 0.1 && Win32.MoveLayered(source.Handle, nx, ny)) strayed = true;
                else if (moved) Win32.SetWindowPos(source.Handle, IntPtr.Zero, nx, ny, 0, 0, quiet | Win32.SwpNoZOrder | Win32.SwpNoSize);
                else if (painting) Settle();
                if (first || sized || painting) strayed = false;
                painting = false;
            }
            finally { Win32.LeavePhysical(before); }
            x = nx; y = ny; w = nw; h = nh;
            Shown = true;
            return first;
        }

        /// <summary>Paints the content again where the next Show puts it. Call that right after.</summary>
        public void Repaint()
        {
            Panel several = host.Child as Panel;
            if (several == null) Repaint(host.Child);
            else foreach (UIElement part in several.Children) Repaint(part);
        }

        /// <summary>The same for one part of it.</summary>
        public void Repaint(UIElement part)
        {
            painting = true;
            paintedAt = env.Now();
            part.InvalidateVisual();
        }

        /// <summary>
        /// The window stands still again, and WPF has to know where: a real move
        /// tells it, one pixel away and back.
        /// </summary>
        public void Settle()
        {
            if (!strayed || source == null) return;
            strayed = false;
            const int only = Win32.SwpNoSize | Win32.SwpNoZOrder | Win32.SwpNoActivate | Win32.SwpNoOwnerZOrder;
            IntPtr before = Win32.EnterPhysical();
            Win32.SetWindowPos(source.Handle, IntPtr.Zero, x + 1, y, 0, 0, only);
            Win32.SetWindowPos(source.Handle, IntPtr.Zero, x, y, 0, 0, only);
            Win32.LeavePhysical(before);
        }

        public void Hide()
        {
            if (!Shown) return;
            Shown = false;
            if (source != null)
                Win32.SetWindowPos(source.Handle, IntPtr.Zero, 0, 0, 0, 0,
                    Win32.SwpHide | Win32.SwpNoMove | Win32.SwpNoSize | Win32.SwpNoZOrder | Win32.SwpNoActivate | Win32.SwpNoOwnerZOrder);
        }

        /// <summary>Above every window that is on top now.</summary>
        public void Raise()
        {
            if (Shown && source != null)
                Win32.SetWindowPos(source.Handle, Win32.Topmost, 0, 0, 0, 0,
                    Win32.SwpNoMove | Win32.SwpNoSize | Win32.SwpNoActivate | Win32.SwpNoOwnerZOrder);
        }

        void Open(int left, int top, int width, int height)
        {
            HwndSourceParameters p = new HwndSourceParameters("Freefall", width, height);
            p.SetPosition(left, top);
            p.WindowStyle = Win32.StylePopup;
            p.ExtendedWindowStyle = Win32.ExNoActivate | Win32.ExToolWindow | Win32.ExTopmost | (TakesClicks ? 0 : Win32.ExTransparent);
            p.UsesPerPixelOpacity = true;
            p.HwndSourceHook = hook;
            source = new HwndSource(p);
            source.CompositionTarget.RenderMode = RenderMode.SoftwareOnly;
            if (!inFrames && env.CanExclude) LeaveOutOfFrames();
            if (Wide) Win32.NotFullScreen(source.Handle);
            source.RootVisual = host;
        }

        /// <summary>
        /// Windows refuses to exclude a window that has the layered style, and WPF
        /// puts the style back whenever it changes, so for one call the style goes
        /// and WPF does not hear about it. The exclusion then holds, painting
        /// included (Demo --selftest reads the window back).
        /// </summary>
        void LeaveOutOfFrames()
        {
            IntPtr hwnd = source.Handle;
            int style = Win32.ExStyle(hwnd);
            styling = true;
            try
            {
                Win32.SetExStyle(hwnd, style & ~Win32.ExLayered);
                if (!Win32.Exclude(hwnd)) Env.Report("exclude from capture", new System.ComponentModel.Win32Exception());
            }
            finally
            {
                Win32.SetExStyle(hwnd, style);
                styling = false;
            }
        }

        IntPtr Hook(IntPtr hwnd, int message, IntPtr wide, IntPtr low, ref bool handled)
        {
            switch (message)
            {
                case Win32.WmStyleChanging:
                    if (styling) handled = true;
                    break;
                case Win32.WmMouseActivate:
                    handled = true;
                    return new IntPtr(3); // MA_NOACTIVATE: the click counts, the window stays in the back
                case Win32.WmClose: // a polite "close every window" to the process is not for these
                case Win32.WmDpiChanged: // Scale does this (Stage reads the displays)
                    handled = true;
                    break;
                case Win32.WmDestroy:
                    if (source != null && source.Handle == hwnd)
                    {
                        source = null; // someone else destroyed it: the next Show makes a new one
                        Shown = false;
                    }
                    break;
                case Win32.WmMouseMove: Tell(Touch.Move, low, false); break;
                case Win32.WmMouseLeave: Tell(Touch.Leave, IntPtr.Zero, false); break;
                case Win32.WmLeftDown:
                case Win32.WmLeftDouble:
                    handled = OwnButtons;
                    Tell(Touch.Down, low, true);
                    break;
                case Win32.WmLeftUp:
                    handled = OwnButtons;
                    Tell(Touch.Up, low, true);
                    break;
                case Win32.WmRightDown:
                case Win32.WmRightUp:
                    handled = OwnButtons;
                    break;
            }
            return IntPtr.Zero;
        }

        void Tell(Touch what, IntPtr low, bool button)
        {
            if (Mouse == null) return;
            int both = unchecked((int)low.ToInt64());
            Point p = new Point(unchecked((short)(both & 0xFFFF)) / Scale, unchecked((short)(both >> 16)) / Scale);
            try { Mouse(what, p, button ? env.Input() : new InputFacts()); }
            catch (Exception e) { Env.Report("mouse", e); }
        }

        void Close()
        {
            HwndSource old = source;
            source = null;
            Shown = false;
            if (old != null) old.Dispose();
        }

        public void Dispose()
        {
            Mouse = null;
            try { Close(); }
            catch (Exception e) { Env.Report("close a window", e); }
        }

        // ---- without windows ----

        // With a window WPF does this.
        void Arrange()
        {
            Size size = new Size(w, h);
            host.Measure(size);
            host.Arrange(new Rect(size));
            host.UpdateLayout();
        }

        /// <summary>What the window shows, for tests and pictures. Physical pixels.</summary>
        public BitmapSource Picture()
        {
            Arrange();
            RenderTargetBitmap b = new RenderTargetBitmap(w, h, 96, 96, PixelFormats.Pbgra32);
            b.Render(host);
            return b;
        }
    }
}

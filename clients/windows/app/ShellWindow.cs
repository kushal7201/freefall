// The frame every window shares: its own title bar, dark or light, out of
// screen captures, inside the work area, and off every screen in tests.

using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shell;

namespace Freefall.App
{
    class ShellWindow : Window
    {
        /// <summary>--test: never on a screen, never in front, not on the taskbar.</summary>
        public static bool Testing;
        const double TestLeft = -20000;

        protected readonly AppState State;
        protected readonly ViewBase View;
        protected IntPtr Handle = IntPtr.Zero;
        static ImageSource icon;

        public ShellWindow(AppState state, string title, ViewBase view, double width, double height, double minWidth, double minHeight)
        {
            State = state;
            View = view;
            Title = title;
            Ui.Name(this, title, "window-" + title.ToLowerInvariant().Replace(" ", "-").Replace("?", ""));
            Width = width;
            Height = height;
            bool resizable = minWidth > 0;
            if (resizable)
            {
                MinWidth = minWidth;
                MinHeight = minHeight;
            }
            ResizeMode = resizable ? ResizeMode.CanResize : ResizeMode.CanMinimize;
            WindowChrome chrome = new WindowChrome();
            chrome.CaptionHeight = 42;
            chrome.CornerRadius = new CornerRadius(0);
            chrome.GlassFrameThickness = new Thickness(0, 0, 0, 1); // keeps the window's shadow
            chrome.ResizeBorderThickness = new Thickness(resizable ? 6 : 0);
            chrome.UseAeroCaptionButtons = false;
            WindowChrome.SetWindowChrome(this, chrome);
            Ui.Paint(this, BackgroundProperty, "Surface");
            Icon = AppIcon;
            Border edge = new Border();
            edge.BorderThickness = new Thickness(1);
            Ui.Paint(edge, Border.BorderBrushProperty, "HairlineStrong");
            edge.Child = view;
            Content = edge;
            ShowActivated = !Testing;
            WindowStartupLocation = WindowStartupLocation.Manual;
            if (Testing)
            {
                ShowInTaskbar = false;
                Left = TestLeft;
                Top = 0;
            }
            else Center();
            StateChanged += delegate
            {
                // A maximized window of this kind reaches past the screen edge by its frame.
                edge.Margin = new Thickness(WindowState == WindowState.Maximized ? 7 : 0);
            };
            Theme.Changed += Repaint;
            State.Changed += StateChange;
            Closed += delegate
            {
                Theme.Changed -= Repaint;
                State.Changed -= StateChange;
            };
        }

        public static ImageSource AppIcon
        {
            get
            {
                if (icon != null) return icon;
                try
                {
                    using (System.IO.Stream s = typeof(ShellWindow).Assembly.GetManifestResourceStream("Freefall.Freefall.ico"))
                        icon = BitmapFrame.Create(s, BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
                }
                catch (Exception e) { Log.Error("read the icon", e); }
                return icon;
            }
        }

        void Center()
        {
            double scale;
            Native.Point at;
            Native.GetCursorPos(out at);
            Native.Rect work = Native.WorkArea(IntPtr.Zero, at, out scale);
            double w = work.Width / scale, h = work.Height / scale;
            Width = Math.Min(Width, w - 16);
            Height = Math.Min(Height, h - 16);
            if (MinHeight > Height) MinHeight = Height;
            if (MinWidth > Width) MinWidth = Width;
            Left = work.Left / scale + (w - Width) / 2;
            Top = work.Top / scale + (h - Height) / 2;
        }

        protected override void OnSourceInitialized(EventArgs e)
        {
            base.OnSourceInitialized(e);
            Handle = new WindowInteropHelper(this).Handle;
            HwndSource source = HwndSource.FromHwnd(Handle);
            if (source != null && source.CompositionTarget != null) source.CompositionTarget.BackgroundColor = Theme.Colour("Surface");
            Native.DressWindow(Handle, Palette.Dark);
            Native.ExcludeFromCapture(Handle, !State.Settings.B("see_freefall"));
            if (Testing) Native.AddExStyle(Handle, Native.ExNoActivate | Native.ExToolWindow);
        }

        void StateChange(Topic topic)
        {
            if ((topic & Topic.Settings) != 0) Native.ExcludeFromCapture(Handle, !State.Settings.B("see_freefall"));
        }

        void Repaint()
        {
            Native.DressWindow(Handle, Palette.Dark);
            HwndSource source = Handle != IntPtr.Zero ? HwndSource.FromHwnd(Handle) : null;
            if (source != null && source.CompositionTarget != null) source.CompositionTarget.BackgroundColor = Theme.Colour("Surface");
            Ui.Repaint(View);
        }

        /// <summary>Shows it, or brings it up when it is open already.</summary>
        public void Present()
        {
            if (!IsVisible) Show();
            if (Testing) return;
            if (WindowState == WindowState.Minimized) WindowState = WindowState.Normal;
            Activate();
            Native.BringToFront(Handle);
        }

        protected override void OnActivated(EventArgs e)
        {
            base.OnActivated(e);
            if (Testing) Log.Line("error in test mode: a window was activated " + (DateTime.Now - System.Diagnostics.Process.GetCurrentProcess().StartTime).TotalMilliseconds + " ms after start, by " + new System.Diagnostics.StackTrace().ToString().Replace("\r\n", " < ")); // the test looks for this
        }

        protected override void OnPreviewKeyDown(KeyEventArgs e)
        {
            if (e.Key == Key.Escape && View.CloseOpenList()) e.Handled = true;
            base.OnPreviewKeyDown(e);
        }

        /// <summary>The title, and buttons to minimize and close. Dragging it moves the window.</summary>
        public static Grid TitleBar(string title, UIElement left)
        {
            Grid g = new Grid();
            g.Height = 42;
            StackPanel words = Ui.Row();
            words.Margin = new Thickness(18, 0, 0, 0);
            words.VerticalAlignment = VerticalAlignment.Center;
            if (left != null) words.Children.Add(left);
            if (title != null) words.Children.Add(Ui.Line(title, Theme.Body, "Ink2", true));
            g.Children.Add(words);
            Button min = Ui.IconButton(Glyphs.Minimize, "Minimize", "window-minimize", null),
                   close = Ui.IconButton(Glyphs.Close, "Close", "window-close", null);
            min.Content = new Icon(Glyphs.Minimize, 10, "Ink2");
            close.Content = new Icon(Glyphs.Close, 10, "Ink2");
            min.Click += delegate { Window w = GetWindow(g); if (w != null) w.WindowState = WindowState.Minimized; };
            close.Click += delegate { Window w = GetWindow(g); if (w != null) w.Close(); };
            StackPanel buttons = Ui.Row(min, close);
            buttons.HorizontalAlignment = HorizontalAlignment.Right;
            buttons.Margin = new Thickness(0, 0, 6, 0);
            g.Children.Add(buttons);
            Clickable(min);
            Clickable(close);
            return g;
        }

        /// <summary>A control that sits in the title bar takes clicks instead of dragging the window.</summary>
        public static void Clickable(IInputElement e) { WindowChrome.SetIsHitTestVisibleInChrome(e, true); }

        /// <summary>Tooltips and menus are windows of their own: keep them out of captures too.</summary>
        public static void GuardPopups(AppState state)
        {
            RoutedEventHandler opened = delegate(object sender, RoutedEventArgs e)
            {
                HwndSource s = PresentationSource.FromVisual((Visual)sender) as HwndSource;
                if (s != null) Native.ExcludeFromCapture(s.Handle, !state.Settings.B("see_freefall"));
            };
            EventManager.RegisterClassHandler(typeof(ToolTip), System.Windows.Controls.ToolTip.OpenedEvent, opened);
            EventManager.RegisterClassHandler(typeof(ContextMenu), System.Windows.Controls.ContextMenu.OpenedEvent, opened);
        }
    }
}

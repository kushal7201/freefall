// A timer is over: a small card in the corner and a sound. It never takes the
// focus, and goes away by itself.

using System;
using System.IO;
using System.Media;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;

namespace Freefall.App
{
    sealed class ToastView : ViewBase
    {
        public const double Wide = 340;

        public ToastView(string label, double seconds, Action again, Action dismiss)
        {
            Width = Wide;
            string what = label.Trim().Length > 0 ? label.Trim() : "Timer";
            TextBlock title = Ui.Text("Time is up", 15, "Ink", true), text = Ui.Text(Words(what, seconds), Theme.Body, "Ink2");
            Ui.Name(title, "Time is up. " + text.Text, "toast-title");
            Ui.Live(title, true);
            Button five = Ui.Button("Secondary", "5 more minutes", "toast-again", again), close = Ui.Button("Primary", "OK", "toast-ok", dismiss);
            Border tile = new Border();
            tile.Width = tile.Height = 40;
            tile.CornerRadius = new CornerRadius(20);
            tile.VerticalAlignment = VerticalAlignment.Top;
            Ui.Paint(tile, Border.BackgroundProperty, "CanopySoft");
            tile.Child = new Icon(Glyphs.Clock, 18, "Accent");
            DockPanel d = new DockPanel();
            DockPanel.SetDock(tile, Dock.Left);
            d.Children.Add(tile);
            StackPanel buttons = Ui.Row(close, Ui.At(five, 8, 0, 0, 0));
            d.Children.Add(Ui.At(Ui.Column(title, Ui.At(text, 0, 2, 0, 0), Ui.At(buttons, 0, 12, 0, 0)), 14, 0, 0, 0));
            Border edge = new Border();
            edge.BorderThickness = new Thickness(1);
            edge.Padding = new Thickness(16, 14, 16, 15);
            Ui.Paint(edge, Border.BorderBrushProperty, "HairlineStrong");
            edge.Child = d;
            Children.Add(edge);
            Loaded += delegate { Ui.Announce(title); };
        }

        internal static string Words(string label, double seconds)
        {
            if (seconds <= 0) return label;
            string length = seconds < 60 ? Count(seconds, "second") : seconds < 3600 ? Count(Math.Round(seconds / 60, 1), "minute") : Count(Math.Round(seconds / 3600, 1), "hour");
            return label + ", " + length;
        }

        static string Count(double n, string unit)
        {
            return n.ToString("0.#", System.Globalization.CultureInfo.InvariantCulture) + " " + unit + (n == 1 ? "" : "s");
        }
    }

    sealed class ToastWindow : Window
    {
        const double ShownSeconds = 30, Gap = 12;
        readonly DispatcherTimer end = new DispatcherTimer(DispatcherPriority.Background);
        readonly bool hideFromCapture;
        static SoundPlayer player;

        public ToastWindow(AppState state, string label, double seconds, Window beside)
        {
            Title = "Freefall timer";
            Ui.Name(this, Title, "window-toast");
            hideFromCapture = !state.Settings.B("see_freefall");
            WindowStyle = WindowStyle.None;
            ResizeMode = ResizeMode.NoResize;
            ShowInTaskbar = false;
            ShowActivated = false;
            Topmost = true;
            SizeToContent = SizeToContent.Height;
            Width = ToastView.Wide;
            Ui.Paint(this, BackgroundProperty, "Surface");
            Content = new ToastView(label, seconds, delegate { Close(); state.Ask("set a timer for 5 minutes"); }, Close);
            WindowStartupLocation = WindowStartupLocation.Manual;
            Left = -20000;
            Top = 0;
            Loaded += delegate { if (!ShellWindow.Testing) Place(beside); };
            end.Interval = TimeSpan.FromSeconds(ShownSeconds);
            end.Tick += delegate { if (!IsMouseOver) Close(); };
            end.Start();
            Closed += delegate { end.Stop(); };
        }

        protected override void OnSourceInitialized(EventArgs e)
        {
            base.OnSourceInitialized(e);
            IntPtr handle = new WindowInteropHelper(this).Handle;
            Native.AddExStyle(handle, Native.ExNoActivate | Native.ExToolWindow);
            Native.DressWindow(handle, Palette.Dark);
            Native.ExcludeFromCapture(handle, hideFromCapture);
        }

        /// <summary>The corner above the clock, or next to the panel when that is there.</summary>
        void Place(Window beside)
        {
            double scale;
            Native.Rect work = Native.WorkArea(IntPtr.Zero, new Native.Point(), out scale);
            double x = work.Right / scale - ActualWidth - Gap, y = work.Bottom / scale - ActualHeight - Gap;
            if (beside != null && beside.IsVisible && beside.WindowState != WindowState.Minimized
                && beside.Left < x + ActualWidth && beside.Left + beside.ActualWidth > x && beside.Top < y + ActualHeight && beside.Top + beside.ActualHeight > y)
            {
                double left = beside.Left - ActualWidth - Gap;
                if (left >= work.Left / scale) x = left;
                else y = work.Top / scale + Gap;
            }
            Left = x;
            Top = y;
        }

        public static void Sound()
        {
            if (ShellWindow.Testing) return;
            try
            {
                string file = Path.Combine(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "Media"), "Windows Notify Calendar.wav");
                if (File.Exists(file))
                {
                    player = new SoundPlayer(file); // kept, or it would stop when collected
                    player.Play();
                }
                else SystemSounds.Exclamation.Play();
            }
            catch (Exception e) { Log.Error("play the timer sound", e); }
        }
    }
}

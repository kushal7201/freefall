// The icon by the clock: left click opens and hides the panel, right click has
// the menu. Windows' own menu, so it closes, scales and reads out by itself.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using Forms = System.Windows.Forms;

namespace Freefall.App
{
    interface ITrayHost
    {
        void TogglePanel();
        void OpenPanel();
        void OpenSettings(string pane);
        void OpenHelp();
        void Quit();
    }

    sealed class Tray : IDisposable
    {
        readonly AppState state;
        readonly Forms.NotifyIcon icon = new Forms.NotifyIcon();
        readonly Forms.MenuItem live, stop;
        readonly Dictionary<string, Forms.MenuItem> modes = new Dictionary<string, Forms.MenuItem>();
        IntPtr handle = IntPtr.Zero;
        string drawn = "";

        public Tray(AppState state, ITrayHost host)
        {
            this.state = state;
            Forms.MenuItem open = new Forms.MenuItem("Open Freefall", delegate { host.OpenPanel(); });
            open.DefaultItem = true;
            live = new Forms.MenuItem("Hands-free", delegate { state.SetLive(!state.Live); });
            stop = new Forms.MenuItem("Stop", delegate { state.Stop(); });
            Forms.MenuItem mode = new Forms.MenuItem("Mode");
            foreach (string m in new[] { "dry-run", "background", "drive", "guide" })
            {
                string id = m;
                Forms.MenuItem i = new Forms.MenuItem(Modes.Title(m), delegate { state.Set("mode", id); });
                i.RadioCheck = true;
                modes[m] = i;
                mode.MenuItems.Add(i);
            }
            Forms.ContextMenu menu = new Forms.ContextMenu(new[]
            {
                open, live, stop, mode, new Forms.MenuItem("-"),
                new Forms.MenuItem("What can I say?", delegate { host.OpenHelp(); }),
                new Forms.MenuItem("Settings", delegate { host.OpenSettings(null); }),
                new Forms.MenuItem("-"), new Forms.MenuItem("Quit Freefall", delegate { host.Quit(); })
            });
            menu.Popup += delegate { Native.DarkMenus(Palette.Dark); Check(); };
            icon.ContextMenu = menu;
            icon.MouseClick += delegate(object s, Forms.MouseEventArgs e) { if (e.Button == Forms.MouseButtons.Left) host.TogglePanel(); };
            icon.BalloonTipClicked += delegate { host.OpenPanel(); };
            Native.DarkMenus(Palette.Dark);
            Draw(Topic.All);
            icon.Visible = true;
            state.Changed += Draw;
        }

        void Check()
        {
            live.Checked = state.Live;
            stop.Enabled = state.Current != null || state.Activity != "idle" || state.Live;
            foreach (KeyValuePair<string, Forms.MenuItem> m in modes)
            {
                m.Value.Checked = state.Settings.S("mode") == m.Key;
                m.Value.Enabled = m.Key != "drive" || state.Settings.B("drive_allowed");
            }
        }

        void Draw(Topic topics)
        {
            if ((topics & (Topic.Activity | Topic.Connection | Topic.Live | Topic.Settings | Topic.Consent)) == 0) return;
            string dot, word = state.Status(out dot), key = state.Settings.S("talk_key");
            string tip = "Freefall: " + word + (key.Length > 0 ? ". Hold " + Keys.Words(key) + " to talk." : ".");
            icon.Text = tip.Length > 63 ? tip.Substring(0, 63) : tip; // Windows' limit
            bool mic = state.Live || state.Talking || state.Activity == "listening";
            string look = (dot == "Cutaway" ? "red" : dot == "Hold" && state.Activity != "idle" ? "amber" : "orange") + (mic ? " mic" : "");
            if (look == drawn) return;
            drawn = look;
            IntPtr old = handle;
            handle = Drop(Forms.SystemInformation.SmallIconSize.Width, look);
            icon.Icon = System.Drawing.Icon.FromHandle(handle);
            if (old != IntPtr.Zero) Native.DestroyIcon(old);
        }

        /// <summary>The Drop in its state's colour; with the microphone open, a white eye in it.</summary>
        static IntPtr Drop(int size, string look)
        {
            using (Bitmap b = new Bitmap(size, size, System.Drawing.Imaging.PixelFormat.Format32bppArgb))
            {
                using (Graphics g = Graphics.FromImage(b)) Paint(g, size, look);
                return b.GetHicon();
            }
        }

        internal static void Paint(Graphics g, int size, string look)
        {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.HighQuality;
            float k = size / 23.4f; // the shape fills the icon: it spans 3 to 25 of its box of 28
            g.ScaleTransform(k, k);
            g.TranslateTransform(-2.3f, -2.3f);
            int[] c = look.StartsWith("red") ? new[] { 0xFF8399, 0xE3365A } : look.StartsWith("amber") ? new[] { 0xFFD067, 0xE09A00 } : new[] { 0xFF8F61, 0xE9501F };
            using (GraphicsPath p = new GraphicsPath())
            using (LinearGradientBrush fill = new LinearGradientBrush(new PointF(3, 3), new PointF(25, 25), Colour(c[0]), Colour(c[1])))
            {
                p.AddLine(3, 3, 18.43f, 7.34f);
                p.AddArc(7, 7, 18, 18, -74.3f, 238.6f);
                p.CloseFigure();
                g.FillPath(fill, p);
            }
            if (look.EndsWith("mic")) g.FillEllipse(Brushes.White, 12.4f, 12.4f, 7.2f, 7.2f);
        }

        static Color Colour(int rgb) { return Color.FromArgb(rgb >> 16, rgb >> 8 & 255, rgb & 255); }

        public void Hint(string title, string text)
        {
            icon.ShowBalloonTip(8000, title, text, Forms.ToolTipIcon.None);
        }

        public void Dispose()
        {
            state.Changed -= Draw;
            icon.Visible = false;
            icon.Dispose();
            if (handle != IntPtr.Zero) Native.DestroyIcon(handle);
            handle = IntPtr.Zero;
        }
    }
}

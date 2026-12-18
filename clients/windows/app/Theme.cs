// The colours as brushes (from Palette in Contract.cs, plus the darker or
// lighter text versions that reach 4.5:1), type sizes, and following the
// Windows app theme and high contrast.

using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Markup;
using System.Windows.Media;
using Microsoft.Win32;

namespace Freefall.App
{
    static class Theme
    {
        public static readonly FontFamily Sans = new FontFamily("Segoe UI");
        public static readonly FontFamily Mono = new FontFamily("Cascadia Mono, Consolas");
        public static readonly FontFamily Icons = new FontFamily("Segoe MDL2 Assets");

        public const double Title = 21, Headline = 14, Body = 13, Callout = 12, Caption = 11.5;

        static ResourceDictionary brushes;
        static bool contrast;

        /// <summary>After the brushes changed. Drawn controls repaint (Ui.Repaint); the rest follows by itself.</summary>
        public static event Action Changed;

        /// <summary>Styles and brushes into the application. `dark` null follows Windows.</summary>
        public static void Start(Application app, bool? dark)
        {
            Palette.Dark = dark ?? WindowsIsDark();
            contrast = !dark.HasValue && SystemParameters.HighContrast;
            brushes = new ResourceDictionary();
            Fill();
            app.Resources.MergedDictionaries.Add(brushes);
            using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream("Freefall.Styles.xaml"))
                app.Resources.MergedDictionaries.Add((ResourceDictionary)XamlReader.Load(s));
        }

        public static void Use(bool dark)
        {
            if (Palette.Dark == dark && !contrast) return;
            Palette.Dark = dark;
            contrast = false;
            Fill();
            Action changed = Changed;
            if (changed != null) changed();
        }

        /// <summary>Windows said something about colours changed.</summary>
        public static void Refresh()
        {
            bool dark = WindowsIsDark(), high = SystemParameters.HighContrast;
            if (dark == Palette.Dark && high == contrast && !high) return;
            Palette.Dark = dark;
            contrast = high;
            Fill();
            Action changed = Changed;
            if (changed != null) changed();
        }

        /// <summary>Settings > Personalization > Colors > app mode. Light when Windows does not say.</summary>
        static bool WindowsIsDark()
        {
            try
            {
                object v = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                    "AppsUseLightTheme", 1);
                return v is int && (int)v == 0;
            }
            catch (System.Security.SecurityException) { return false; }
            catch (IOException) { return false; }
        }

        static Color Pair(int light, int dark) { return Palette.Hex(Palette.Dark ? dark : light); }

        /// <summary>Every colour by name, for the theme in use.</summary>
        public static Dictionary<string, Color> Colours()
        {
            Dictionary<string, Color> c = new Dictionary<string, Color>();
            Color ink = Palette.Ink;
            // Text. Every one is at least 4.5:1 on Surface, Sunken, Card, Raised and Selected (Check.cs).
            c["Ink"] = ink;
            c["Ink2"] = Pair(0x50555F, 0xB0B5C1);
            c["Ink3"] = Pair(0x646974, 0x9CA2AF);
            c["Accent"] = Pair(0xB33A10, 0xFF9A78);
            c["HoldText"] = Pair(0x835400, 0xFFBB2E);
            c["CutawayText"] = Pair(0xBE1B40, 0xFF8399);
            c["OkText"] = Pair(0x11704A, 0x4FD39A);
            c["InfoText"] = Pair(0x1D5BBC, 0x8FB8FF);
            c["OnAction"] = Colors.White;
            // Places
            c["Surface"] = Palette.Surface;
            c["Sunken"] = Palette.SurfaceSunken;
            c["Card"] = Pair(0xF7F8FA, 0x24272F);
            c["Raised"] = Pair(0xFFFFFF, 0x2D313B);
            c["FieldFill"] = Pair(0xFFFFFF, 0x15171C);
            c["Selected"] = Pair(0xFFEDE5, 0x40291F);
            c["Hover"] = Palette.Fade(ink, 0.07);
            c["Pressed"] = Palette.Fade(ink, 0.13);
            c["Hairline"] = Palette.Hairline;
            c["HairlineStrong"] = Palette.HairlineStrong;
            c["SwitchOff"] = Palette.Fade(ink, Palette.Dark ? 0.24 : 0.20);
            c["ScrollThumb"] = Palette.Fade(ink, 0.24);
            // Marks: never text, and never the only sign of something
            c["Canopy"] = Palette.Canopy;
            c["CanopyHi"] = Palette.CanopyHi;
            c["CanopyDeep"] = Palette.CanopyDeep;
            c["CanopySoft"] = Palette.CanopySoft;
            c["Hold"] = Palette.Hold;
            c["HoldSoft"] = Palette.Fade(Palette.Hold, Palette.Dark ? 0.14 : 0.12);
            c["Cutaway"] = Palette.Cutaway;
            c["CutawaySoft"] = Palette.Fade(Palette.Cutaway, Palette.Dark ? 0.14 : 0.10);
            c["Landed"] = Palette.Landed;
            c["Sky"] = Palette.Sky;
            c["Focus"] = Pair(0xC93C12, 0xFF9A78);
            // The main button: white on it is 4.5:1 in every state
            c["Action"] = Palette.Hex(0xC93C12);
            c["ActionHover"] = Palette.Hex(0xB83610);
            c["ActionPressed"] = Palette.Hex(0x9E2D0C);
            if (contrast) HighContrast(c);
            return c;
        }

        static void HighContrast(Dictionary<string, Color> c)
        {
            foreach (string k in new[] { "Ink", "Ink2", "Ink3", "Accent", "HoldText", "CutawayText", "OkText", "InfoText", "Hairline",
                "HairlineStrong", "SwitchOff", "ScrollThumb" }) c[k] = SystemColors.WindowTextColor;
            foreach (string k in new[] { "Surface", "Sunken", "Card", "Raised", "FieldFill" }) c[k] = SystemColors.WindowColor;
            foreach (string k in new[] { "Action", "ActionHover", "ActionPressed", "Focus", "Canopy" }) c[k] = SystemColors.HighlightColor;
            c["OnAction"] = SystemColors.HighlightTextColor;
            c["Selected"] = SystemColors.WindowColor;
            c["Hover"] = c["Pressed"] = Palette.Fade(SystemColors.HighlightColor, 0.35);
        }

        static void Fill()
        {
            foreach (KeyValuePair<string, Color> pair in Colours())
            {
                SolidColorBrush b = new SolidColorBrush(pair.Value);
                b.Freeze();
                brushes[pair.Key] = b;
            }
        }

        /// <summary>For drawing code. Elements use Ui.Paint, which follows changes.</summary>
        public static SolidColorBrush Brush(string key)
        {
            return (SolidColorBrush)brushes[key];
        }

        public static Color Colour(string key) { return Brush(key).Color; }

        // ---- contrast, checked by Check.cs ----

        public static double Contrast(Color text, Color on)
        {
            double a = Luminance(text), b = Luminance(on);
            return (Math.Max(a, b) + 0.05) / (Math.Min(a, b) + 0.05);
        }

        static double Luminance(Color c)
        {
            return 0.2126 * Channel(c.R) + 0.7152 * Channel(c.G) + 0.0722 * Channel(c.B);
        }

        static double Channel(byte v)
        {
            double c = v / 255.0;
            return c <= 0.03928 ? c / 12.92 : Math.Pow((c + 0.055) / 1.055, 2.4);
        }
    }
}

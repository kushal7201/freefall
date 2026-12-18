// What the parts of the Windows app share: the colours, and the one interface
// between the app's windows (panel, settings) and everything it shows on the
// screen outside them (the companion, the confirmation, drawings, answers).
// The messages between the app and the engine are in ../APP.md.
//
// C# 5 only: the app is compiled by the csc.exe that is part of Windows.

using System;
using System.Collections.Generic;
using System.Windows.Media;

namespace Freefall
{
    /// <summary>Colours, the same values as the Mac app (Theme.swift).</summary>
    public static class Palette
    {
        /// <summary>Follows the Windows app theme; set once at start and when it changes.</summary>
        public static bool Dark = true;

        public static Color Canopy { get { return Pick(0xFF6233, 0xFF7246); } }
        public static Color CanopyHi { get { return Pick(0xFF8F61, 0xFF9C73); } }
        public static Color CanopyDeep { get { return Pick(0xE34A1C, 0xF0582B); } }
        public static Color CanopySoft { get { return Fade(Canopy, Dark ? 0.16 : 0.12); } }
        public static Color Sky { get { return Pick(0x5E9BFF, 0x7EAFFF); } }
        public static Color Hold { get { return Pick(0xF2A600, 0xFFBB2E); } }
        public static Color HoldDeep { get { return Pick(0xD48A00, 0xE8A010); } }
        public static Color Cutaway { get { return Pick(0xE3365A, 0xFF5577); } }
        public static Color Landed { get { return Pick(0x1FA971, 0x38C98B); } }
        public static Color Ink { get { return Pick(0x15171C, 0xF3F4F7); } }
        public static Color Ink2 { get { return Pick(0x5A606C, 0xA4A9B5); } }
        public static Color Ink3 { get { return Pick(0x8C919C, 0x6D7380); } }
        public static Color Hairline { get { return Fade(Pick(0x15171C, 0xFFFFFF), Dark ? 0.09 : 0.10); } }
        public static Color HairlineStrong { get { return Fade(Pick(0x15171C, 0xFFFFFF), 0.16); } }
        public static Color Surface { get { return Pick(0xFFFFFF, 0x1D1F26); } }
        public static Color SurfaceSunken { get { return Pick(0xF2F3F5, 0x15171C); } }

        public static Color Hex(int rgb)
        {
            return Color.FromRgb((byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
        }

        public static Color Fade(Color c, double alpha)
        {
            return Color.FromArgb((byte)Math.Round(255 * alpha), c.R, c.G, c.B);
        }

        static Color Pick(int light, int dark)
        {
            return Hex(Dark ? dark : light);
        }
    }

    /// <summary>The user's choices about what Freefall shows on the screen.</summary>
    public sealed class OverlaySettings
    {
        /// <summary>Show the companion.</summary>
        public bool ShowBuddy = true;
        /// <summary>It follows the pointer while idle; off: it is hidden while idle.</summary>
        public bool FollowCursor = true;
        /// <summary>"slow", "normal" or "fast": how it flies.</summary>
        public string PointerSpeed = "normal";
        /// <summary>The model may draw on the screen.</summary>
        public bool Draw = true;
        /// <summary>Let the model see Freefall's own windows (the companion, pills, panel) in frames.</summary>
        public bool LetModelSeeFreefall = false;
        /// <summary>Drawings are in the frames.</summary>
        public bool DrawingsVisible = true;
        /// <summary>No movement beyond what is needed (Windows: Show animations off).</summary>
        public bool ReduceMotion = false;
    }

    /// <summary>
    /// Everything Freefall shows outside its own windows. Every member is called
    /// and raised on the UI thread. Coordinates are global physical pixels.
    /// </summary>
    public interface IOverlay : IDisposable
    {
        void Apply(OverlaySettings settings);

        /// <summary>`activity`: idle, listening, thinking, working, waiting, paused, error, done.</summary>
        void Activity(string state, string text);
        /// <summary>`level`: microphone level, 0 to 1.</summary>
        void Level(double value);
        /// <summary>`fly`: go to a point. why: preview, act or point.</summary>
        void Fly(double x, double y, string label, string why);
        /// <summary>`home`: back to the pointer.</summary>
        void Home();
        /// <summary>A short reply, in a bubble next to the companion.</summary>
        void Say(string text);

        /// <summary>`confirm`: ask, with Allow and Cancel and the seconds left.</summary>
        void Confirm(string id, string text, string detail, double seconds);
        /// <summary>`confirm_end`: take the question away.</summary>
        void ConfirmEnd(string id);

        /// <summary>`draw`: the whole event, as parsed from the engine's line.</summary>
        void Draw(IDictionary<string, object> ev);
        /// <summary>Esc, or Clear drawings.</summary>
        void ClearDrawings();

        /// <summary>The user answered a confirmation: its id, and whether they allowed it.</summary>
        event Action<string, bool> Answered;
        /// <summary>The stop button of the companion's pill.</summary>
        event Action StopClicked;
        /// <summary>The user cleared, dismissed, paused or resumed drawings: kind and the drawings' ids.</summary>
        event Action<string, string[]> DrawEvent;
        /// <summary>The user clicked the companion.</summary>
        event Action Clicked;
    }
}

// Stands in for the companion when the overlay is not part of the build, and
// in --test and --shots, where nothing may appear on the screen.

using System;
using System.Collections.Generic;

namespace Freefall.App
{
    sealed class NullOverlay : IOverlay
    {
        public void Apply(OverlaySettings settings) { }
        public void Activity(string state, string text) { }
        public void Level(double value) { }
        public void Fly(double x, double y, string label, string why) { }
        public void Home() { }
        public void Say(string text) { }
        public void Confirm(string id, string text, string detail, double seconds) { }
        public void ConfirmEnd(string id) { }
        public void Draw(IDictionary<string, object> ev) { }
        public void ClearDrawings() { }
        public void Dispose() { }

        public event Action<string, bool> Answered { add { } remove { } }
        public event Action StopClicked { add { } remove { } }
        public event Action<string, string[]> DrawEvent { add { } remove { } }
        public event Action Clicked { add { } remove { } }

        /// <summary>The real one. build.ps1 sets OVERLAY when the Overlay folder is part of the build.</summary>
        public static IOverlay Find()
        {
#if OVERLAY
            try
            {
                Freefall.OnScreen.Env.Problem = Log.Error;
                return new Freefall.Overlay();
            }
            catch (Exception e) { Log.Error("start the overlay", e); }
#else
            Log.Line("this build has no overlay: the companion is not shown");
#endif
            return new NullOverlay();
        }
    }
}

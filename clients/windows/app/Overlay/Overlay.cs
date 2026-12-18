// Everything Freefall shows on the screen outside its own windows: the
// companion with its pill and bubble, the confirmation, drawings and the
// answer card. The contract is IOverlay (../Contract.cs) and the events in
// ../../APP.md; the work is in Stage.cs.
//
// Nothing that goes wrong in here reaches the app: it is told to
// Freefall.OnScreen.Env.Problem and the trace, and the rest goes on.

using System;
using System.Collections.Generic;
using System.Windows.Threading;
using Freefall.OnScreen;

namespace Freefall
{
    public sealed class Overlay : IOverlay
    {
        readonly Dispatcher home = Dispatcher.CurrentDispatcher;
        readonly Stage stage;

        public Overlay() : this(Env.Live()) { }

        internal Overlay(Env env)
        {
            stage = new Stage(env);
            stage.Answered = delegate(string id, bool yes) { Action<string, bool> e = Answered; if (e != null) e(id, yes); };
            stage.StopClicked = delegate { Action e = StopClicked; if (e != null) e(); };
            stage.DrawEvent = delegate(string kind, string[] ids) { Action<string, string[]> e = DrawEvent; if (e != null) e(kind, ids); };
            stage.Clicked = delegate { Action e = Clicked; if (e != null) e(); };
        }

        internal Stage Stage { get { return stage; } }

        public event Action<string, bool> Answered;
        public event Action StopClicked;
        public event Action<string, string[]> DrawEvent;
        public event Action Clicked;

        public void Apply(OverlaySettings settings) { Do("apply", delegate { stage.Apply(settings); }); }
        public void Activity(string state, string text) { Do("activity", delegate { stage.Activity(state, text); }); }
        public void Level(double value) { Do("level", delegate { stage.Level(value); }); }
        public void Fly(double x, double y, string label, string why) { Do("fly", delegate { stage.Fly(x, y, label, why); }); }
        public void Home() { Do("home", delegate { stage.Home(); }); }
        public void Say(string text) { Do("say", delegate { stage.Say(text); }); }
        public void Confirm(string id, string text, string detail, double seconds) { Do("confirm", delegate { stage.Confirm(id, text, detail, seconds); }); }
        public void ConfirmEnd(string id) { Do("confirm end", delegate { stage.ConfirmEnd(id); }); }
        public void Draw(IDictionary<string, object> ev) { Do("draw", delegate { stage.Draw(ev); }); }
        public void ClearDrawings() { Do("clear", delegate { stage.ClearDrawings(); }); }
        public void Dispose() { Do("dispose", delegate { stage.Dispose(); }); }

        // The contract says every call is on the UI thread. One that is not is put there.
        void Do(string what, Action order)
        {
            if (!home.CheckAccess())
            {
                home.BeginInvoke(DispatcherPriority.Normal, new Action(delegate { Do(what, order); }));
                return;
            }
            if (stage.Disposed) return;
            try { order(); }
            catch (Exception e) { Env.Report(what, e); }
        }
    }
}

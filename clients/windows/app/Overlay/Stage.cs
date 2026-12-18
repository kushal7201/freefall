// Puts everything on the screen: takes the orders, keeps the time, and shows
// each part in windows of its own (Pane.cs).
//
// Orders only change the model and ask for the next step, so any number of
// them costs one picture. One timer drives all of it, with the interval the
// parts ask for: a frame while something moves, a look at the pointer a few
// times a second while the companion follows it, the next fade or none.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;

namespace Freefall.OnScreen
{
    /// <summary>What the layer needs from outside: the real screen, or a test's.</summary>
    sealed class Env
    {
        /// <summary>Seconds that only go up.</summary>
        public Func<double> Now;
        public Func<Point> Cursor;
        public Func<List<Display>> Displays;
        public Func<InputFacts> Input;
        /// <summary>Runs something after the message that is handled now.</summary>
        public Action<Action> Post;
        /// <summary>False: no window is made and the caller steps (pictures and tests).</summary>
        public bool Windows;
        /// <summary>This Windows leaves windows out of captures (10, version 2004). Older ones would paint a black box.</summary>
        public bool CanExclude;

        public static Env Live()
        {
            Env e = new Env();
            Stopwatch clock = Stopwatch.StartNew();
            Dispatcher here = Dispatcher.CurrentDispatcher;
            e.Now = delegate { return clock.Elapsed.TotalSeconds; };
            e.Cursor = Win32.Cursor;
            e.Displays = Win32.Displays;
            e.Input = Win32.ReadInput;
            e.Post = delegate(Action a) { here.BeginInvoke(DispatcherPriority.Normal, a); };
            e.Windows = true;
            e.CanExclude = Win32.Build() >= 19041;
            return e;
        }

        /// <summary>Told about errors that were kept in. The app can point it at its log.</summary>
        public static Action<string, Exception> Problem = null;
        static readonly Dictionary<string, DateTime> told = new Dictionary<string, DateTime>();

        /// <summary>An error that must not reach the app. The same one at most every ten seconds.</summary>
        public static void Report(string what, Exception e)
        {
            DateTime last;
            if (told.TryGetValue(what, out last) && DateTime.UtcNow - last < TimeSpan.FromSeconds(10)) return;
            told[what] = DateTime.UtcNow;
            Trace.WriteLine("overlay: " + what + ": " + e);
            Action<string, Exception> problem = Problem;
            if (problem != null) problem("overlay " + what, e);
        }
    }

    sealed class Stage : IDisposable
    {
        // From the bottom up. The companion is over the drawings, a question over all.
        const int PictureLayer = 0, HitLayer = 1, CardShadeLayer = 2, CardLayer = 3, PillLayer = 4, BubbleLayer = 5, DropLayer = 6, PadLayer = 7,
            AskShadeLayer = 8, AskLayer = 9;
        const double CloseStays = 0.8, EmptyStays = 2, PillFade = 0.12;
        const int MostCards = 3;

        /// <summary>The windows with the drawings of one display.</summary>
        sealed class Wall
        {
            public Display Display;
            public Pane Pictures, Hits;
            public Easel Easel, Targets;
            public double EmptySince = -1;

            public void Dispose()
            {
                Pictures.Dispose();
                Hits.Dispose();
            }
        }

        sealed class Card
        {
            public Drawing Drawing;
            public AnswerView View;
            public Pane Shade, Pane;
            public Rect At;
            public double Scale;
            /// <summary>There is more text than the view shows.</summary>
            public bool Behind;
            public double WrittenAt;
        }

        public Action<string, bool> Answered;
        public Action StopClicked, Clicked;
        public Action<string, string[]> DrawEvent;

        readonly Env env;
        readonly Buddy buddy = new Buddy();
        readonly Board board = new Board();
        readonly Dictionary<Drawing, Laid> laid = new Dictionary<Drawing, Laid>();
        readonly List<Wall> walls = new List<Wall>();
        readonly List<Card> cards = new List<Card>();
        OverlaySettings settings = new OverlaySettings();
        List<Display> displays = new List<Display>();
        Point pointer;
        bool applied, lookAgain = true, disposed, restack, dark;

        public Stage(Env env)
        {
            this.env = env;
            dark = Palette.Dark;
            dropSheet = new Sheet(PaintDrop);
            pillSheet = new Sheet(PaintPill);
            bubbleSheet = new Sheet(PaintBubble);
            stopSheet = new Sheet(PaintStop);
            bodySheet = new Sheet(PaintBody);
            stopSheet.Cursor = bodySheet.Cursor = Cursors.Hand;
            drop = new Pane(env, DropLayer, false, dropSheet);
            // The moving part apart, so that the light over the words paints nothing else again.
            pillLive = new Sheet(PaintPillLive);
            Grid both = new Grid();
            both.Children.Add(pillSheet);
            both.Children.Add(pillLive);
            pill = new Pane(env, PillLayer, false, both);
            bubble = new Pane(env, BubbleLayer, false, bubbleSheet);
            stopPad = new Pane(env, PadLayer, true, stopSheet);
            bodyPad = new Pane(env, PadLayer, true, bodySheet);
            drop.Light = pill.Light = bubble.Light = true;
            stopPad.Mouse = OnStop;
            bodyPad.Mouse = OnBody;
            AutomationProperties.SetLiveSetting(pillSheet, AutomationLiveSetting.Polite);
            AutomationProperties.SetName(stopSheet, "Stop");
            Wake();
        }

        // ---- time ----

        HwndSource ears;
        int armed;
        static readonly IntPtr TimerId = new IntPtr(1);

        /// <summary>
        /// Something changed: step after the orders that already wait. Posted, not
        /// timed: Windows sends timer messages only when nothing else is to do.
        /// </summary>
        void Wake()
        {
            if (!env.Windows || disposed || waking) return;
            waking = true;
            env.Post(delegate
            {
                waking = false;
                Tick();
            });
        }

        bool waking;

        void Arm(double seconds)
        {
            if (!env.Windows || disposed) return;
            if (ears == null) Listen();
            int ms = double.IsInfinity(seconds) ? 0 : (int)Math.Min(3600000, Math.Max(10, Math.Ceiling(seconds * 1000)));
            if (ms == armed) return;
            armed = ms;
            if (ms == 0) Win32.KillTimer(ears.Handle, TimerId);
            else Win32.SetTimer(ears.Handle, TimerId, ms, IntPtr.Zero);
        }

        // A window that is never shown, for the timer and the news about displays.
        void Listen()
        {
            IntPtr before = Win32.EnterPhysical();
            try
            {
                HwndSourceParameters p = new HwndSourceParameters("Freefall overlay", 0, 0);
                p.WindowStyle = Win32.StylePopup;
                p.ExtendedWindowStyle = Win32.ExToolWindow | Win32.ExNoActivate;
                p.HwndSourceHook = Hear;
                ears = new HwndSource(p);
            }
            finally { Win32.LeavePhysical(before); }
        }

        IntPtr Hear(IntPtr hwnd, int message, IntPtr wide, IntPtr low, ref bool handled)
        {
            switch (message)
            {
                case Win32.WmTimer:
                    if (wide != TimerId) break;
                    handled = true;
                    Tick();
                    break;
                case Win32.WmDisplayChange:
                case Win32.WmSettingChange:
                case Win32.WmDpiChanged:
                    DisplaysChanged();
                    break;
                case Win32.WmClose:
                    handled = true;
                    break;
            }
            return IntPtr.Zero;
        }

        void Tick()
        {
            if (disposed) return;
            double next = 1;
            try { next = Step(); }
            catch (Exception e) { Env.Report("step", e); }
            Arm(next);
        }

        /// <summary>Brings everything up to now. Seconds until the next call is needed; infinity for none.</summary>
        public double Step()
        {
            if (disposed) return double.PositiveInfinity;
            double now = env.Now();
            Point p = env.Cursor();
            if (!double.IsNaN(p.X) && !double.IsNaN(p.Y)) pointer = p;
            if (lookAgain) ReadDisplays(now);
            if (displays.Count == 0) { lookAgain = true; return 1; } // none while the computer locks or a display sleeps
            if (dark != Palette.Dark) Repaint();

            double next = double.PositiveInfinity;
            buddy.Asking = question != null && question.Open;
            buddy.Step(now, pointer, displays);
            try { next = Math.Min(next, ShowCompanion(now)); } catch (Exception e) { Env.Report("companion", e); }
            try { next = Math.Min(next, ShowAsk(now)); } catch (Exception e) { Env.Report("question", e); }
            try { next = Math.Min(next, ShowDrawings(now)); } catch (Exception e) { Env.Report("drawings", e); }
            try { next = Math.Min(next, ShowCards(now)); } catch (Exception e) { Env.Report("answer", e); }
            if (restack) Restack();
            return next;
        }

        void ReadDisplays(double now)
        {
            lookAgain = false;
            List<Display> fresh = env.Displays();
            if (fresh.Count == 0) { displays = fresh; return; }
            bool same = fresh.Count == displays.Count;
            for (int i = 0; same && i < fresh.Count; i++) same = fresh[i].Same(displays[i]);
            displays = fresh;
            if (same) return;
            // Every place was worked out for the old displays.
            laid.Clear();
            foreach (Wall w in walls) w.Dispose();
            walls.Clear();
            foreach (Card c in cards) c.At = Rect.Empty;
            askAt = Rect.Empty;
            pillSpot = null;
        }

        /// <summary>The displays are not what they were.</summary>
        public void DisplaysChanged()
        {
            lookAgain = true;
            Wake();
        }

        /// <summary>The theme changed.</summary>
        void Repaint()
        {
            dark = Palette.Dark;
            laid.Clear();
            pillWords = null;
            bubbleWords = null;
            drop.Repaint();
            pill.Repaint();
            bubble.Repaint();
            stopSheet.InvalidateVisual();
            askView = null;
            foreach (Card c in cards) c.View = null;
        }

        IEnumerable<Pane> Panes()
        {
            foreach (Wall w in walls) yield return w.Pictures;
            foreach (Wall w in walls) yield return w.Hits;
            foreach (Card c in cards)
                if (c.Pane != null)
                {
                    yield return c.Shade;
                    yield return c.Pane;
                }
            yield return pill;
            yield return bubble;
            yield return drop;
            yield return stopPad;
            yield return bodyPad;
            if (askShade != null) yield return askShade;
            if (askPane != null) yield return askPane;
        }

        // Windows puts the window that was raised last on top, so raise them in order.
        void Restack()
        {
            restack = false;
            foreach (Pane p in Panes()) p.Raise();
        }

        void Show(Pane p, Rect at, double scale, bool inFrames) { if (p.Show(at, scale, inFrames)) restack = true; }

        // ---- orders ----

        public void Apply(OverlaySettings s)
        {
            if (s == null) s = new OverlaySettings();
            OverlaySettings old = settings;
            settings = new OverlaySettings(); // the caller's may change later
            settings.ShowBuddy = s.ShowBuddy;
            settings.FollowCursor = s.FollowCursor;
            settings.PointerSpeed = s.PointerSpeed;
            settings.Draw = s.Draw;
            settings.LetModelSeeFreefall = s.LetModelSeeFreefall;
            settings.DrawingsVisible = s.DrawingsVisible;
            settings.ReduceMotion = s.ReduceMotion;
            buddy.Shown = s.ShowBuddy;
            buddy.Follows = s.FollowCursor;
            buddy.Still = s.ReduceMotion;
            buddy.Speed = s.PointerSpeed == "slow" ? 0.65 : s.PointerSpeed == "fast" ? 1.6 : 1;
            if (old.ShowBuddy != s.ShowBuddy) askAt = pillAt = Rect.Empty;
            if (applied && old.Draw != s.Draw)
            {
                List<string> names = new List<string>();
                if (!s.Draw) ClearAll(names);
                Tell(s.Draw ? "resumed" : "paused", names);
            }
            applied = true;
            Wake();
        }

        public void Activity(string state, string text)
        {
            Mood m;
            switch ((state ?? "").Trim().ToLowerInvariant())
            {
                case "idle": m = Mood.Idle; break;
                case "listening": m = Mood.Listening; break;
                case "thinking": m = Mood.Thinking; break;
                case "working": m = Mood.Working; break;
                case "waiting": m = Mood.Waiting; break;
                case "paused": m = Mood.Paused; break;
                case "error": m = Mood.Error; break;
                case "done": m = Mood.Done; break;
                default: return;
            }
            buddy.Set(m, text, env.Now());
            Wake();
        }

        public void Level(double value)
        {
            buddy.Hear(value);
            if (armed == 0 || armed > 50) Wake();
        }

        public void Fly(double x, double y, string label, string why)
        {
            if (!Finite(x) || !Finite(y)) return;
            Ready();
            buddy.Fly(new Point(x, y), label, why, pointer, displays, env.Now());
            Wake();
        }

        public void Home()
        {
            Ready();
            buddy.Home(pointer, displays, env.Now());
            Wake();
        }

        public void Say(string text)
        {
            buddy.Say(text, env.Now());
            bubbleWords = null;
            Wake();
        }

        /// <summary>Orders that name a place can come before the first step.</summary>
        void Ready()
        {
            if (displays.Count == 0 || lookAgain) ReadDisplays(env.Now());
            Point p = env.Cursor();
            if (!double.IsNaN(p.X) && !double.IsNaN(p.Y)) pointer = p;
        }

        static bool Finite(double v) { return !double.IsNaN(v) && !double.IsInfinity(v); }

        // ---- the companion ----

        readonly Pane drop, pill, bubble, stopPad, bodyPad;
        readonly Sheet dropSheet, pillSheet, pillLive, bubbleSheet, stopSheet, bodySheet;
        DropLook dropLook;
        List<TrailDot> dropTrail;
        bool stopHot, stopDown, bodyDown;

        double ShowCompanion(double now)
        {
            double next = buddy.Next(now), s = buddy.Scale;
            bool seen = settings.LetModelSeeFreefall;
            DropLook look = buddy.Look(now);
            List<TrailDot> trail = buddy.Trail(now);
            if (look.Alpha > 0 || look.Ripple >= 0 && look.Ripple < 1)
            {
                if (trail != null || dropTrail != null || !look.Equals(dropLook))
                {
                    dropLook = look;
                    dropTrail = trail;
                    drop.Repaint();
                }
                Point c = buddy.Body;
                c.X += buddy.Shake(now) * s;
                Show(drop, Around(c, Art.Reach, s), s, seen);
            }
            else drop.Hide();

            next = Math.Min(next, ShowPill(now, seen));
            ShowBubble(now, seen);

            if (buddy.Rests)
            {
                drop.Settle();
                pill.Settle();
                bubble.Settle();
            }
            if (buddy.Hot)
            {
                Show(bodyPad, Around(buddy.Body, 13, s), s, seen);
            }
            else
            {
                bodyPad.Hide();
                bodyDown = false;
            }
            return next;
        }

        static Rect Around(Point c, double reach, double scale)
        {
            double r = reach * scale;
            return new Rect(Math.Round(c.X - r), Math.Round(c.Y - r), 2 * r, 2 * r);
        }

        void PaintDrop(DrawingContext dc) { Art.Drop(dc, new Point(Art.Reach, Art.Reach), dropLook, dropTrail); }

        void PaintBody(DrawingContext dc) { dc.DrawEllipse(Tint.Of(Color.FromArgb(1, 0, 0, 0)), null, new Point(13, 13), 13, 13); }

        void OnBody(Touch what, Point at, InputFacts input)
        {
            if (what == Touch.Down) bodyDown = !input.Ours;
            else if (what == Touch.Up && bodyDown)
            {
                bodyDown = false;
                Raise(Clicked);
            }
        }

        // ---- the pill ----

        FormattedText pillWords;
        string pillText;
        Mood pillMood;
        bool pillStop;
        double pillSince, pillDot, pillSweep, pillAlpha, pillScale;
        /// <summary>The pill itself, global physical pixels; empty when there is none.</summary>
        Rect pillAt = Rect.Empty;
        /// <summary>The pill in its window, which is larger and has the shadow.</summary>
        Rect pillIn;
        Size pillWindow;
        /// <summary>Where a pill without a companion stays while it is up.</summary>
        Point? pillSpot;

        double ShowPill(double now, bool seen)
        {
            string text = buddy.PillText;
            Mood mood = buddy.Showing;
            bool alone = !settings.ShowBuddy, points = buddy.Pointing;
            // Without the companion only what the user must see: a wait, an error, the place it points at.
            if (alone && !(points || mood == Mood.Error || mood == Mood.Waiting)) text = null;
            if (text == null || !alone && buddy.Alpha <= 0)
            {
                pill.Hide();
                HideStop();
                pillText = null;
                pillAt = Rect.Empty;
                pillSpot = null;
                return double.PositiveInfinity;
            }
            if (points) pillSpot = null;
            Display d = Display.At(displays, !alone || points ? buddy.Tip : pillSpot ?? pointer);
            double s = alone ? d.Scale : buddy.Scale;
            bool stop = mood != Mood.Idle, fresh = pillText == null;
            if (text != pillText || pillWords == null || s != pillScale)
            {
                if (fresh) pillSince = now;
                if (text != pillText) Announce(pillSheet, "Freefall: " + text, mood == Mood.Error);
                pillWords = Art.PillWords(text, s);
                pillText = text;
                pillScale = s;
                pill.Repaint();
            }
            double alpha = buddy.Still ? 1 : Math.Round(Tint.Clamp((now - pillSince) / PillFade), 2);
            if (!alone) alpha *= buddy.Alpha;
            double dot = buddy.DotAlpha(now), sweep = points ? -1 : Math.Round(buddy.Sweep(now), 2);
            if (mood != pillMood || dot != pillDot || sweep != pillSweep)
            {
                pillMood = mood;
                pillDot = dot;
                pillSweep = sweep;
                pill.Repaint(pillLive);
            }
            if (stop != pillStop || alpha != pillAlpha)
            {
                pillStop = stop;
                pillAlpha = alpha;
                pill.Repaint();
            }

            Size size = Art.PillSize(pillWords, stop);
            Point middle = alone ? PlaceAlone(d, size, points) : PlaceUnder(d, size, s);
            // The window keeps its size for a while when the words change: one that
            // is resized shows its old picture in the new place for a moment.
            Size want = new Size(Math.Ceiling((size.Width + 2 * Art.ShadowReach) / 60) * 60, size.Height + 2 * Art.ShadowReach);
            if (fresh || want.Width > pillWindow.Width || want.Height != pillWindow.Height || want.Width < pillWindow.Width - 120) pillWindow = want;
            Rect inside = new Rect(Math.Floor((pillWindow.Width - size.Width) / 2), Math.Floor((pillWindow.Height - size.Height) / 2), size.Width, size.Height);
            if (inside != pillIn)
            {
                pillIn = inside;
                pill.Repaint();
            }
            Point corner = new Point(Math.Round(middle.X - (inside.X + size.Width / 2) * s), Math.Round(middle.Y - (inside.Y + size.Height / 2) * s));
            pillAt = new Rect(corner.X + inside.X * s, corner.Y + inside.Y * s, size.Width * s, size.Height * s);
            Show(pill, new Rect(corner.X, corner.Y, pillWindow.Width * s, pillWindow.Height * s), s, seen);

            if (stop && (alone || buddy.Rests) && alpha >= 1)
            {
                Rect b = Art.StopAt(inside);
                Show(stopPad, new Rect(corner.X + (b.X - 4) * s, corner.Y + (b.Y - 4) * s, 26 * s, 26 * s), s, seen);
            }
            else HideStop();
            return alpha < 1 && now < pillSince + PillFade ? Buddy.Frame : double.PositiveInfinity;
        }

        void HideStop()
        {
            stopPad.Hide();
            stopHot = stopDown = false;
        }

        // Under the body (over it near the bottom edge), kept on the display. The pill's middle.
        Point PlaceUnder(Display d, Size size, double s)
        {
            Point body = buddy.Calm;
            double w = size.Width * s, h = size.Height * s;
            double y = buddy.Down > 0 ? body.Y + 24 * s : body.Y - 24 * s - h;
            return new Point(Keep(body.X - w / 2, d.Work.Left + 8 * s, d.Work.Right - 8 * s - w) + w / 2, Keep(y, d.Work.Top, d.Work.Bottom - h) + h / 2);
        }

        // Without a companion: at the place it would point at, else at the bottom in the middle.
        Point PlaceAlone(Display d, Size size, bool points)
        {
            double s = d.Scale, w = size.Width * s, h = size.Height * s;
            if (points)
            {
                double y = buddy.Tip.Y + 24 * s;
                if (y + h > d.Work.Bottom) y = buddy.Tip.Y - 24 * s - h;
                return new Point(Keep(buddy.Tip.X - w / 2, d.Work.Left + 8 * s, d.Work.Right - 8 * s - w) + w / 2, y + h / 2);
            }
            if (pillSpot == null) pillSpot = new Point(d.Work.X + d.Work.Width / 2, d.Work.Bottom - 40 * s);
            return pillSpot.Value;
        }

        static double Keep(double v, double least, double most) { return Math.Max(least, Math.Min(v, most)); }

        void PaintPill(DrawingContext dc)
        {
            if (pillWords == null) return;
            if (pillAlpha < 1) dc.PushOpacity(pillAlpha);
            Art.Pill(dc, pillIn, pillWords, pillStop);
            if (pillAlpha < 1) dc.Pop();
        }

        void PaintPillLive(DrawingContext dc)
        {
            if (pillWords == null) return;
            if (pillAlpha < 1) dc.PushOpacity(pillAlpha);
            Art.PillLive(dc, pillIn, pillWords, pillMood, pillDot, pillSweep);
            if (pillAlpha < 1) dc.Pop();
        }

        // The button is painted by the pill; this window takes the clicks, and shows the button again when the pointer is on it.
        void PaintStop(DrawingContext dc)
        {
            dc.DrawEllipse(Tint.Of(Color.FromArgb(1, 0, 0, 0)), null, new Point(13, 13), 13, 13);
            if (stopHot) Art.Stop(dc, new Rect(4, 4, 18, 18), true);
        }

        void OnStop(Touch what, Point at, InputFacts input)
        {
            if (what == Touch.Move && !stopHot || what == Touch.Leave && stopHot)
            {
                stopHot = what == Touch.Move;
                stopSheet.InvalidateVisual();
            }
            // Freefall's own clicks never press its own button.
            if (what == Touch.Down) stopDown = !input.Ours;
            else if (what == Touch.Up && stopDown)
            {
                stopDown = false;
                Raise(StopClicked);
            }
        }

        // ---- the bubble ----

        FormattedText bubbleWords;
        string bubbleText;
        Size bubbleSize;
        Rect bubbleRect; // in its window
        bool bubbleLeft;
        double bubbleTail, bubbleAlpha, bubbleScale;
        int bubbleShown;

        void ShowBubble(double now, bool seen)
        {
            string text = buddy.Said;
            double alpha = Math.Round(buddy.SaidAlpha(now) * buddy.Alpha, 2);
            if (text == null || !settings.ShowBuddy || alpha <= 0)
            {
                bubble.Hide();
                bubbleText = null;
                return;
            }
            double s = buddy.Scale;
            if (text != bubbleText || bubbleWords == null || s != bubbleScale)
            {
                bubbleWords = Art.BubbleWords(text, s);
                bubbleScale = s;
                bubbleSize = Art.BubbleSize(bubbleWords);
                if (text != bubbleText) Announce(bubbleSheet, "Freefall says: " + text, false);
                bubbleText = text;
                bubble.Repaint();
            }
            Point body = buddy.Calm;
            Display d = Display.At(displays, buddy.Tip);
            double w = bubbleSize.Width * s, h = bubbleSize.Height * s;
            bool right = body.X + 24 * s + (Art.BubbleText + 24) * s <= d.Work.Right - 4 * s || body.X - d.Work.Left < 24 * s + w;
            double x = right ? body.X + 24 * s : body.X - 24 * s - w, y = body.Y - h / 2;
            y = Keep(y, d.Bounds.Top + 4 * s, d.Bounds.Bottom - 4 * s - h);
            if (!pillAt.IsEmpty && y < pillAt.Bottom + 5 * s && y + h > pillAt.Top - 5 * s)
            {
                // Beside the pill, not on it: on the side of the body when there is room.
                double over = pillAt.Top - 5 * s - h, under = pillAt.Bottom + 5 * s;
                bool fitsOver = over >= d.Bounds.Top + 4 * s, fitsUnder = under + h <= d.Bounds.Bottom - 4 * s;
                y = buddy.Down > 0 ? (fitsOver ? over : under) : (fitsUnder ? under : over);
            }
            double around = Art.ShadowReach;
            double tail = Math.Round((body.Y - y) / s + around);
            int shown = buddy.SaidSoFar(now);
            if (right != bubbleLeft || tail != bubbleTail || alpha != bubbleAlpha || shown != bubbleShown)
            {
                bubbleLeft = right;
                bubbleTail = tail;
                bubbleAlpha = alpha;
                bubbleShown = shown;
                bubble.Repaint();
            }
            bubbleRect = new Rect(around, around, bubbleSize.Width, bubbleSize.Height);
            Show(bubble, new Rect(Math.Round(x - around * s), Math.Round(y - around * s), w + 2 * around * s, h + 2 * around * s), s, seen);
        }

        void PaintBubble(DrawingContext dc)
        {
            if (bubbleWords == null || bubbleText == null) return;
            if (bubbleAlpha < 1) dc.PushOpacity(bubbleAlpha);
            Art.Bubble(dc, bubbleRect, bubbleWords, bubbleText.Length, bubbleShown, bubbleLeft, bubbleTail);
            if (bubbleAlpha < 1) dc.Pop();
        }

        // ---- the question ----

        Question question;
        AskView askView;
        Pane askShade, askPane;
        Rect askAt = Rect.Empty;
        double askScale = 1, askRaised;
        Size askSize;
        Part askHover;

        /// <summary>The question on the screen that still waits for an answer; null without one.</summary>
        public Question Open { get { return question != null && question.Open ? question : null; } }

        public void Confirm(string id, string text, string detail, double seconds)
        {
            // Only the last question is shown. A new one starts over, with its own half second.
            DropAsk();
            question = new Question(id, text, detail, seconds, env.Now());
            Wake();
        }

        public void ConfirmEnd(string id)
        {
            if (question == null || !string.IsNullOrEmpty(id) && id != question.Id) return;
            if (question.Open) question.EndedAt = env.Now();
            Wake();
        }

        void DropAsk()
        {
            question = null;
            askView = null;
            askAt = Rect.Empty;
            askHover = Part.None;
            if (askPane != null) askPane.Dispose();
            if (askShade != null) askShade.Dispose();
            askPane = askShade = null;
        }

        double ShowAsk(double now)
        {
            Question q = question;
            if (q == null) return double.PositiveInfinity;
            if (q.Stale(now) && q.Open) q.EndedAt = now; // the engine said no long ago and its word got lost
            if (!q.Open && now >= q.EndedAt + Question.Linger) { DropAsk(); return double.PositiveInfinity; }

            bool seen = settings.LetModelSeeFreefall;
            if (askView == null || askAt.IsEmpty)
            {
                Display d = Display.At(displays, settings.ShowBuddy ? buddy.BodyAfter : pointer);
                askScale = d.Scale;
                if (askView == null)
                {
                    askView = new AskView(q, Math.Min(680, d.Work.Width / askScale - 24), askScale, now);
                    if (askPane == null)
                    {
                        askShade = new Pane(env, AskShadeLayer, false, new Sheet(PaintAskShade));
                        askPane = new Pane(env, AskLayer, true, askView);
                        askPane.Mouse = OnAsk;
                    }
                    else askPane.Content = askView;
                    Announce(askView, "Freefall asks: " + q.Text, true);
                }
                askSize = askView.Natural();
                askAt = PlaceAsk(d, askSize);
                ((UIElement)askShade.Content).InvalidateVisual();
            }
            Display on = Display.At(displays, askAt.TopLeft);
            if (askView.Show(q, now, askHover, (askAt.X - on.Work.X) / askScale - 8))
            {
                // The hint came or went. The pill grows to the left and evenly up and
                // down, so the buttons stay under the pointer that is on one of them.
                Size before = askSize;
                askSize = askView.Natural();
                askAt = new Rect(askAt.X - (askSize.Width - before.Width) * askScale, askAt.Y - (askSize.Height - before.Height) * askScale / 2,
                    askSize.Width * askScale, askSize.Height * askScale);
                ((UIElement)askShade.Content).InvalidateVisual();
            }
            double alpha = q.Open ? 1 : Math.Max(0.02, 1 - (now - q.EndedAt) / Question.Linger);
            askPane.Root.Opacity = alpha;
            askShade.Root.Opacity = alpha;
            double r = Art.ShadowReach * askScale;
            Rect around = askAt;
            around.Inflate(r, r);
            Show(askShade, around, askScale, seen);
            Show(askPane, askAt, askScale, seen);
            if (now - askRaised > 1) // other windows on top come and go: the question stays over them
            {
                askRaised = now;
                restack = true;
            }
            if (!q.Open) return 0.03;
            if (!q.Armed(now) && q.Left(now) > 0) return 0.05;
            return 0.12;
        }

        /// <summary>
        /// Beside the companion where its pill would be, and never over the place
        /// it points at nor under the pointer; without a companion at the bottom
        /// in the middle.
        /// </summary>
        Rect PlaceAsk(Display d, Size size)
        {
            double s = d.Scale, w = size.Width * s, h = size.Height * s;
            Rect work = d.Work;
            Rect bottom = new Rect(Math.Round(work.X + (work.Width - w) / 2), Math.Round(work.Bottom - 28 * s - h), w, h);
            if (!settings.ShowBuddy || w > work.Width || h + 60 * s > work.Height) return bottom;
            Point body = buddy.BodyAfter;
            double x = Math.Round(Keep(body.X - w / 2, work.Left + 8 * s, work.Right - 8 * s - w));
            Rect under = new Rect(x, Math.Round(body.Y + 24 * s), w, h), over = new Rect(x, Math.Round(body.Y - 24 * s - h), w, h);
            // Over it, the pill also has to clear the tip, which points up when the body hangs below.
            if (buddy.Down > 0) over.Y = Math.Round(body.Y - (13 + 24) * s - h);
            else under.Y = Math.Round(body.Y + (13 + 24) * s);
            Rect first = buddy.Down > 0 ? under : over, second = buddy.Down > 0 ? over : under;
            bool canFirst = first.Top >= work.Top && first.Bottom <= work.Bottom, canSecond = second.Top >= work.Top && second.Bottom <= work.Bottom;
            Rect near = new Rect(pointer.X - 10 * s, pointer.Y - 10 * s, 20 * s, 20 * s);
            if (canFirst && !(canSecond && first.IntersectsWith(near) && !second.IntersectsWith(near))) return first;
            return canSecond ? second : bottom;
        }

        void PaintAskShade(DrawingContext dc)
        {
            Rect r = new Rect(Art.ShadowReach, Art.ShadowReach, askSize.Width, askSize.Height);
            Art.Shadow(dc, r, 17, 1.4);
        }

        void OnAsk(Touch what, Point at, InputFacts input)
        {
            Question q = question;
            if (q == null || askView == null) return;
            double now = env.Now();
            Part part = what == Touch.Leave ? Part.None : askView.At(at);
            bool? answer = null;
            if (what == Touch.Down) q.Down(part, now, input);
            else if (what == Touch.Up) answer = q.Up(part, now, input);
            askHover = part;
            if (answer.HasValue)
            {
                bool yes = answer.Value;
                if (!yes) buddy.Withdraw(pointer, displays, now); // what it showed will not happen
                string id = q.Id;
                env.Post(delegate { if (Answered != null && !disposed) Answered(id, yes); });
            }
            Wake();
        }

        // ---- drawings ----

        Drawing hover, pressed;
        bool hoverClose, hoverShown;
        double hoverEnds = double.PositiveInfinity;

        public void Draw(IDictionary<string, object> ev)
        {
            if (ev == null) return;
            IDictionary<string, object> shape = Field.Map(ev, "shape");
            string op = Field.Text(ev, "op"), key = Field.Text(ev, "key") ?? Field.Text(shape, "key");
            switch (op ?? (shape != null ? "add" : ""))
            {
                case "add":
                    Drawing made = Drawing.Read(shape);
                    if (made != null && Field.Yes(ev, "partial")) made.Partial = true;
                    Add(made);
                    break;
                case "erase": Erase(key); break;
                case "clear":
                    ClearAll(new List<string>());
                    break;
                case "move":
                    double dx, dy;
                    if (Field.Number(ev, "dx", out dx) && Field.Number(ev, "dy", out dy)) Shift(key, dx, dy);
                    break;
                default: return;
            }
            Wake();
        }

        void Add(Drawing d)
        {
            if (d == null || !settings.Draw) return;
            Ready();
            double now = env.Now();
            if (d.Shape == Shape.Answer) { Answer(d, now); return; }
            Display home = Display.At(displays, d.Anchor);
            double start = now;
            if (d.Paced)
            {
                double speed = d.Speed > 0 ? d.Speed : (d.Shape == Shape.Marker ? 900 : d.Shape == Shape.Stroke ? 1400 : 700) * (home == null ? 1 : home.Scale);
                d.DrawTime = Math.Min(Math.Max(Polyline.Length(d.Points) / speed, 0.2), 6);
                if (d.Ink) start += buddy.Trace(new List<Point>(d.Points), d.DrawTime, pointer, displays, now);
            }
            d.Begin(start);
            if (board.Add(d, now)) laid.Remove(d);
        }

        void Erase(string key)
        {
            Drawing d = board.Find(key);
            if (d != null) board.Remove(d);
            Card c = key == null ? null : cards.Find(delegate(Card o) { return o.Drawing.Key == key; });
            if (c != null) Remove(c);
        }

        void Shift(string key, double dx, double dy)
        {
            Drawing d = board.Find(key);
            if (d != null)
            {
                d.Shift(dx, dy);
                laid.Remove(d);
            }
            Card c = key == null ? null : cards.Find(delegate(Card o) { return o.Drawing.Key == key; });
            if (c == null || !c.Drawing.Placed) return;
            c.Drawing.Shift(dx, dy);
            c.At = Rect.Empty;
        }

        /// <summary>Takes every drawing away. How many there were; the names the model gave them are added to `names`.</summary>
        int ClearAll(List<string> names)
        {
            int n = board.Clear(names);
            foreach (Card c in new List<Card>(cards))
            {
                n++;
                if (c.Drawing.Id != null) names.Add(c.Drawing.Id);
                Remove(c);
            }
            hover = pressed = null;
            buddy.Release(pointer, displays, env.Now());
            return n;
        }

        /// <summary>The user cleared the screen.</summary>
        public void ClearDrawings()
        {
            List<string> names = new List<string>();
            if (ClearAll(names) > 0) Tell("cleared", names);
            Wake();
        }

        void Dismiss(Drawing d)
        {
            if (!board.Remove(d)) return;
            hover = null;
            Tell("dismissed", Names(d));
            Wake();
        }

        static List<string> Names(Drawing d)
        {
            List<string> names = new List<string>();
            if (d.Id != null) names.Add(d.Id);
            return names;
        }

        double ShowDrawings(double now)
        {
            board.Step(now);
            if (hover != null && (now >= hoverEnds || !board.Items.Contains(hover))) hover = null;
            List<Drawing> lost = null;
            if (laid.Count > board.Count + 8) laid.Clear();
            foreach (Drawing d in board.Items)
            {
                if (laid.ContainsKey(d)) continue;
                Laid l = null;
                try { l = Ink.Lay(d, Display.At(displays, d.Anchor)); }
                catch (Exception e) { Env.Report("lay out a " + d.Shape, e); }
                bool visible = false;
                if (l != null)
                    foreach (Display o in displays) visible |= l.Is.IntersectsWith(o.Bounds);
                if (visible) { laid[d] = l; continue; }
                if (lost == null) lost = new List<Drawing>();
                lost.Add(d); // not on any display
            }
            if (lost != null) foreach (Drawing d in lost) board.Remove(d);

            double next = board.Next(now, buddy.Still);
            if (hover != null && !double.IsInfinity(hoverEnds)) next = Math.Min(next, hoverEnds - now);
            foreach (Display d in displays)
            {
                Wall w = walls.Find(delegate(Wall o) { return o.Display.Same(d); });
                bool any = false;
                foreach (Drawing x in board.Items) any |= now >= x.Start && laid[x].Covers.IntersectsWith(d.Bounds);
                if (!any)
                {
                    if (w == null) continue;
                    // Keep the windows a moment: the next drawing often follows.
                    if (w.EmptySince < 0)
                    {
                        w.EmptySince = now;
                        w.Easel.Empty();
                        w.Targets.Empty();
                        w.Pictures.Hide();
                        w.Hits.Hide();
                    }
                    if (now >= w.EmptySince + EmptyStays)
                    {
                        w.Dispose();
                        walls.Remove(w);
                    }
                    else next = Math.Min(next, w.EmptySince + EmptyStays - now);
                    continue;
                }
                if (w == null) walls.Add(w = NewWall(d));
                w.EmptySince = -1;
                w.Easel.Show(board.Items, laid, d, now, buddy.Still);
                w.Targets.Show(board.Items, laid, d, now, buddy.Still);
                bool here = hover != null && laid.ContainsKey(hover) && laid[hover].Home.Same(d);
                if (here || hoverShown) w.Targets.ShowClose(here ? laid[hover].Close : Rect.Empty, hoverClose);
                // A pixel short of the display: no window of ours looks like a full-screen one.
                Rect all = new Rect(d.Bounds.X, d.Bounds.Y, d.Bounds.Width, d.Bounds.Height - 1);
                Show(w.Pictures, all, d.Scale, settings.DrawingsVisible);
                Show(w.Hits, all, d.Scale, settings.DrawingsVisible);
            }
            hoverShown = hover != null;
            return Math.Max(0, next);
        }

        Wall NewWall(Display d)
        {
            Wall w = new Wall();
            w.Display = d;
            w.Easel = new Easel(false);
            w.Targets = new Easel(true);
            w.Pictures = new Pane(env, PictureLayer, false, w.Easel);
            w.Hits = new Pane(env, HitLayer, true, w.Targets);
            w.Pictures.Wide = w.Hits.Wide = true;
            w.Hits.Mouse = delegate(Touch what, Point at, InputFacts input) { OnDrawing(w, what, at, input); };
            return w;
        }

        void OnDrawing(Wall w, Touch what, Point at, InputFacts input)
        {
            double now = env.Now();
            if (what == Touch.Leave)
            {
                // The close button stays a moment: the way to it can lead past the outline.
                if (hover != null) hoverEnds = now + CloseStays;
                pressed = null;
                Wake();
                return;
            }
            bool close;
            Drawing d = Under(w, at, now, out close);
            if (what == Touch.Down) pressed = input.Ours ? null : d; // Freefall's own click takes nothing away
            else if (what == Touch.Up)
            {
                Drawing was = pressed;
                pressed = null;
                if (d != null && d == was) { Dismiss(d); return; }
            }
            if (d == hover && close == hoverClose && double.IsInfinity(hoverEnds)) return;
            if (d != null)
            {
                hover = d;
                hoverClose = close;
                hoverEnds = double.PositiveInfinity;
            }
            else if (hover != null && double.IsInfinity(hoverEnds)) hoverEnds = now + CloseStays;
            Wake();
        }

        /// <summary>The topmost drawing with something to click at a point of the display.</summary>
        Drawing Under(Wall w, Point at, double now, out bool close)
        {
            close = false;
            Laid l;
            if (hover != null && laid.TryGetValue(hover, out l) && l.Home.Same(w.Display) && Rect.Inflate(l.Close, 4, 4).Contains(at))
            {
                close = true;
                return hover;
            }
            for (int i = board.Items.Count - 1; i >= 0; i--)
            {
                Drawing d = board.Items[i];
                if (!d.Solid(now) || !laid.TryGetValue(d, out l)) continue;
                double k = w.Display.Scale / l.Home.Scale;
                Point p = l.Home.Same(w.Display) ? at
                    : new Point(at.X * k + (w.Display.Bounds.X - l.Home.Bounds.X) / l.Home.Scale, at.Y * k + (w.Display.Bounds.Y - l.Home.Bounds.Y) / l.Home.Scale);
                if (Ink.Hit(d, l, p)) return d;
            }
            return null;
        }

        // ---- answers ----

        void Answer(Drawing d, double now)
        {
            Card c = cards.Find(delegate(Card o)
            {
                Drawing x = o.Drawing;
                return x.Id != null && x.Id == d.Id || x.Key != null && x.Key == d.Key;
            });
            // Without a place of its own it goes where the last one is.
            if (c == null && !d.Placed) c = cards.Find(delegate(Card o) { return !o.Drawing.Placed; });
            if (c == null)
            {
                while (cards.Count >= MostCards) Remove(cards[0]);
                c = new Card();
                cards.Add(c);
            }
            // The same reply with more of its text: the card stays and the reader keeps the place.
            Drawing was = c.Drawing;
            bool grows = was != null && c.View != null && was.Color == d.Color && was.Placed == d.Placed
                && (was.Id != null && was.Id == d.Id || was.Key != null && was.Key == d.Key || d.Words.StartsWith(was.Words, StringComparison.Ordinal));
            d.Begin(now);
            c.Drawing = d;
            c.Behind = grows;
            if (!grows) c.View = null;
            if (!grows || d.Placed && (was.X != d.X || was.Y != d.Y)) c.At = Rect.Empty;
        }

        void Remove(Card c)
        {
            cards.Remove(c);
            if (c.Pane != null) c.Pane.Dispose();
            if (c.Shade != null) c.Shade.Dispose();
        }

        double ShowCards(double now)
        {
            double next = double.PositiveInfinity;
            foreach (Card o in new List<Card>(cards))
            {
                Card c = o;
                if (c.View == null)
                {
                    c.View = new AnswerView(c.Drawing.Words, c.Drawing.Color, c.Drawing.Partial);
                    c.WrittenAt = now;
                    c.Behind = false;
                    c.View.Closed = delegate
                    {
                        if (!cards.Contains(c)) return;
                        Drawing d = c.Drawing;
                        // After this click: its button is in the window that goes.
                        env.Post(delegate { if (cards.Contains(c)) Remove(c); });
                        Tell("dismissed", Names(d));
                    };
                    if (c.Pane == null)
                    {
                        c.Shade = new Pane(env, CardShadeLayer, false, new Sheet(delegate(DrawingContext dc)
                        {
                            Art.Shadow(dc, new Rect(Art.ShadowReach, Art.ShadowReach, c.At.Width / c.Scale, c.At.Height / c.Scale), 14, 1.4);
                        }));
                        c.Pane = new Pane(env, CardLayer, true, c.View);
                        c.Pane.OwnButtons = false;
                    }
                    else c.Pane.Content = c.View;
                    c.At = Rect.Empty;
                }
                if (c.Behind)
                {
                    // While it is written, four times a second is enough to read along.
                    double wait = c.Drawing.Partial ? c.WrittenAt + 0.25 - now : 0;
                    if (wait > 0) next = Math.Min(next, wait);
                    else
                    {
                        c.View.Write(c.Drawing.Words, c.Drawing.Partial);
                        c.WrittenAt = now;
                        c.Behind = false;
                        if (!c.At.IsEmpty) Resize(c);
                    }
                }
                if (c.At.IsEmpty) PlaceCard(c);
                Rect around = c.At;
                around.Inflate(Art.ShadowReach * c.Scale, Art.ShadowReach * c.Scale);
                Show(c.Shade, around, c.Scale, settings.DrawingsVisible);
                Show(c.Pane, c.At, c.Scale, settings.DrawingsVisible);
            }
            return next;
        }

        // Longer text, the same corner; only at the bottom of the display it moves up.
        void Resize(Card c)
        {
            Display d = Display.At(displays, c.At.TopLeft);
            Size size = c.View.Natural();
            double h = size.Height * c.Scale;
            if (h == c.At.Height) return;
            c.At = new Rect(c.At.X, Math.Max(d.Work.Top, Math.Min(c.At.Y, d.Work.Bottom - 16 * c.Scale - h)), c.At.Width, h);
            ((UIElement)c.Shade.Content).InvalidateVisual();
        }

        void PlaceCard(Card c)
        {
            Drawing x = c.Drawing;
            Display d = Display.At(displays, x.Placed ? new Point(x.X, x.Y) : pointer);
            double s = c.Scale = d.Scale;
            Size size = c.View.Natural();
            Rect work = new Rect(0, 0, d.Work.Width / s, d.Work.Height / s), at;
            if (x.Placed)
            {
                Point p = new Point((x.X - d.Work.X) / s, (x.Y - d.Work.Y) / s);
                at = Ink.Beside(size, new Rect(p, p), work, 16, 16);
            }
            // Low enough to leave the buttons of a maximized window free.
            else at = new Rect(Math.Max(0, work.Right - 16 - size.Width), 48, size.Width, size.Height);
            c.At = new Rect(Math.Round(d.Work.X + at.X * s), Math.Round(d.Work.Y + at.Y * s), at.Width * s, at.Height * s);
            ((UIElement)c.Shade.Content).InvalidateVisual();
        }

        // ---- telling ----

        void Raise(Action what)
        {
            if (what != null) env.Post(delegate { if (!disposed) what(); });
        }

        void Tell(string kind, List<string> names)
        {
            string[] ids = names.ToArray();
            env.Post(delegate { if (DrawEvent != null && !disposed) DrawEvent(kind, ids); });
        }

        double announced = -9;

        /// <summary>For screen readers: what changed, read out without taking the focus.</summary>
        void Announce(FrameworkElement where, string text, bool now)
        {
            AutomationProperties.SetName(where, text);
            if (!env.Windows || !AutomationPeer.ListenerExists(AutomationEvents.LiveRegionChanged)) return;
            double t = env.Now();
            if (!now && t - announced < 1.5) return;
            announced = t;
            env.Post(delegate // once its window is there
            {
                AutomationPeer peer = UIElementAutomationPeer.CreatePeerForElement(where);
                if (peer != null) peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
            });
        }

        // ---- the end ----

        public void Dispose()
        {
            if (disposed) return;
            disposed = true;
            if (ears != null)
            {
                Win32.KillTimer(ears.Handle, TimerId);
                ears.Dispose();
                ears = null;
            }
            DropAsk();
            foreach (Pane p in new List<Pane>(Panes())) p.Dispose();
            walls.Clear();
            cards.Clear();
        }

        // ---- for the demo and the self-test ----

        public bool Disposed { get { return disposed; } }
        public Buddy Companion { get { return buddy; } }
        public Board Drawings { get { return board; } }
        public int CardCount { get { return cards.Count; } }
        public AnswerView CardView(int i) { return cards[i].View; }
        public AskView AskView { get { return askView; } }
        public Rect AskPlace { get { return askAt; } }
        public Rect PillPlace { get { return pillAt; } }
        public Pane StopPad { get { return stopPad; } }
        public Pane BodyPad { get { return bodyPad; } }
        public Pane AskPane { get { return askPane; } }
        public Drawing Hover { get { return hover; } }
        public Laid LaidOut(Drawing d) { Laid l; return laid.TryGetValue(d, out l) ? l : null; }

        /// <summary>The window that takes clicks on the drawings of the display with `p`.</summary>
        public Pane HitPane(Point p)
        {
            foreach (Wall w in walls) if (w.Display.Has(p)) return w.Hits;
            return null;
        }

        /// <summary>Every window that is shown, from the bottom up.</summary>
        public List<Pane> ShownPanes()
        {
            List<Pane> found = new List<Pane>();
            foreach (Pane p in Panes()) if (p != null && p.Shown) found.Add(p);
            return found;
        }
    }
}

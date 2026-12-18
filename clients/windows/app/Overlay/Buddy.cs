// The companion: what it shows, where it is and how it moves. No windows and
// no clock of its own: the stage calls Step with the time and the pointer, and
// Next says when it needs the next call, so nothing runs while nothing moves.
// Port of BuddyModel.swift and Flight.swift. Places are global physical
// pixels; sizes are units of 1/96 inch times the display's scale.

using System;
using System.Collections.Generic;
using System.Windows;

namespace Freefall.OnScreen
{
    /// <summary>The way from one point to another: an arc that always bends up the screen.</summary>
    struct Flight
    {
        public Point From, Bend, To;
        public double Start, Time;

        public static Flight Plan(Point from, Point to, double now, double scale, double speed)
        {
            Vector way = to - from;
            double far = Math.Max(0.001, way.Length);
            // Of the two normals of the way, the one that points up.
            Vector up = new Vector(-way.Y / far, way.X / far);
            if (up.Y > 0 || up.Y == 0 && up.X > 0) up = -up;
            Flight f = new Flight();
            f.From = from;
            f.To = to;
            f.Bend = new Point((from.X + to.X) / 2, (from.Y + to.Y) / 2) + up * Math.Min(far * 0.22, 110 * scale);
            f.Start = now;
            f.Time = Math.Min(Math.Max(far / scale / 900, 0.55), 1.2) / speed;
            return f;
        }

        /// <summary>Linear, 0 to 1.</summary>
        public double Way(double now) { return Tint.Clamp((now - Start) / Time); }

        public static double Ease(double u) { return u < 0.5 ? 4 * u * u * u : 1 - Math.Pow(-2 * u + 2, 3) / 2; }

        public Point At(double e)
        {
            double a = (1 - e) * (1 - e), b = 2 * (1 - e) * e, c = e * e;
            return new Point(a * From.X + b * Bend.X + c * To.X, a * From.Y + b * Bend.Y + c * To.Y);
        }

        public Vector Heading(double e) { return 2 * (1 - e) * (Bend - From) + 2 * e * (To - Bend); }
    }

    sealed class Buddy
    {
        /// <summary>One picture of a movement, and one of something slow.</summary>
        public const double Frame = 0.015, SlowFrame = 0.06;
        /// <summary>Seconds a pointed-at place keeps the companion, at least.</summary>
        public const double PointHold = 6;
        const double LandHold = 0.6, PenHold = 1.5, PreviewHold = 20, Reset = 4, Fade = 0.16, Turn = 0.18;
        const double OffX = 24, OffY = 20, TipToBody = 13;
        // With a pill up, the companion waits until the pointer is this far away
        // before it comes after it: its stop button can be reached.
        const double Leash = 150;
        // The pointer rests this long on a standing companion before it takes a click.
        const double Dwell = 0.25;
        const double BlinkEvery = 1.2, SweepEvery = 1.1;

        /// <summary>What keeps it where it landed.</summary>
        enum Why { Nothing, Acted, Previewed, Pointing, Drew }

        // ---- what the user chose ----

        public bool Shown = true, Follows = true, Still;
        public double Speed = 1;

        // ---- what it shows ----

        /// <summary>A question is on the screen: amber, and it stays where it is.</summary>
        public bool Asking;
        /// <summary>What is painted now: `Mood`, or waiting while a question is up.</summary>
        public Mood Showing { get; private set; }
        public Mood Mood { get; private set; }
        string words = "";
        Mood was;
        double turnedAt = -9, resetAt = double.PositiveInfinity, shakeAt = -9, burstAt = -9, rippleAt = -9;
        double heard, level;
        Point ripple;

        string said;
        int saidWords;
        double saidAt;

        // ---- where it is ----

        /// <summary>The point of the Drop, its hot spot.</summary>
        public Point Tip { get; private set; }
        public double Scale { get; private set; }
        public double Alpha { get; private set; }
        /// <summary>1 with the body right of (below) the tip, -1 left of (above) it.</summary>
        public int Right { get; private set; }
        public int Down { get; private set; }
        double face, lean, size = 1, last = -1;
        Vector pace;
        bool settled, chasing, placed;
        Flight flight;
        bool flying, homing, ripples, leave, over;
        Why why;
        double since;
        string label = "";
        IList<Point> path;
        double pathFrom, pathTime;
        Point seen;
        double movedAt;

        // ---- the pointer on it ----

        /// <summary>A click on the body counts now.</summary>
        public bool Hot { get; private set; }
        double overSince = -1;

        public Buddy()
        {
            Scale = 1;
            Right = Down = 1;
        }

        // ---- orders ----

        public void Set(Mood mood, string text, double now)
        {
            string t = Words.Fit(text, 40);
            if (t.Length == 0) t = Word(mood);
            bool again = mood == Mood && t == words;
            Mood = mood;
            words = t;
            if (mood == Mood.Error && !again) shakeAt = now;
            if (mood == Mood.Done && !again) burstAt = now;
            // What a preview shows was decided on by then.
            if (mood == Mood.Idle || mood == Mood.Done || mood == Mood.Error) over = true;
            resetAt = mood == Mood.Error || mood == Mood.Done ? now + Reset : double.PositiveInfinity;
        }

        static string Word(Mood m)
        {
            switch (m)
            {
                case Mood.Listening: return "Listening";
                case Mood.Thinking: return "Thinking";
                case Mood.Working: return "Working";
                case Mood.Waiting: return "Waiting for you";
                case Mood.Paused: return "Paused";
                case Mood.Error: return "That did not work";
                case Mood.Done: return "Done";
                default: return "";
            }
        }

        public void Hear(double value) { heard = value > 0 ? Math.Min(1, value) : 0; }

        public void Say(string text, double now)
        {
            said = Words.Clean(text, false, 400);
            if (said.Length == 0) said = null;
            saidWords = Words.Count(said);
            saidAt = now;
        }

        /// <summary>Goes to a place. `point` stays there with its label, `act` lands with a ring, anything else just goes.</summary>
        public void Fly(Point to, string text, string reason, Point pointer, IList<Display> displays, double now)
        {
            Display d = Display.At(displays, to);
            if (d == null) return;
            to = new Point(Within(to.X, d.Bounds.Left, d.Bounds.Right - 1), Within(to.Y, d.Bounds.Top, d.Bounds.Bottom - 1));
            bool point = reason == "point";
            label = point ? Words.Clean(text, false, 120) : Words.Fit(text, 40);
            path = null;
            leave = homing = false;
            ripples = reason == "act";
            Go(to, point ? Why.Pointing : ripples ? Why.Acted : Why.Previewed, pointer, displays, now);
        }

        void Go(Point to, Why reason, Point pointer, IList<Display> displays, double now)
        {
            why = reason;
            over = false;
            since = double.PositiveInfinity; // not there yet
            Hot = false;
            if (!Shown)
            {
                flying = false;
                Tip = to;
                Land(now);
                return;
            }
            if (!placed || Alpha <= 0) PutAtPointer(pointer, displays);
            flight = Flight.Plan(Tip, to, now, Scale, Speed);
            flying = true;
            settled = false;
            if (Still || (to - Tip).Length < 6 * Scale)
            {
                Tip = to;
                Land(now);
            }
        }

        static double Within(double v, double least, double most) { return Math.Max(least, Math.Min(most, v)); }

        void Land(double now)
        {
            flying = false;
            lean = 0;
            size = 1;
            pace = new Vector();
            since = now;
            settled = false;
            if (homing)
            {
                homing = false;
                why = Why.Nothing;
                chasing = true;
                return;
            }
            if (!ripples || Still) return;
            rippleAt = now;
            ripple = Tip;
            ripples = false;
        }

        /// <summary>Back to the pointer. A place it points at keeps it for a while first.</summary>
        public void Home(Point pointer, IList<Display> displays, double now)
        {
            if (why == Why.Pointing && !(now >= since + PointHold)) leave = true;
            else Return(pointer, displays, now);
        }

        /// <summary>The user cleared the screen: nothing is pointed at any more.</summary>
        public void Release(Point pointer, IList<Display> displays, double now)
        {
            if (why == Why.Pointing || why == Why.Drew) Return(pointer, displays, now);
        }

        /// <summary>What it flew ahead to will not happen.</summary>
        public void Withdraw(Point pointer, IList<Display> displays, double now)
        {
            if (why == Why.Previewed) Return(pointer, displays, now);
        }

        void Return(Point pointer, IList<Display> displays, double now)
        {
            bool away = why != Why.Nothing || flying;
            label = "";
            path = null;
            leave = ripples = false;
            why = Why.Nothing;
            lean = 0;
            size = 1;
            if (homing) return;
            flying = false;
            settled = false;
            if (!away || !Shown || Alpha <= 0 || !Follows && Showing == Mood.Idle) return; // it fades where it is
            int right, down;
            Display d = Display.At(displays, pointer);
            if (d == null) return;
            Point rest = Rest(pointer, d, out right, out down);
            if (Still || (rest - Tip).Length < 24 * Scale) { chasing = true; return; }
            flight = Flight.Plan(Tip, rest, now, Scale, Speed);
            flying = homing = true;
        }

        /// <summary>
        /// Ink: flies to its first point, then moves along it like a hand with a
        /// pen. The seconds until the ink starts; 0 when the companion does not draw.
        /// </summary>
        public double Trace(IList<Point> points, double seconds, Point pointer, IList<Display> displays, double now)
        {
            if (!Shown || Still || Asking || points == null || points.Count < 2 || displays.Count == 0) return 0;
            label = "";
            leave = homing = ripples = false;
            path = null;
            Go(points[0], Why.Drew, pointer, displays, now);
            pathFrom = (flying ? flight.Start + flight.Time : now) + 0.05;
            pathTime = Math.Max(0.01, seconds);
            path = points;
            since = double.PositiveInfinity;
            return pathFrom - now;
        }

        // ---- time ----

        public void Step(double now, Point pointer, IList<Display> displays)
        {
            double dt = last < 0 ? Frame : Math.Min(0.05, Math.Max(0, now - last));
            last = now;
            if ((pointer - seen).Length >= 1) { seen = pointer; movedAt = now; }
            if (now >= resetAt) Set(Mood.Idle, "", now);
            Mood show = Asking ? Mood.Waiting : Mood;
            if (show != Showing)
            {
                was = Showing;
                Showing = show;
                turnedAt = now;
                chasing = !settled;
                if (show == Mood.Idle) chasing = false;
            }
            if (Showing != Mood.Listening) heard = 0;
            double target = heard;
            level += (target - level) * (1 - Math.Exp(-dt / (target > level ? 0.04 : 0.18)));
            if (Math.Abs(target - level) < 0.004) level = target;
            if (said != null && now >= SaidEnd + 0.4) said = null;

            bool wanted = Shown && (Follows || Showing != Mood.Idle || flying || why != Why.Nothing || path != null || said != null);
            if (wanted && Alpha <= 0 && !flying && why == Why.Nothing) PutAtPointer(pointer, displays);
            double to = wanted ? 1 : 0;
            if (Still || !Shown) Alpha = to;
            else if (Alpha != to) Alpha = to > Alpha ? Math.Min(1, Alpha + dt / Fade) : Math.Max(0, Alpha - dt / Fade);

            Move(now, dt, pointer, displays);
            Feel(now, pointer);
        }

        void PutAtPointer(Point pointer, IList<Display> displays)
        {
            Display d = Display.At(displays, pointer);
            if (d == null) return;
            int right, down;
            Tip = Rest(pointer, d, out right, out down);
            Scale = d.Scale;
            Right = right;
            Down = down;
            face = Angle(Right, Down);
            pace = new Vector();
            settled = placed = true;
            chasing = false;
        }

        void Move(double now, double dt, Point pointer, IList<Display> displays)
        {
            if (!placed && Shown) PutAtPointer(pointer, displays);
            if (path != null && now >= pathFrom)
            {
                flying = false;
                lean = 0;
                size = 1;
                double k = (now - pathFrom) / pathTime;
                Tip = Polyline.At(path, k);
                if (k >= 1)
                {
                    path = null;
                    since = now;
                }
            }
            else if (flying)
            {
                double u = flight.Way(now), e = Flight.Ease(u);
                Tip = flight.At(e);
                if (u >= 1) Land(now);
                else
                {
                    Vector way = flight.Heading(e);
                    double swing = Math.Sin(Math.PI * u);
                    // At rest the tip points up and to the left; in flight the body leans into the way.
                    double turn = way.Length < 0.001 ? 0 : Wrap(Math.Atan2(way.Y, way.X) * 180 / Math.PI + 135 - face);
                    lean = Within(turn * swing, -40, 40);
                    size = 1 + 0.12 * swing;
                }
            }
            if (!flying && path == null) Stay(now, dt, pointer, displays);

            Display here = Display.At(displays, Tip);
            if (here == null) return;
            Scale = here.Scale;
            if (flying || path != null || why != Why.Nothing)
            {
                Point at = flying ? flight.To : Tip;
                Display there = flying ? Display.At(displays, at) : here;
                Right = Side(at.X, there.Work.Right, there.Work.Left, 36 * there.Scale, Right, there.Scale);
                Down = Side(at.Y, there.Work.Bottom, there.Work.Top, 72 * there.Scale, Down, there.Scale);
            }
            double want = Angle(Right, Down), off = Wrap(want - face);
            face = Still || Math.Abs(off) < 0.5 ? want : Wrap(face + off * (1 - Math.Exp(-dt * 14)));
        }

        void Stay(double now, double dt, Point pointer, IList<Display> displays)
        {
            if (why == Why.Pointing)
            {
                if (leave && now >= since + PointHold) Return(pointer, displays, now);
                return;
            }
            bool busy = Showing == Mood.Working || Showing == Mood.Waiting;
            if (why != Why.Nothing)
            {
                if (busy || now < since + Held) return;
                why = Why.Nothing;
                label = "";
                chasing = true;
            }
            if (!Follows || busy || !Shown) return;
            Display d = Display.At(displays, pointer);
            if (d == null) return;
            int right, down;
            Point rest = Rest(pointer, d, out right, out down);
            if (Showing != Mood.Idle && !chasing)
            {
                if ((pointer - Body).Length <= Leash * Scale && Display.At(displays, Tip) == d) return;
                chasing = true;
            }
            Right = right;
            Down = down;
            if (Still)
            {
                Tip = rest;
                settled = true;
            }
            else
            {
                const double pull = 120;
                double drag = 2 * Math.Sqrt(pull) * 0.72;
                // Small steps: the spring stays calm when a frame comes late.
                for (double left = dt; left > 0; left -= 0.012)
                {
                    double h = Math.Min(left, 0.012);
                    pace += (pull * (rest - Tip) - drag * pace) * h;
                    Tip += pace * h;
                }
                settled = (rest - Tip).Length < 0.6 && pace.Length < 8;
                if (settled)
                {
                    Tip = rest;
                    pace = new Vector();
                }
            }
            if (settled) chasing = false;
        }

        /// <summary>Seconds it stays where it landed when nothing else keeps it there.</summary>
        double Held { get { return why == Why.Drew ? PenHold : why == Why.Previewed && !over ? PreviewHold : LandHold; } }

        /// <summary>Where the tip rests for a pointer: beside and below it, or on the other side near an edge.</summary>
        Point Rest(Point pointer, Display d, out int right, out int down)
        {
            double s = d.Scale;
            right = Side(pointer.X + OffX * s, d.Work.Right, d.Work.Left, 36 * s, Right, s);
            down = Side(pointer.Y + OffY * s, d.Work.Bottom, d.Work.Top, 72 * s, Down, s);
            return new Point(pointer.X + right * OffX * s, pointer.Y + down * OffY * s);
        }

        // Which side of `at` the body goes: the far one (+1) when `room` fits there.
        // It needs a little more room to come back, so it does not flicker at the edge.
        static int Side(double at, double far, double near, double room, int now, double scale)
        {
            if (at + room + (now < 0 ? 14 * scale : 0) <= far) return 1;
            return at - room >= near ? -1 : 1;
        }

        static double Angle(int right, int down) { return down > 0 ? (right > 0 ? 0 : 90) : (right > 0 ? -90 : 180); }

        static double Wrap(double a)
        {
            while (a > 180) a -= 360;
            while (a < -180) a += 360;
            return a;
        }

        /// <summary>The centre of the round body.</summary>
        public Point Body { get { return BodyAt(face + lean); } }
        /// <summary>The same without the lean of a flight: what hangs on the body does not swing.</summary>
        public Point Calm { get { return BodyAt(face); } }

        Point BodyAt(double turned)
        {
            double a = turned * Math.PI / 180, c = Math.Cos(a), s = Math.Sin(a), r = TipToBody * Scale;
            return new Point(Tip.X + r * (c - s), Tip.Y + r * (s + c));
        }

        /// <summary>Where the body will be once it has landed and turned.</summary>
        public Point BodyAfter
        {
            get
            {
                Point t = flying ? flight.To : Tip;
                return new Point(t.X + Right * TipToBody * Scale, t.Y + Down * TipToBody * Scale);
            }
        }

        // It takes a click only while it stands somewhere by itself: not beside a
        // moving pointer, and never on a place it points at or acted on, where the
        // click is meant for what is under it.
        void Feel(double now, Point pointer)
        {
            bool can = Alpha >= 1 && !flying && path == null && why == Why.Nothing && !Asking && !Pursues && !chasing;
            bool over = can && (pointer - Body).Length <= 12 * Scale;
            if (!over) overSince = -1;
            else if (overSince < 0) overSince = now;
            Hot = over && now - overSince >= Dwell;
        }

        /// <summary>It goes where the pointer goes, all the time.</summary>
        bool Pursues { get { return Follows && Showing == Mood.Idle; } }

        bool Moves
        {
            get
            {
                if (flying || path != null && last >= pathFrom || Alpha > 0 && Alpha < 1) return true;
                if (face != Angle(Right, Down)) return true;
                return Shown && Follows && why == Why.Nothing && !settled && (Pursues || chasing);
            }
        }

        /// <summary>Seconds until the next Step is needed; infinity when nothing will change by itself.</summary>
        public double Next(double now)
        {
            double next = double.PositiveInfinity;
            if (now < resetAt) next = Math.Min(next, resetAt - now);
            if (!Shown)
            {
                if (why == Why.Pointing && leave) next = Math.Min(next, since + PointHold - now);
                if (now < rippleAt + 0.6) next = Math.Min(next, 0.03);
                return Math.Max(0, next);
            }
            if (Moves) return Frame;
            if (!Still && (now < shakeAt + 0.4 || now < burstAt + 0.6 || now < rippleAt + 0.6 || now < turnedAt + Turn)) return Frame;
            if (Alpha > 0 && !Still)
            {
                if (Showing == Mood.Thinking) next = Math.Min(next, SlowFrame);
                if (Showing == Mood.Listening) next = Math.Min(next, level != heard ? 0.045 : 0.08);
            }
            if (Showing == Mood.Listening && level != heard) next = Math.Min(next, 0.05);
            if (said != null)
            {
                if (now < saidAt + Typing + 0.02 || now >= SaidEnd) next = Math.Min(next, 0.03);
                else next = Math.Min(next, SaidEnd - now);
            }
            if (path != null) next = Math.Min(next, Math.Max(0, pathFrom - now));
            if (why == Why.Pointing) { if (leave) next = Math.Min(next, Math.Max(0, since + PointHold - now)); }
            else if (why != Why.Nothing && !double.IsInfinity(since))
            {
                double until = since + Held;
                if (now < until) next = Math.Min(next, until - now);
            }
            // Watch the pointer, less often once it has not moved for a while.
            bool watch = Alpha > 0 && why == Why.Nothing && !Asking && (Follows || Showing != Mood.Idle);
            if (watch) next = Math.Min(next, Hot || overSince >= 0 ? 0.05 : now - movedAt < 8 ? 0.09 : 0.2);
            return Math.Max(0, next);
        }

        // ---- the picture ----

        /// <summary>The words of the pill; null without one.</summary>
        public string PillText
        {
            get
            {
                if (why == Why.Pointing && label.Length > 0) return label;
                if (Showing == Mood.Idle || Asking) return null;
                if (Showing == Mood.Working && (why == Why.Acted || why == Why.Previewed) && label.Length > 0 && words == Word(Mood.Working)) return label;
                return words;
            }
        }

        /// <summary>The pill says what it points at, not what it does.</summary>
        public bool Pointing { get { return why == Why.Pointing; } }

        /// <summary>It is standing still: what can be clicked may be there.</summary>
        public bool Rests { get { return !Moves; } }

        public double Shake(double now)
        {
            double k = (now - shakeAt) / 0.4;
            return Still || k < 0 || k >= 1 ? 0 : 6 * Math.Sin(k * 3 * 2 * Math.PI) * (1 - k);
        }

        public double DotAlpha(double now)
        {
            if (Showing != Mood.Listening || Still) return 1;
            return 0.55 + 0.45 * Math.Round(10 * Math.Cos(2 * Math.PI * now / BlinkEvery)) / 10;
        }

        /// <summary>0 to 1 across while it thinks, else -1.</summary>
        public double Sweep(double now)
        {
            if (Showing != Mood.Thinking || Still) return -1;
            double k = (now - turnedAt) / SweepEvery;
            return k - Math.Floor(k);
        }

        public DropLook Look(double now)
        {
            DropLook l = new DropLook();
            l.Mood = Showing;
            l.Was = was;
            l.Turned = Still ? 1 : Tint.Clamp((now - turnedAt) / Turn);
            if (l.Turned >= 1) l.Was = l.Mood;
            l.Face = Math.Round(face);
            l.Lean = Math.Round(lean);
            l.Size = Math.Round(size, 2);
            l.Alpha = Math.Round(Alpha, 2);
            l.Level = Showing == Mood.Listening ? Math.Round(level, 2) : 0;
            l.Sweep = Sweep(now);
            l.Burst = !Still && now < burstAt + 0.6 ? (now - burstAt) / 0.6 : -1;
            l.Ripple = -1;
            if (now < rippleAt + 0.6)
            {
                l.Ripple = (now - rippleAt) / 0.6;
                Vector v = ripple - Body;
                l.RippleAt = new Point(v.X / Scale, v.Y / Scale);
            }
            l.Hot = Hot;
            l.Still = Still;
            return l;
        }

        /// <summary>Dots behind a flying Drop, from the body's centre, newest first.</summary>
        public List<TrailDot> Trail(double now)
        {
            if (!flying || Still || Alpha <= 0) return null;
            double u = flight.Way(now), e = Flight.Ease(u);
            double pace = flight.Heading(e).Length * (u < 0.5 ? 12 * u * u : 3 * Math.Pow(2 - 2 * u, 2)) / flight.Time; // pixels a second
            double reach = Math.Min(92 * Scale, pace * 0.2);
            if (reach < 6 * Scale) return null;
            const int dots = 14;
            List<TrailDot> found = new List<TrailDot>(dots);
            Point body = Body, before = flight.At(e);
            double gone = 0;
            for (double at = e - 0.004; at > 0 && found.Count < dots; at -= 0.004)
            {
                Point p = flight.At(at);
                gone += (p - before).Length;
                before = p;
                double k = (found.Count + 1.0) / dots;
                if (gone < reach * k) continue;
                TrailDot d = new TrailDot();
                d.At = new Point((p.X - body.X) / Scale, (p.Y - body.Y) / Scale);
                double room = Tint.Clamp((Art.Reach - 4 - Math.Max(Math.Abs(d.At.X), Math.Abs(d.At.Y))) / 16);
                d.Size = 7 - 6 * k;
                d.Alpha = 0.45 * (1 - k) * room;
                if (d.Alpha > 0) found.Add(d);
                else break;
            }
            return found;
        }

        // ---- the bubble ----

        double Typing { get { return Still || said == null ? 0 : Math.Min(0.9, 0.022 * said.Length); } }

        double SaidEnd { get { return saidAt + Typing + 3 + 0.04 * saidWords; } }

        public string Said { get { return said; } }

        /// <summary>How many characters are typed so far.</summary>
        public int SaidSoFar(double now)
        {
            if (said == null) return 0;
            double t = Typing;
            return t <= 0 ? said.Length : Math.Min(said.Length, Math.Max(0, (int)(said.Length * (now - saidAt) / t)));
        }

        public double SaidAlpha(double now)
        {
            if (said == null) return 0;
            if (now < SaidEnd) return 1;
            return Still ? 0 : Tint.Clamp(1 - (now - SaidEnd) / 0.4);
        }
    }

    /// <summary>A line through points, walked by length.</summary>
    static class Polyline
    {
        public static double Length(IList<Point> p)
        {
            double sum = 0;
            for (int i = 1; i < p.Count; i++) sum += (p[i] - p[i - 1]).Length;
            return sum;
        }

        /// <summary>The point `part` (0 to 1) of the way along.</summary>
        public static Point At(IList<Point> p, double part)
        {
            double left = Tint.Clamp(part) * Length(p);
            for (int i = 1; i < p.Count; i++)
            {
                double d = (p[i] - p[i - 1]).Length;
                if (left <= d) return d == 0 ? p[i] : p[i - 1] + (p[i] - p[i - 1]) * (left / d);
                left -= d;
            }
            return p[p.Count - 1];
        }
    }
}

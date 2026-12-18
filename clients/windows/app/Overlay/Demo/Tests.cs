// The self-test: the whole layer with a fake clock and pointer, then its real
// windows off every display. Prints a count and exits 1 when something fails.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;
using Freefall.OnScreen;

namespace Freefall.Demo
{
    static partial class Tests
    {
        static int passed, failed;
        static string group = "";

        public static void Check(bool ok, string what)
        {
            if (ok) { passed++; return; }
            failed++;
            Console.WriteLine("FAILED " + group + ": " + what);
        }

        static void Near(double got, double want, double within, string what)
        {
            Check(Math.Abs(got - want) <= within, what + ": " + got.ToString("0.###") + ", expected " + want.ToString("0.###"));
        }

        static void Equal(object got, object want, string what)
        {
            Check(object.Equals(got, want), what + ": \"" + got + "\", expected \"" + want + "\"");
        }

        static void Group(string name, Action test)
        {
            group = name;
            int before = passed;
            Stopwatch t = Stopwatch.StartNew();
            try { test(); }
            catch (Exception e) { Check(false, "threw " + e); }
            Console.WriteLine("{0,-28} {1,5} checks {2,6} ms", name, passed - before, t.ElapsedMilliseconds);
        }

        public static int All()
        {
            List<string> problems = new List<string>();
            Env.Problem = delegate(string what, Exception e) { problems.Add(what + ": " + e); };
            Palette.Dark = true;
            Group("real windows", TestWindows);
            Group("words", TestWords);
            Group("contrast", TestContrast);
            Group("flight", TestFlight);
            Group("companion", TestCompanion);
            Group("following", TestFollowing);
            Group("flying and pointing", TestFlying);
            Group("without following", TestLoose);
            Group("places", TestPlaces);
            Group("hidden companion", TestHidden);
            Group("less motion", TestStill);
            Group("confirmation", TestConfirm);
            Group("confirmation ends", TestConfirmEnds);
            Group("confirmation places", TestConfirmPlaces);
            Group("drawings", TestDrawings);
            Group("drawing limits", TestDrawingLimits);
            Group("ink", TestInk);
            Group("drawing clicks", TestDrawingClicks);
            Group("hostile drawings", TestHostileDrawings);
            Group("storm", TestStorm);
            Group("displays", TestDisplays);
            Group("answer card", TestAnswer);
            Group("answer being written", TestWriting);
            Group("scaled display", TestScaled);
            Group("markdown", TestMarkdown);
            Group("hostile markdown", TestHostileMarkdown);
            Group("disposal", TestDispose);
            group = "errors kept in";
            foreach (string p in problems) Check(false, p);
            Check(problems.Count == 0, problems.Count + " errors were kept in");
            Env.Problem = null;
            Console.WriteLine(failed == 0 ? "passed: " + passed + " checks" : "FAILED: " + failed + " of " + (passed + failed) + " checks");
            return failed == 0 ? 0 : 1;
        }

        static string Heard(Fake f)
        {
            string s = string.Join("|", f.Heard.ToArray());
            f.Heard.Clear();
            return s;
        }

        // ---- words and colours ----

        static void TestWords()
        {
            Equal(Words.Fit("Can't find Search", 40), "Can't find Search", "short text stays");
            string cut = Words.Fit("The model refused the key and nothing else could be done about it", 40);
            Check(cut.Length <= 40 && cut.EndsWith("\u2026") && "The model refused the key and nothing else".StartsWith(cut.TrimEnd('\u2026')), "cut between words: " + cut);
            Equal(Words.Fit("one, two; three four five six seven eight nine", 11), "one, two\u2026", "no mark before the ellipsis");
            Check(Words.Fit(new string('x', 99), 40).Length == 40, "one long word is cut");
            string emoji = Words.Fit(new string('x', 38) + "\U0001F600\U0001F600\U0001F600", 40);
            Check(!char.IsHighSurrogate(emoji[emoji.Length - 2]), "no half character at the cut");
            Equal(Words.Fit("  a \r\n b\tc  ", 40), "a b c", "one line");
            Equal(Words.Fit(null, 40), "", "nothing");
            Equal(Words.Clean("a\u202Etxt.exe\u0007\u0000b", false, 99), "atxt.exeb", "marks that turn the text are gone");
            Equal(Words.Clean("\uD83D", false, 9), "", "half a character is gone");
            Equal(Words.Clean("a\r\nb\rc", true, 9), "a\nb\nc", "line ends");
            Equal(Words.Clean("\u0915\u094D\u200D\u0937", false, 9), "\u0915\u094D\u200D\u0937", "joiners stay: Hindi needs them");
        }

        static readonly string[] names = { "red", "orange", "yellow", "green", "mint", "teal", "cyan", "blue", "indigo", "purple", "pink", "brown", "gray", "white", "black" };

        static void TestContrast()
        {
            Random random = new Random(7);
            foreach (bool dark in new bool[] { true, false })
            {
                Palette.Dark = dark;
                string theme = dark ? "dark " : "light ";
                Color face = Palette.Surface;
                Check(Tint.Contrast(Palette.Ink, face) >= 4.5, theme + "words on a pill");
                Check(Tint.Contrast(Palette.Ink2, face) >= 4.5, theme + "detail of a question");
                Check(Tint.Contrast(Palette.Ink2, Palette.SurfaceSunken) >= 4.5, theme + "quiet words on code");
                // A note card lets 4% of what is under it through, at worst white or black.
                foreach (Color under in new Color[] { Colors.White, Colors.Black })
                {
                    Color through = Tint.Mix(face, under, 0.04);
                    Check(Tint.Contrast(Palette.Ink, through) >= 4.5 && Tint.Contrast(Palette.Ink2, through) >= 4.5, theme + "words on a card over " + under);
                }
                Check(Tint.Contrast(Tint.Readable(Palette.Canopy, face), face) >= 4.5, theme + "Allow");
                Check(Tint.Contrast(Tint.Readable(Palette.Sky, face), face) >= 4.5, theme + "the band over the pill's words");
                Check(Tint.Contrast(Tint.Readable(Palette.HoldDeep, face), face) >= 4.5, theme + "the hint");
                foreach (double back in new double[] { 0.18, 0.30 })
                {
                    Color on = Tint.Mix(face, Palette.Canopy, back);
                    Check(Tint.Contrast(Tint.Readable(Tint.Readable(Palette.Canopy, face), on), on) >= 4.5, theme + "Allow under the pointer");
                }
                for (int i = 0; i < 400; i++)
                {
                    Color c = i < names.Length ? (Color)Field.Colour(Fake.Map("c", names[i]), "c") : i == names.Length ? Palette.Canopy
                        : Color.FromRgb((byte)random.Next(256), (byte)random.Next(256), (byte)random.Next(256));
                    Color fill, words;
                    Tint.Label(c, out fill, out words);
                    Check(Tint.Contrast(fill, words) >= 4.5, theme + "label in " + c);
                    Color edge = Tint.Luminance(c) > 0.18 ? Palette.Hex(0x15171C) : Colors.White;
                    Check(Tint.Contrast(Tint.Readable(c, edge), edge) >= 4.5, theme + "words on the screen in " + c);
                }
            }
            Palette.Dark = true;
        }

        // ---- the companion ----

        static void TestFlight()
        {
            Point a = new Point(0, 0);
            Near(Flight.Plan(a, new Point(100, 0), 0, 1, 1).Time, 0.55, 1e-9, "a short way takes 0.55 s");
            Near(Flight.Plan(a, new Point(900, 0), 0, 1, 1).Time, 1, 1e-9, "900 takes a second");
            Near(Flight.Plan(a, new Point(5000, 0), 0, 1, 1).Time, 1.2, 1e-9, "never more than 1.2 s");
            Near(Flight.Plan(a, new Point(900, 0), 0, 1, 0.65).Time, 1 / 0.65, 1e-9, "slow");
            Near(Flight.Plan(a, new Point(900, 0), 0, 1, 1.6).Time, 1 / 1.6, 1e-9, "fast");
            Near(Flight.Plan(a, new Point(1800, 0), 0, 2, 1).Time, 1, 1e-9, "by size on the display, not pixels");
            foreach (Point to in new Point[] { new Point(600, 0), new Point(-600, 0), new Point(300, 400), new Point(-300, -400), new Point(0, 500), new Point(3, 2) })
            {
                Flight f = Flight.Plan(a, to, 0, 1, 1);
                Check((f.At(0) - a).Length < 1e-9 && (f.At(1) - to).Length < 1e-9, "starts and ends in place " + to);
                Point middle = new Point(to.X / 2, to.Y / 2);
                Check(f.At(0.5).Y <= middle.Y + 1e-9, "bends up the screen " + to);
            }
            Near(Flight.Ease(0), 0, 1e-9, "ease 0");
            Near(Flight.Ease(0.5), 0.5, 1e-9, "ease half");
            Near(Flight.Ease(1), 1, 1e-9, "ease 1");
        }

        static void TestCompanion()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                Buddy b = f.Stage.Companion;
                f.Run(0.5);
                Equal(b.Showing, Mood.Idle, "starts idle");
                Check(b.PillText == null && f.Stage.PillPlace.IsEmpty, "no pill while idle");
                Near(b.Alpha, 1, 1e-9, "shown");
                string[] states = { "listening", "thinking", "working", "waiting", "paused", "error", "done" };
                string[] words = { "Listening", "Thinking", "Working", "Waiting for you", "Paused", "That did not work", "Done" };
                for (int i = 0; i < states.Length; i++)
                {
                    f.Overlay.Activity(states[i], "");
                    f.Run(0.3);
                    Equal(b.PillText, words[i], "pill of " + states[i]);
                    Check(!f.Stage.PillPlace.IsEmpty, "a pill is shown for " + states[i]);
                }
                f.Overlay.Activity("working", "Typing the address into the search field of the window");
                f.Run(0.1);
                Check(b.PillText.Length <= 40, "at most 40 characters");
                f.Overlay.Activity("sleeping", "what");
                f.Overlay.Activity(null, null);
                f.Run(0.1);
                Equal(b.Showing, Mood.Working, "an unknown state changes nothing");

                f.Overlay.Activity("error", "Can't find Search");
                double worst = 0;
                for (int i = 0; i < 30; i++) { f.Run(1 / 60.0); worst = Math.Max(worst, Math.Abs(b.Shake(f.Time))); }
                Check(worst > 2 && worst <= 6, "one shake of at most 6: " + worst);
                f.Run(0.2);
                Near(b.Shake(f.Time), 0, 1e-9, "and then still");
                f.Run(2.9);
                Equal(b.Showing, Mood.Error, "an error stays for 4 s");
                f.Run(0.6);
                Equal(b.Showing, Mood.Idle, "then idle");
                f.Overlay.Activity("done", null);
                f.Run(0.2);
                Check(b.Look(f.Time).Burst > 0, "done has its ring");
                f.Run(4);
                Equal(b.Showing, Mood.Idle, "done goes after 4 s");
                f.Overlay.Activity("error", "one");
                f.Run(2);
                f.Overlay.Activity("thinking", "");
                f.Run(5);
                Equal(b.Showing, Mood.Thinking, "a new state stops the clock of the old one");

                f.Overlay.Activity("listening", "");
                f.Run(0.1);
                f.Overlay.Level(1);
                f.Run(0.4);
                Near(b.Look(f.Time).Level, 1, 0.02, "the rings follow a loud voice");
                f.Overlay.Level(0);
                f.Run(0.1);
                Check(b.Look(f.Time).Level > 0.3, "and sink slower than they rise");
                f.Run(1.2);
                Near(b.Look(f.Time).Level, 0, 0.01, "down to nothing");
                foreach (double odd in new double[] { double.NaN, double.PositiveInfinity, -5, 99 }) f.Overlay.Level(odd);
                f.Run(0.2);
                Check(b.Look(f.Time).Level <= 1, "odd levels are kept in 0 to 1");

                // The stop button.
                f.Overlay.Activity("thinking", "");
                f.Run(1.5);
                Pane pad = f.Stage.StopPad;
                Check(pad.Shown, "the stop button can be clicked while it stands still");
                Rect pill = f.Stage.PillPlace;
                Check(pill.Contains(new Point(pad.Bounds.X + 13, pad.Bounds.Y + 13)), "and is on the pill");
                f.Heard.Clear();
                pad.Mouse(Touch.Down, new Point(13, 13), InputFacts.User);
                pad.Mouse(Touch.Up, new Point(13, 13), InputFacts.User);
                Equal(Heard(f), "stop", "a click stops");
                InputFacts ours = InputFacts.User;
                ours.Ours = true;
                pad.Mouse(Touch.Down, new Point(13, 13), ours);
                pad.Mouse(Touch.Up, new Point(13, 13), ours);
                Equal(Heard(f), "", "Freefall's own click does not");

                // The bubble.
                f.Overlay.Activity("idle", "");
                f.Overlay.Say("Found Jev. One result.");
                f.Run(0.1);
                Check(b.SaidSoFar(f.Time) < b.Said.Length, "it types");
                f.Run(0.6);
                Equal(b.SaidSoFar(f.Time), b.Said.Length, "to the end");
                f.Run(2.6);
                Check(b.Said != null && b.SaidAlpha(f.Time) == 1, "readable for 3 s");
                f.Run(1.2);
                Check(b.Said == null, "then gone");
                f.Overlay.Say(null);
                f.Overlay.Say("");
                f.Run(0.1);
                Check(b.Said == null, "nothing said shows nothing");
                f.Overlay.Say(new string('w', 100000));
                f.Run(0.5);
                Check(b.Said.Length <= 401, "a very long one is cut");
            }
        }

        static void TestFollowing()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                Buddy b = f.Stage.Companion;
                f.Pointer = new Point(300, 300);
                f.Run(0.5);
                Near(b.Tip.X, 324, 0.01, "rests 24 right of the pointer");
                Near(b.Tip.Y, 320, 0.01, "and 20 below");
                Check(f.Run(1) >= 0.05, "at rest there are no frames");
                int looks = f.Sleep(5);
                Check(looks <= 60, "only a few looks at the pointer a second: " + looks + " in 5 s");
                f.Sleep(10);
                looks = f.Sleep(10);
                Check(looks <= 52, "fewer once it has not moved for a while: " + looks + " in 10 s");
                f.Pointer = new Point(700, 420);
                f.Run(0.06);
                Check(b.Tip.X > 324 && b.Tip.X < 720, "comes after it");
                Check(f.Run(0.05) <= Buddy.Frame, "with a frame each time");
                f.Run(1.2);
                Near(b.Tip.X, 724, 0.01, "and gets there");
                Check(f.Run(0.1) >= 0.05, "and rests again");

                // With a pill it waits, so the stop button can be reached.
                f.Overlay.Activity("thinking", "");
                f.Run(0.5);
                Point stood = b.Tip;
                Rect stop = f.Stage.StopPad.Bounds;
                f.Pointer = new Point(stop.X + 13, stop.Y + 13);
                f.Run(1);
                Check((b.Tip - stood).Length < 0.01, "a companion with a pill stands still for the pointer");
                f.Pointer = new Point(1100, 120);
                f.Run(1.5);
                Near(b.Tip.X, 1124, 0.5, "and follows when the pointer goes far");

                // Working stays.
                f.Overlay.Activity("working", "");
                f.Run(0.2);
                stood = b.Tip;
                f.Pointer = new Point(80, 600);
                f.Run(1.5);
                Check((b.Tip - stood).Length < 0.01, "stays while it works");

                // A deliberate rest on it makes it clickable.
                f.Heard.Clear();
                f.Pointer = b.Body;
                f.Run(0.1);
                Check(!b.Hot && !f.Stage.BodyPad.Shown, "a pointer that passes does not click it");
                f.Run(0.4);
                Check(b.Hot && f.Stage.BodyPad.Shown, "one that rests on it can");
                f.Stage.BodyPad.Mouse(Touch.Down, new Point(13, 13), InputFacts.User);
                f.Stage.BodyPad.Mouse(Touch.Up, new Point(13, 13), InputFacts.User);
                Equal(Heard(f), "click", "Clicked is raised");
                f.Pointer = new Point(80, 600);
                f.Run(0.1);
                Check(!f.Stage.BodyPad.Shown, "and off it the clicks pass again");
            }
        }

        static void TestFlying()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                Buddy b = f.Stage.Companion;
                f.Pointer = new Point(80, 600);
                Point home = new Point(104, 620);
                f.Run(1);
                Point place = new Point(900, 300);
                f.Overlay.Fly(900, 300, "Search", "preview");
                double time = Math.Max(0.55, Math.Min(1.2, (place - home).Length / 900));
                f.Run(time * 0.5);
                Check(b.Trail(f.Time) != null && b.Trail(f.Time).Count > 3, "a trail in flight");
                f.Run(time * 0.5 + 0.03);
                Near((b.Tip - place).Length, 0, 0.01, "lands on the place");
                Check(b.Look(f.Time).Ripple < 0, "a preview lands without a ring");
                f.Overlay.Activity("working", "");
                f.Run(1);
                Near((b.Tip - place).Length, 0, 0.01, "waits there while it works");
                f.Overlay.Fly(901, 301, "Search", "act");
                f.Run(0.05);
                Check(b.Look(f.Time).Ripple >= 0, "an act right there rings at once");
                Equal(b.PillText, "Search", "the place is named when the activity says nothing else");
                f.Overlay.Fly(400, 500, "", "act");
                f.Run(1.3);
                Near((b.Tip - new Point(400, 500)).Length, 0, 0.01, "flies on");
                f.Overlay.Home();
                f.Run(1.5);
                Near((b.Tip - home).Length, 0, 1, "home is beside the pointer");
                f.Overlay.Activity("idle", "");
                f.Overlay.Fly(500, 200, "", "act");
                f.Run(3);
                Near((b.Tip - home).Length, 0, 1, "an act while idle comes back by itself");

                // Pointing.
                place = new Point(640, 360);
                f.Overlay.Fly(640, 360, "Click File", "point");
                f.Run(1.2);
                Equal(b.PillText, "Click File", "the label is in the pill");
                f.Overlay.Home();
                f.Run(2);
                Near((b.Tip - place).Length, 0, 0.01, "a pointed place keeps it for 6 s");
                f.Run(5);
                Near((b.Tip - home).Length, 0, 1, "then it goes home");
                f.Overlay.Fly(640, 360, "Click File", "point");
                f.Run(30);
                Near((b.Tip - place).Length, 0, 0.01, "without a word it stays");
                f.Overlay.Fly(200, 200, "Now here", "point");
                f.Run(1.3);
                Near((b.Tip - new Point(200, 200)).Length, 0, 0.01, "the next place takes it at once");
                f.Pointer = b.Body;
                f.Run(1);
                Check(!f.Stage.BodyPad.Shown, "it never takes the click on a place it points at");
                f.Pointer = new Point(80, 600);
                f.Overlay.ClearDrawings();
                f.Run(1.5);
                Near((b.Tip - home).Length, 0, 1, "clearing the screen lets it go");
                foreach (double odd in new double[] { double.NaN, double.PositiveInfinity, double.NegativeInfinity }) f.Overlay.Fly(odd, 5, null, null);
                f.Run(0.1);
                Near((b.Tip - home).Length, 0, 1, "a place that is no number moves nothing");
                f.Overlay.Fly(1e9, -1e9, null, "act");
                f.Run(1.3);
                Check(f.Displays[0].Has(b.Tip), "a place off every display is brought in: " + b.Tip);

                OverlaySettings o = new OverlaySettings();
                o.PointerSpeed = "fast";
                f.Overlay.Apply(o);
                f.Overlay.Home();
                f.Run(2);
                f.Overlay.Fly(1200, 200, "", "point");
                f.Run(0.80);
                Near((b.Tip - new Point(1200, 200)).Length, 0, 0.01, "fast is fast");
            }
        }

        static void TestLoose()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                Buddy b = f.Stage.Companion;
                OverlaySettings o = new OverlaySettings();
                o.FollowCursor = false;
                f.Overlay.Apply(o);
                f.Run(1.5);
                Near(b.Alpha, 0, 1e-9, "hidden while idle");
                Check(double.IsInfinity(f.Run(1)), "and nothing runs at all");
                Equal(f.Stage.ShownPanes().Count, 0, "no window is shown");
                f.Pointer = new Point(500, 500);
                f.Overlay.Activity("thinking", "");
                f.Run(0.5);
                Near((b.Tip - new Point(524, 520)).Length, 0, 0.01, "it appears beside the pointer");
                f.Pointer = new Point(900, 100);
                f.Run(1);
                Near((b.Tip - new Point(524, 520)).Length, 0, 0.01, "and does not follow");
                f.Overlay.Activity("idle", "");
                f.Run(0.5);
                Near(b.Alpha, 0, 1e-9, "gone again");
                f.Overlay.Say("Here I am.");
                f.Run(0.5);
                Near(b.Alpha, 1, 1e-9, "a word from it shows it");
                f.Run(5);
                Near(b.Alpha, 0, 1e-9, "for as long as the word is there");
                f.Overlay.Fly(300, 300, "Here", "point");
                f.Run(1.5);
                Check(b.Alpha == 1 && (b.Tip - new Point(300, 300)).Length < 0.01, "it comes to point at something");
                f.Overlay.Home();
                f.Run(7);
                Near(b.Alpha, 0, 1e-9, "and goes after it");
            }
        }

        static void TestPlaces()
        {
            foreach (double s in new double[] { 1, 1.5 })
                using (Fake f = new Fake(1366 * s, 768 * s, s))
                {
                    Buddy b = f.Stage.Companion;
                    Display d = f.Displays[0];
                    int off = 0, covered = 0;
                    for (double x = 2; x < 1366; x += 194)
                        for (double y = 2; y < 728; y += 145)
                        {
                            f.Pointer = new Point(x * s, y * s);
                            f.Overlay.Activity("idle", "");
                            f.Run(1.0);
                            f.Overlay.Activity("thinking", "");
                            f.Run(0.2);
                            Rect body = new Rect(b.Body.X - 10 * s, b.Body.Y - 10 * s, 20 * s, 20 * s), pill = f.Stage.PillPlace;
                            if (!d.Bounds.Contains(body) || !d.Work.Contains(pill)) off++;
                            if (body.Contains(f.Pointer) || pill.Contains(f.Pointer) || body.IntersectsWith(Rect.Inflate(pill, -2, -2))) covered++;
                        }
                    Equal(off, 0, "companion and pill stay on the display at " + s);
                    Equal(covered, 0, "and never on the pointer at " + s);
                }
        }

        static void TestHidden()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                OverlaySettings o = new OverlaySettings();
                o.ShowBuddy = false;
                f.Overlay.Apply(o);
                f.Run(0.5);
                Equal(f.Stage.ShownPanes().Count, 0, "nothing while idle");
                Check(double.IsInfinity(f.Run(0.5)), "and nothing runs");
                f.Overlay.Activity("thinking", "");
                f.Overlay.Say("Hello");
                f.Overlay.Fly(500, 300, "Search", "act");
                f.Run(0.1);
                Check(f.Stage.PillPlace.IsEmpty, "no pill for work");
                f.Overlay.Activity("error", "Can't find Search");
                f.Run(0.3);
                Rect p = f.Stage.PillPlace;
                Near(p.X + p.Width / 2, 683, 1, "an error is shown in the middle");
                Check(p.Bottom <= 728 && p.Top > 640, "at the bottom: " + p);
                f.Pointer = new Point(50, 50);
                f.Run(0.5);
                Equal(f.Stage.PillPlace, p, "and stays there");
                f.Run(4);
                Check(f.Stage.PillPlace.IsEmpty, "for 4 s");
                f.Overlay.Activity("waiting", "");
                f.Run(0.3);
                Check(!f.Stage.PillPlace.IsEmpty, "a wait is shown");
                f.Overlay.Activity("idle", "");
                f.Overlay.Fly(700, 300, "It is here", "point");
                f.Run(0.3);
                p = f.Stage.PillPlace;
                Near(p.X + p.Width / 2, 700, 1, "a pointed place gets its label");
                Check(!p.IsEmpty && !p.Contains(new Point(700, 300)), "next to it");
                f.Overlay.Home();
                f.Run(7);
                Check(f.Stage.PillPlace.IsEmpty, "until it goes home");
            }
        }

        static void TestStill()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                OverlaySettings o = new OverlaySettings();
                o.ReduceMotion = true;
                f.Overlay.Apply(o);
                Buddy b = f.Stage.Companion;
                f.Run(0.3);
                f.Overlay.Fly(900, 300, "Search", "act");
                f.Run(0.02);
                Near((b.Tip - new Point(900, 300)).Length, 0, 0.01, "no flight: it is there");
                Check(b.Trail(f.Time) == null && b.Look(f.Time).Ripple < 0, "no trail, no ring");
                f.Overlay.Activity("thinking", "");
                f.Run(1);
                Check(b.Look(f.Time).Sweep < 0, "no band");
                Check(f.Run(0.3) >= 0.05, "no frames for it");
                f.Overlay.Activity("error", "No");
                f.Run(0.1);
                Near(b.Shake(f.Time), 0, 1e-9, "no shake");
                f.Draw("key", 1, "kind", "pen", "points", Fake.Points(100, 100, 500, 100));
                f.Run(0.2);
                Near(f.Stage.Drawings.Items[0].Progress(f.Time, true), 1, 1e-9, "ink is there at once");
            }
        }

        // ---- the question ----

        static void Click(Fake f, Part part, InputFacts down, InputFacts up)
        {
            AskView v = f.Stage.AskView;
            if (v == null) return;
            Rect r = part == Part.Allow ? v.AllowAt : v.CancelAt;
            Point p = new Point(r.X + r.Width / 2, r.Y + r.Height / 2);
            Pane pane = f.Stage.AskPane;
            pane.Mouse(Touch.Move, p, down);
            pane.Mouse(Touch.Down, p, down);
            if (f.Stage.AskPane != null) pane.Mouse(Touch.Up, p, up);
        }

        static void Click(Fake f, Part part, InputFacts who) { Click(f, part, who, who); }

        static InputFacts Tagged
        {
            get
            {
                InputFacts f = InputFacts.User;
                f.Ours = true;
                return f;
            }
        }

        static void TestConfirm()
        {
            InputFacts user = InputFacts.User, ours = Tagged, program = new InputFacts();
            using (Fake f = new Fake(1366, 768, 1))
            {
                f.Run(0.3);
                f.Overlay.Confirm("a", "Press Send?", "Mail", 15);
                f.Run(0.2);
                Equal(f.Stage.Companion.Showing, Mood.Waiting, "the companion waits");
                Check(f.Stage.PillPlace.IsEmpty, "the question is there instead of its pill");
                Click(f, Part.Allow, user);
                Equal(Heard(f), "", "Allow in the first half second is ignored");
                // Pressed too early, let go in time.
                AskView v = f.Stage.AskView;
                Point allow = new Point(v.AllowAt.X + 9, v.AllowAt.Y + 9), cancel = new Point(v.CancelAt.X + 9, v.CancelAt.Y + 9);
                f.Stage.AskPane.Mouse(Touch.Down, allow, user);
                f.Run(0.6);
                f.Stage.AskPane.Mouse(Touch.Up, allow, user);
                Equal(Heard(f), "", "a press from before does not count");
                Click(f, Part.Allow, ours);
                Equal(Heard(f), "", "Freefall's own click is ignored");
                Check(!f.Stage.Open.Hinting(f.Time), "without a word");
                Click(f, Part.Allow, program);
                Equal(Heard(f), "", "a click a program sent or posted is ignored");
                Check(f.Stage.Open.Hinting(f.Time), "and the pill says why");
                f.Run(0.1);
                Click(f, Part.Allow, user, program);
                Equal(Heard(f), "", "half a real click is none");
                allow = new Point(v.AllowAt.X + 9, v.AllowAt.Y + 9);
                cancel = new Point(v.CancelAt.X + 9, v.CancelAt.Y + 9);
                f.Stage.AskPane.Mouse(Touch.Down, allow, user);
                f.Stage.AskPane.Mouse(Touch.Up, cancel, user);
                Equal(Heard(f), "", "pressed on Allow, let go on Cancel: nothing");
                f.Stage.AskPane.Mouse(Touch.Up, allow, user);
                Equal(Heard(f), "", "a release alone: nothing");
                f.Run(2.6);
                Check(!f.Stage.Open.Hinting(f.Time), "the hint goes");
                f.Run(0.1);
                Click(f, Part.Allow, user);
                Equal(Heard(f), "answer a yes", "a real click allows");
                Click(f, Part.Allow, user);
                Click(f, Part.Cancel, user);
                Equal(Heard(f), "", "only once");
                Check(f.Stage.AskPane != null && f.Stage.AskPane.Shown, "the window stays a moment, so a second click falls on it");
                f.Run(0.5);
                Check(f.Stage.AskPane == null && f.Stage.Open == null, "and is gone");

                f.Overlay.Confirm("b", "Delete?", null, 15);
                f.Run(0.05);
                Click(f, Part.Cancel, user);
                Equal(Heard(f), "answer b no", "Cancel counts at once");
                f.Run(0.5);
                f.Overlay.Confirm("c", "Delete?", null, 15);
                f.Run(0.05);
                Click(f, Part.Cancel, ours);
                Equal(Heard(f), "answer c no", "Cancel counts whoever clicks it");
                f.Run(0.5);

                f.Overlay.Confirm("d", "First?", null, 15);
                f.Run(1);
                f.Overlay.Confirm("e", "Second?", null, 15);
                f.Run(0.2);
                Equal(f.Stage.Open.Id, "e", "only the last question is shown");
                Click(f, Part.Allow, user);
                Equal(Heard(f), "", "with its own half second");
                f.Overlay.ConfirmEnd("d");
                f.Run(0.5);
                Check(f.Stage.Open != null, "the end of another question changes nothing");
                Click(f, Part.Allow, user);
                Equal(Heard(f), "answer e yes", "the answer is for the one that is shown");
            }
        }

        static void TestConfirmEnds()
        {
            InputFacts user = InputFacts.User;
            using (Fake f = new Fake(1366, 768, 1))
            {
                f.Run(0.3);
                f.Overlay.Confirm("f", "Wait?", null, 3);
                f.Run(1);
                f.Overlay.ConfirmEnd("f");
                f.Run(0.05);
                Check(f.Stage.Open == null, "ConfirmEnd takes it away");
                Click(f, Part.Allow, user);
                Equal(Heard(f), "", "and a late click does nothing");
                f.Run(0.5);
                Check(f.Stage.AskPane == null, "the window goes too");

                f.Overlay.Confirm("g", "Wait?", null, 3);
                f.Run(2.9);
                Near(f.Stage.Open.Left(f.Time), 0.1, 0.03, "the seconds run down");
                f.Run(0.3);
                Click(f, Part.Allow, user);
                Equal(Heard(f), "", "at zero Allow is over: the engine has said no");
                f.Run(2.5);
                Check(f.Stage.AskPane == null, "a question whose end got lost goes by itself");
                Equal(Heard(f), "", "without an answer of ours");

                f.Overlay.Confirm(null, null, null, double.NaN);
                f.Run(60);
                Check(f.Stage.Open != null && !f.Stage.Open.Timed, "no time given: it stays until it is answered");
                f.Overlay.ConfirmEnd(null);
                f.Run(0.5);
                Check(f.Stage.Open == null, "an end without a name ends what is shown");
                f.Overlay.Confirm("h", new string('m', 5000) + " \u202Egnp", new string('x', 9000), 1e99);
                f.Run(1);
                Check(f.Displays[0].Work.Contains(f.Stage.AskPlace), "very long texts still fit: " + f.Stage.AskPlace);
                f.Overlay.ConfirmEnd("h");
                f.Run(0.5);
                f.Overlay.Activity("working", "");
                f.Overlay.Confirm("i", "Go?", null, 9);
                f.Run(0.2);
                f.Overlay.Activity("idle", "");
                f.Run(0.2);
                Check(f.Stage.Open != null, "a new activity does not take the question away");
                f.Overlay.ConfirmEnd("i");
                f.Run(0.6);
                Equal(f.Stage.Companion.Showing, Mood.Idle, "after it the companion shows what it did before");
            }
        }

        static void TestConfirmPlaces()
        {
            foreach (double s in new double[] { 1, 1.5 })
                using (Fake f = new Fake(1366 * s, 768 * s, s))
                {
                    Display d = f.Displays[0];
                    int off = 0, covers = 0, under = 0;
                    for (double x = 5; x < 1366; x += 226)
                        for (double y = 5; y < 728; y += 144)
                        {
                            Point target = new Point(x * s, y * s);
                            f.Pointer = new Point((1366 - x) * s, (728 - y) * s);
                            f.Overlay.Fly(target.X, target.Y, "", "preview");
                            f.Run(1.3);
                            f.Overlay.Confirm("q", "Press Send in Mail?", y % 2 == 0 ? "To everyone in Finance" : "", 15);
                            f.Run(0.1);
                            Rect r = f.Stage.AskPlace;
                            if (!d.Work.Contains(r)) off++;
                            if (Rect.Inflate(r, 4, 4).Contains(target)) covers++;
                            if (r.Contains(f.Pointer)) under++;
                            f.Overlay.ConfirmEnd("q");
                            f.Run(0.5);
                        }
                    Equal(off, 0, "the question is on the display at " + s);
                    Equal(covers, 0, "never over what it is about at " + s);
                    Equal(under, 0, "nor under the pointer at " + s);
                    OverlaySettings o = new OverlaySettings();
                    o.ShowBuddy = false;
                    f.Overlay.Apply(o);
                    f.Overlay.Confirm("z", "Press Send?", "", 15);
                    f.Run(0.1);
                    Rect alone = f.Stage.AskPlace;
                    Near(alone.X + alone.Width / 2, 683 * s, 2, "without a companion in the middle");
                    Check(alone.Bottom <= 728 * s && alone.Top > 600 * s, "at the bottom");
                }
        }

        // ---- drawings ----

        static void TestDrawings()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                f.Pointer = new Point(50, 700);
                f.Run(0.3);
                Board b = f.Stage.Drawings;
                f.Draw("key", 1, "kind", "box", "x", 100, "y", 100, "w", 200, "h", 40, "label", "Here");
                f.Run(0.2);
                double k = b.Items[0].Progress(f.Time, false);
                Check(k > 0.2 && k < 1, "it is drawn, not switched on: " + k);
                f.Run(6);
                Near(b.Items[0].Alpha(f.Time), 1, 1e-9, "a drawing stays 6 s");
                f.Run(0.6);
                Check(b.Count == 1 && b.Items[0].Alpha(f.Time) < 0.95, "then fades");
                f.Run(0.8);
                Equal(b.Count, 0, "and is gone");
                f.Run(2.5);
                Check(f.Stage.HitPane(new Point(5, 5)) == null, "its windows go too");

                f.Draw("key", 2, "kind", "box", "x", 100, "y", 100, "w", 200, "h", 40, "keep", true, "id", "save");
                f.Run(300);
                Equal(b.Count, 1, "a kept one stays");
                Check(f.Run(0.1) >= 0.05, "without a frame");
                f.Draw("key", 3, "kind", "ellipse", "x", 500, "y", 100, "w", 200, "h", 40, "id", "save");
                f.Run(0.1);
                Check(b.Count == 1 && b.Items[0].Shape == Shape.Ellipse, "the same id takes its place");
                f.Run(8);
                Equal(b.Count, 0, "and is not kept any more");

                // The user clears.
                for (int i = 0; i < 3; i++) f.Draw("key", i, "kind", "label", "x", 160 + 40 * i, "y", 300, "text", "n" + i, "id", i == 1 ? null : "id" + i);
                f.Heard.Clear();
                f.Overlay.ClearDrawings();
                Equal(Heard(f), "cleared [id0,id2]", "the engine hears the names");
                f.Overlay.ClearDrawings();
                Equal(Heard(f), "", "but nothing when there was nothing");
                f.Draw("key", 1, "kind", "line", "points", Fake.Points(10, 10, 300, 300), "id", "l");
                f.Order("clear");
                Check(Heard(f) == "" && b.Count == 0, "nor when the model clears");

                // Switched off and on.
                f.Overlay.Apply(new OverlaySettings());
                f.Draw("key", 1, "kind", "label", "x", 300, "y", 300, "text", "t", "id", "a", "keep", true);
                OverlaySettings o = new OverlaySettings();
                o.Draw = false;
                f.Overlay.Apply(o);
                string heard = Heard(f);
                Check(b.Count == 0 && heard == "paused [a]", "off: what was there goes, " + heard);
                f.Draw("key", 2, "kind", "label", "x", 300, "y", 300, "text", "t");
                Equal(b.Count, 0, "and nothing new comes");
                f.Overlay.Apply(new OverlaySettings());
                Equal(Heard(f), "resumed []", "on again");
            }
        }

        static void TestDrawingLimits()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                f.Run(0.2);
                Board b = f.Stage.Drawings;
                for (int i = 0; i < 24; i++) f.Draw("key", 100 + i, "kind", "label", "x", 60 + 40 * i, "y", 300, "text", "n" + i, "keep", i < 3);
                Equal(b.Standing, 24, "24 fit");
                f.Draw("key", 200, "kind", "label", "x", 600, "y", 400, "text", "one more");
                Equal(b.Standing, 24, "never more");
                Check(b.Find("100") != null && b.Find("101") != null && b.Find("102") != null, "kept ones stay");
                Check(b.Find("103").Leaving, "the oldest one that is not kept goes");
                f.Run(0.4);
                Check(b.Find("103") == null && b.Find("104") != null, "quickly");
                f.Order("clear");
                Equal(b.Count, 0, "clear");
                for (int i = 0; i < 24; i++) f.Draw("key", i, "kind", "label", "x", 60 + 40 * i, "y", 300, "text", "n" + i, "keep", true);
                f.Draw("key", 99, "kind", "label", "x", 600, "y", 400, "text", "one more");
                Check(b.Count == 24 && b.Find("99") == null, "with 24 kept ones a new one is left out");
                f.Order("erase", "key", 5);
                f.Order("erase", "key", 5);
                f.Order("erase", "key", "nobody");
                f.Order("erase");
                Check(b.Count == 23 && b.Find("5") == null, "erase by key");
                f.Order("move", "key", 6, "dx", 30, "dy", -12.5);
                Near(b.Find("6").X, 60 + 40 * 6 + 30, 1e-9, "move x");
                Near(b.Find("6").Y, 287.5, 1e-9, "move y");
                f.Order("move", "key", 6, "dx", "a", "dy", null);
                Near(b.Find("6").X, 60 + 40 * 6 + 30, 1e-9, "a move without numbers moves nothing");
                f.Order("move", "key", 6L, "dx", 1m, "dy", 1f);
                Near(b.Find("6").X, 60 + 40 * 6 + 31, 1e-9, "any kind of number will do");
            }
        }

        static void TestInk()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                f.Pointer = new Point(50, 600);
                f.Run(0.5);
                Board b = f.Stage.Drawings;
                f.Draw("key", 5, "kind", "pen", "points", Fake.Points(400, 300, 750, 300), "speed", 700);
                OnScreen.Drawing ink = b.Items[0];
                Near(ink.DrawTime, 0.5, 1e-6, "350 at 700 a second");
                Check(ink.Start > f.Time + 0.5, "it starts when the companion is there");
                f.Run(ink.Start - f.Time + 0.25);
                Near(ink.Progress(f.Time, false), 0.5, 0.05, "half way");
                Near(f.Stage.Companion.Tip.X, 575, 20, "the companion holds the pen");
                f.Run(0.5);
                Near(f.Stage.Companion.Tip.X, 750, 1, "to the end");
                f.Run(3);
                Near(f.Stage.Companion.Tip.X, 74, 1, "and goes back");
                f.Order("clear");
                f.Draw("key", 6, "kind", "marker", "points", Fake.Points(0, 300, 1300, 300));
                Near(b.Items[0].DrawTime, 1300 / 900.0, 1e-6, "a marker is faster");
                f.Draw("key", 7, "kind", "stroke", "points", Fake.Points(0, 300, 10, 300));
                Near(b.Items[1].DrawTime, 0.2, 1e-6, "never under 0.2 s");
                f.Draw("key", 8, "kind", "pen", "points", Fake.Points(0, 0, 1300, 700, 0, 700, 1300, 0, 0, 0), "speed", 50);
                Near(b.Items[2].DrawTime, 6, 1e-6, "nor over 6");
                OverlaySettings o = new OverlaySettings();
                o.ShowBuddy = false;
                f.Overlay.Apply(o);
                f.Draw("key", 9, "kind", "pen", "points", Fake.Points(400, 300, 750, 300));
                Near(b.Find("9").Start, f.Time, 1e-6, "without a companion the ink starts at once");
            }
        }

        static void TestDrawingClicks()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                f.Pointer = new Point(50, 700);
                OverlaySettings o = new OverlaySettings();
                o.ShowBuddy = false;
                f.Overlay.Apply(o);
                f.Draw("key", 1, "kind", "box", "x", 300, "y", 200, "w", 300, "h", 100, "label", "Here", "id", "b");
                f.Draw("key", 2, "kind", "arrow", "points", Fake.Points(700, 500, 1000, 400), "id", "a");
                f.Draw("key", 3, "kind", "step", "x", 200, "y", 600, "n", 3);
                f.Draw("key", 4, "kind", "card", "x", 900, "y", 100, "text", "A note");
                f.Run(1);
                Pane hits = f.Stage.HitPane(new Point(5, 5));
                Check(hits.TakesClicks, "a window takes the clicks");
                Check(f.Pixel(hits, new Point(300, 250)).A > 0, "the outline takes a click");
                Check(f.Pixel(hits, new Point(305, 250)).A > 0, "with a band around it");
                Equal((int)f.Pixel(hits, new Point(450, 250)).A, 0, "the inside of a box passes it on");
                Equal((int)f.Pixel(hits, new Point(312, 250)).A, 0, "right next to the band too");
                Rect label = f.Stage.LaidOut(f.Stage.Drawings.Find("1")).Label;
                Check(f.Pixel(hits, new Point(label.X + 20, label.Y + 10)).A > 0, "the label takes it");
                Check(f.Pixel(hits, new Point(200, 600)).A > 0, "the badge takes it");
                Equal((int)f.Pixel(hits, new Point(50, 400)).A, 0, "the rest of the display is the app's");
                int most = 0;
                foreach (Point p in new Point[] { new Point(300, 250), new Point(200, 600), new Point(label.X + 20, label.Y + 10) }) most = Math.Max(most, f.Pixel(hits, p).A);
                Check(most <= 3, "and nobody sees that window: alpha " + most);

                f.Heard.Clear();
                hits.Mouse(Touch.Down, new Point(450, 250), InputFacts.User);
                hits.Mouse(Touch.Up, new Point(450, 250), InputFacts.User);
                Equal(Heard(f), "", "a click inside is not for the box");
                hits.Mouse(Touch.Down, new Point(300, 250), Tagged);
                hits.Mouse(Touch.Up, new Point(300, 250), Tagged);
                Equal(Heard(f), "", "Freefall's own click takes nothing away");
                hits.Mouse(Touch.Move, new Point(300, 250), InputFacts.User);
                f.Run(0.1);
                Check(f.Stage.Hover == f.Stage.Drawings.Find("1"), "the pointer on the outline finds the box");
                Rect close = f.Stage.LaidOut(f.Stage.Hover).Close;
                Check(f.Pixel(hits, new Point(close.X + 9, close.Y + 3)).A > 200, "its close button is there");
                hits.Mouse(Touch.Leave, new Point(), new InputFacts());
                f.Run(0.5);
                Check(f.Stage.Hover != null, "and waits for the pointer to reach it");
                f.Run(0.5);
                Check(f.Stage.Hover == null, "but not for long");
                hits.Mouse(Touch.Move, new Point(300, 250), InputFacts.User);
                f.Run(0.1);
                Point x = new Point(close.X + 9, close.Y + 9);
                hits.Mouse(Touch.Move, x, InputFacts.User);
                hits.Mouse(Touch.Down, x, InputFacts.User);
                hits.Mouse(Touch.Up, x, InputFacts.User);
                Equal(Heard(f), "dismissed [b]", "the close button takes it away");
                Laid arrow = f.Stage.LaidOut(f.Stage.Drawings.Find("2"));
                Point on = arrow.Line[arrow.Line.Count / 2];
                hits.Mouse(Touch.Down, on, InputFacts.User);
                hits.Mouse(Touch.Up, on, InputFacts.User);
                Equal(Heard(f), "dismissed [a]", "a click on the curve of an arrow too");
                hits.Mouse(Touch.Down, new Point(200, 600), InputFacts.User);
                hits.Mouse(Touch.Up, new Point(200, 600), InputFacts.User);
                Equal(Heard(f), "dismissed []", "one without a name is reported without one");
                Rect card = f.Stage.LaidOut(f.Stage.Drawings.Find("4")).Card;
                hits.Mouse(Touch.Down, new Point(card.X + 30, card.Y + 30), InputFacts.User);
                hits.Mouse(Touch.Up, new Point(card.X + 30, card.Y + 30), InputFacts.User);
                f.Run(0.1);
                Check(Heard(f) == "dismissed []" && f.Stage.Drawings.Count == 0, "the whole card takes a click");
            }
        }

        static void TestHostileDrawings()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                f.Run(0.2);
                Board b = f.Stage.Drawings;
                f.Overlay.Draw(null);
                f.Overlay.Draw(new Dictionary<string, object>());
                f.Order("explode", "key", 1);
                f.Order("add");
                f.Order("add", "shape", "box");
                f.Order("add", "shape", new object[] { 1, 2 });
                f.Order("add", "shape", null);
                object[] bad = { null, "x", double.NaN, double.PositiveInfinity, 1e300, -1e300, decimal.MaxValue, long.MaxValue, new object[0], new Dictionary<string, object>(), true, "" };
                string[] kinds = { "box", "ellipse", "circle", "line", "arrow", "stroke", "pen", "marker", "step", "label", "card", "text", "answer", "hologram", "", null, "BOX" };
                string[] keys = { "key", "id", "x", "y", "w", "h", "points", "text", "label", "n", "color", "width", "speed", "keep", "straight" };
                Random random = new Random(3);
                int made = 0;
                foreach (string kind in kinds)
                    for (int i = 0; i < 60; i++)
                    {
                        Dictionary<string, object> m = new Dictionary<string, object>();
                        m["kind"] = kind;
                        foreach (string k in keys)
                        {
                            int roll = random.Next(5);
                            if (roll == 0) continue;
                            if (roll == 1) m[k] = bad[random.Next(bad.Length)];
                            else if (k == "points")
                                m[k] = random.Next(3) == 0 ? new object[] { new object[] { 1 }, "no", null, new object[] { 2, 3, 4 }, new object[] { "a", 5 } }
                                    : Fake.Points(random.Next(1366), random.Next(768), random.Next(1366), random.Next(768), random.Next(1366), random.Next(768));
                            else if (k == "text" || k == "label" || k == "id") m[k] = "word " + random.Next(99);
                            else if (k == "color") m[k] = "#" + random.Next(0xFFFFFF).ToString("X6");
                            else if (k == "keep" || k == "straight") m[k] = random.Next(2) == 0;
                            else m[k] = random.Next(1400);
                        }
                        f.Order("add", "shape", m);
                        made++;
                        if (i % 6 == 0) f.Run(0.05);
                    }
                Check(b.Standing <= Board.Most, made + " random drawings leave at most 24: " + b.Standing);
                Check(f.Stage.CardCount <= 3, "and at most 3 answers: " + f.Stage.CardCount);
                f.Order("clear");

                f.Draw("key", 1, "kind", "box", "x", 5000, "y", 5000, "w", 20, "h", 20, "keep", true);
                f.Run(0.1);
                Equal(b.Count, 0, "one that is on no display is dropped");
                f.Draw("key", 2, "kind", "box", "x", -59000, "y", -59000, "w", 59999, "h", 59999.5, "keep", true);
                f.Draw("key", 3, "kind", "circle", "x", 600, "y", 300, "w", 50000, "keep", true);
                f.Draw("key", 4, "kind", "arrow", "points", Fake.Points(-50000, -50000, 50000, 50000), "keep", true, "width", 1e4);
                object[] many = new object[50000];
                for (int i = 0; i < many.Length; i++) many[i] = new object[] { random.Next(1366), random.Next(768) };
                f.Draw("key", 5, "kind", "stroke", "points", many, "keep", true);
                Stopwatch t = Stopwatch.StartNew();
                f.Run(0.1);
                Check(t.ElapsedMilliseconds < 3000, "huge shapes are laid out in " + t.ElapsedMilliseconds + " ms");
                Check(b.Count >= 3, "and shown");
                f.Order("clear");
                f.Draw("key", 6, "kind", "label", "x", 1365, "y", 767, "text", "At the very corner of the display", "keep", true);
                f.Run(0.2);
                Rect label = f.Stage.LaidOut(b.Items[0]).Label;
                Check(new Rect(0, 0, 1366, 768).Contains(label), "a label is kept on the display: " + label);
                f.Draw("key", 7, "kind", "circle", "x", 300, "y", 300, "w", 40, "color", "#11223300");
                Equal((int)b.Find("7").Color.A, 0x40, "never fainter than a quarter");
                f.Draw("key", 8, "kind", "circle", "x", 300, "y", 300, "w", 40, "color", "blueish");
                Equal(b.Find("8").Color, Palette.Canopy, "an unknown colour is the usual one");
            }
        }

        static void TestStorm()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                f.Run(0.2);
                Stopwatch t = Stopwatch.StartNew();
                int orders = 0;
                for (int i = 0; i < 20000; i++)
                {
                    f.Draw("key", i, "kind", i % 3 == 0 ? "box" : i % 3 == 1 ? "label" : "step", "x", i * 7 % 1300, "y", i * 13 % 700, "w", 80, "h", 30, "text", "t", "n", i % 99, "label", "l");
                    f.Overlay.Level(i % 100 / 100.0);
                    f.Overlay.Activity(i % 2 == 0 ? "thinking" : "working", "Step " + i);
                    f.Overlay.Fly(i * 3 % 1366, i * 5 % 768, "x", "act");
                    orders += 4;
                    if (i % 5 == 0) { f.Order("move", "key", i - 3, "dx", 2, "dy", 2); orders++; }
                    if (i % 11 == 0) { f.Order("erase", "key", i - 5); orders++; }
                    if (i % 50 == 0) { f.Overlay.Say("Message " + i); orders++; }
                    if (i % 70 == 0) { f.Overlay.Confirm("q" + i, "Go?", "", 15); orders++; }
                }
                long took = t.ElapsedMilliseconds;
                Check(took < 4000, orders + " orders take " + took + " ms");
                t.Restart();
                f.Run(1);
                Check(t.ElapsedMilliseconds < 4000, "and the second after them " + t.ElapsedMilliseconds + " ms");
                Check(f.Stage.Drawings.Count <= Board.Most + 6, "no more pictures than allowed: " + f.Stage.Drawings.Count);
                Equal(f.Stage.Open.Id, "q19950", "the last question is up");
                Console.WriteLine("    " + orders + " orders in " + took + " ms");
            }
        }

        static void TestDisplays()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                Display second = Fake.Screen(new Rect(1366, -200, 2560, 1440), 1.5), left = Fake.Screen(new Rect(-1280, 0, 1280, 1024), 1);
                f.Displays.Add(second);
                f.Displays.Add(left);
                Buddy b = f.Stage.Companion;
                f.Pointer = new Point(2000, 400);
                f.Run(1.5);
                Near(b.Tip.X, 2000 + 36, 0.5, "the distance grows with the scale of the display");
                f.Overlay.Fly(-600, 500, "There", "point");
                f.Run(2.2);
                Near((b.Tip - new Point(-600, 500)).Length, 0, 0.01, "flies to a display with negative places");
                Near(b.Scale, 1, 1e-9, "and takes its scale");
                f.Draw("key", 1, "kind", "box", "x", 1200, "y", 100, "w", 400, "h", 200, "keep", true);
                f.Run(0.6);
                Check(f.Stage.HitPane(new Point(5, 5)) != null && f.Stage.HitPane(new Point(2000, 100)) != null, "a box over two displays is on both");
                Check(f.Stage.HitPane(new Point(-600, 100)) == null, "and not on the third");
                Pane other = f.Stage.HitPane(new Point(2000, 100));
                Check(f.Pixel(other, new Point(1600, 200)).A > 0, "its right edge is in the right place there");
                Equal((int)f.Pixel(other, new Point(1500, 200)).A, 0, "and only there");

                // One goes away.
                f.Overlay.Confirm("q", "Go?", "", 60);
                f.Run(0.2);
                f.Displays.Remove(left);
                f.Stage.DisplaysChanged();
                f.Run(0.5);
                bool on = false;
                foreach (Display d in f.Displays) on |= d.Bounds.Contains(f.Stage.AskPlace);
                Check(on, "the question moves to a display that is there: " + f.Stage.AskPlace);
                f.Overlay.ConfirmEnd("q");
                f.Overlay.ClearDrawings();
                f.Run(2);
                on = false;
                foreach (Display d in f.Displays) on |= d.Has(b.Tip);
                Check(on, "so does the companion: " + b.Tip);

                // All of them (the computer locks), and back.
                List<Display> all = new List<Display>(f.Displays);
                f.Displays.Clear();
                f.Stage.DisplaysChanged();
                f.Overlay.Fly(5, 5, "x", "act");
                f.Overlay.Confirm("r", "Go?", "", 60);
                f.Draw("key", 9, "kind", "label", "x", 50, "y", 50, "text", "t", "keep", true);
                f.Run(0.3);
                f.Pointer = new Point(double.NaN, double.NaN);
                f.Run(0.3);
                f.Displays.AddRange(all);
                f.Run(1.5);
                Check(f.Stage.AskPane != null && f.Stage.AskPane.Shown, "back again, the question is there");
                f.Pointer = new Point(300, 300);

                // The theme changes while everything is up.
                Palette.Dark = false;
                f.Run(0.2);
                Check(f.Stage.AskView != null && !f.Stage.LaidOut(f.Stage.Drawings.Items[0]).Dark, "the theme reaches everything");
                Palette.Dark = true;
                f.Run(0.2);
            }
        }

        // ---- answers ----

        static Pane CardPane(Fake f)
        {
            return f.Stage.ShownPanes().Find(delegate(Pane p) { return p.Content is AnswerView; });
        }

        static void TestAnswer()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                f.Run(0.2);
                f.Draw("key", 1, "kind", "answer", "text", "Short **answer**.", "id", "a");
                f.Run(0.1);
                Pane card = CardPane(f);
                Near(card.Bounds.Width, 380, 0.5, "380 wide");
                Check(card.Bounds.Height < 120, "as high as its text: " + card.Bounds.Height);
                Near(card.Bounds.Right, 1350, 0.5, "at the right");
                Near(card.Bounds.Top, 48, 0.5, "under the buttons of a maximized window");
                f.Run(100);
                Equal(f.Stage.CardCount, 1, "it stays until it is closed");
                f.Draw("key", 2, "kind", "answer", "text", Shots.LongAnswer);
                f.Run(0.1);
                Equal(f.Stage.CardCount, 1, "the next answer takes the place of the last");
                AnswerView v = f.Stage.CardView(0);
                card = CardPane(f);
                Near(card.Bounds.Height, 420, 0.5, "never higher than 420");
                card.Picture();
                Check(v.Box.ExtentHeight > v.Box.ViewportHeight + 50, "the rest scrolls: " + v.Box.ExtentHeight + " in " + v.Box.ViewportHeight);
                Equal(v.Selected, "", "nothing is selected");
                v.Drag(new Point(15, 5), new Point(300, 40));
                Check(v.Selected.Length > 10, "the text can be selected: " + v.Selected);
                Check(!v.Box.Focusable && !v.Box.IsKeyboardFocusWithin, "without the focus");
                Point first = v.Box.Selection.Start.GetCharacterRect(LogicalDirection.Forward).TopLeft;
                Point inCard = v.Box.TranslatePoint(new Point(first.X + 1, first.Y + 2), v);
                Color mark = f.Pixel(card, new Point(card.Bounds.X + inCard.X, card.Bounds.Y + inCard.Y));
                Check(mark.R > mark.B + 30, "and is seen to be selected: " + mark);
                f.Draw("key", 3, "kind", "answer", "text", "Placed", "x", 100, "y", 100, "id", "p");
                f.Run(0.1);
                Equal(f.Stage.CardCount, 2, "one with a place of its own is another card");
                f.Order("move", "key", 3, "dx", 50, "dy", 0);
                f.Run(0.1);
                for (int i = 0; i < 9; i++) f.Draw("key", 10 + i, "kind", "answer", "text", "Placed", "x", 100 + 50 * i, "y", 100);
                f.Run(0.1);
                Equal(f.Stage.CardCount, 3, "never more than 3");
                f.Heard.Clear();
                f.Overlay.ClearDrawings();
                Check(f.Stage.CardCount == 0 && Heard(f).StartsWith("cleared"), "they go with the drawings");
                f.Draw("key", 1, "kind", "answer", "text", "x", "id", "a");
                f.Run(0.1);
                f.Stage.CardView(0).Closed();
                Equal(Heard(f), "dismissed [a]", "Close is reported");
                Equal(f.Stage.CardCount, 0, "and takes it away");
                f.Draw("key", 1, "kind", "answer", "text", "x", "id", "a");
                f.Order("erase", "key", 1);
                Equal(f.Stage.CardCount, 0, "erase works for answers");
            }
        }

        static void TestWriting()
        {
            using (Fake f = new Fake(1366, 768, 1))
            {
                f.Run(0.2);
                f.Draw("key", 1, "kind", "answer", "text", "## Export", "partial", true);
                f.Run(0.1);
                AnswerView v = f.Stage.CardView(0);
                Check(v.Writing && !v.CanCopy, "a partial answer says it is being written and offers no Copy");
                Pane card = CardPane(f);
                double top = card.Bounds.Top, height = card.Bounds.Height;
                int made = 0;
                for (int n = 20; n < Shots.LongAnswer.Length; n += 20)
                {
                    f.Draw("key", 1, "kind", "answer", "text", Shots.LongAnswer.Substring(0, n), "partial", true);
                    made++;
                    f.Run(0.05);
                }
                f.Run(0.3);
                Check(f.Stage.CardView(0) == v && f.Stage.CardCount == 1, made + " pieces go to the same card");
                Check(CardPane(f) == card && card.Bounds.Top == top && card.Bounds.Height > height, "which grows where it is");
                card.Picture();
                Near(v.Box.VerticalOffset, v.Box.ExtentHeight - v.Box.ViewportHeight, 2, "a reader at the end stays at the end");
                v.Box.ScrollToVerticalOffset(60);
                card.Picture();
                f.Draw("key", 1, "kind", "answer", "text", Shots.LongAnswer + "\n\nOne more line.", "partial", true);
                f.Run(0.4);
                card.Picture();
                Near(v.Box.VerticalOffset, 60, 1, "one who scrolled up keeps the place");
                f.Draw("key", 1, "kind", "answer", "text", Shots.LongAnswer + "\n\nOne more line. Done.");
                f.Run(0.05);
                Check(!v.Writing && v.CanCopy && f.Stage.CardView(0) == v, "the whole answer has Copy at once, on the same card");
                Check(Plain(v.Box.Document).Contains("One more line. Done."), "with all of its text");
                f.Draw("key", 2, "kind", "answer", "text", "Something else.");
                f.Run(0.1);
                Check(f.Stage.CardView(0) != v && f.Stage.CardCount == 1, "the next reply starts over");
            }
        }

        // On a display at 150% the same card and question have the same size in its units.
        static void TestScaled()
        {
            double[] card = new double[2], ask = new double[2];
            for (int i = 0; i < 2; i++)
            {
                double s = i == 0 ? 1 : 1.5;
                using (Fake f = new Fake(1366 * s, 768 * s, s))
                {
                    f.Pointer = new Point(600 * s, 300 * s);
                    f.Run(0.2);
                    f.Draw("key", 1, "kind", "answer", "text", "One line.", "partial", true);
                    f.Run(0.3);
                    f.Draw("key", 1, "kind", "answer", "text", "One line. Then some more of them, so that the text needs two lines in all.");
                    f.Run(0.3);
                    card[i] = CardPane(f).Bounds.Height / s;
                    f.Overlay.Confirm("a", "Press Send?", "", 15);
                    f.Run(1);
                    Click(f, Part.Allow, new InputFacts());
                    f.Run(0.1);
                    ask[i] = f.Stage.AskPlace.Width / s;
                }
            }
            Near(card[1], card[0], 3, "a grown card");
            Near(ask[1], ask[0], 20, "a question with its hint");
        }

        static string Plain(FlowDocument d) { return new TextRange(d.ContentStart, d.ContentEnd).Text.Replace("\r\n", "\n"); }

        static int Elements<T>(DependencyObject root) where T : class
        {
            int n = 0;
            foreach (object o in LogicalTreeHelper.GetChildren(root))
            {
                if (o is T) n++;
                DependencyObject d = o as DependencyObject;
                if (d != null) n += Elements<T>(d);
            }
            return n;
        }

        static string Show(List<Markdown.Bit> bits)
        {
            StringBuilder s = new StringBuilder();
            foreach (Markdown.Bit b in bits)
                s.Append('{').Append(b.Bold ? "b" : "").Append(b.Italic ? "i" : "").Append(b.Strike ? "s" : "").Append(b.Code ? "c" : "").Append(b.Quiet ? "q" : "").Append(':').Append(b.Text).Append('}');
            return s.ToString();
        }

        static void TestMarkdown()
        {
            Equal(Show(Markdown.Bits("plain")), "{:plain}", "plain");
            Equal(Show(Markdown.Bits("a **b** c")), "{:a }{b:b}{: c}", "bold");
            Equal(Show(Markdown.Bits("*i* and _i_ and __b__")), "{i:i}{: and }{i:i}{: and }{b:b}", "italics and bold");
            Equal(Show(Markdown.Bits("***x***")), "{bi:x}", "both");
            Equal(Show(Markdown.Bits("**a *b* c**")), "{b:a }{bi:b}{b: c}", "one in the other");
            Equal(Show(Markdown.Bits("2 * 3 * 4")), "{:2 * 3 * 4}", "sums stay sums");
            Equal(Show(Markdown.Bits("snake_case_name")), "{:snake_case_name}", "names stay names");
            Equal(Show(Markdown.Bits("**open")), "{:**open}", "a mark without an end is shown");
            Equal(Show(Markdown.Bits("`a *b*`")), "{c:a *b*}", "code is as written");
            Equal(Show(Markdown.Bits("``a ` b``")), "{c:a ` b}", "a mark in code");
            Equal(Show(Markdown.Bits("`open")), "{:`open}", "code without an end");
            Equal(Show(Markdown.Bits("~~old~~")), "{s:old}", "struck out");
            Equal(Show(Markdown.Bits("\\*not\\*")), "{:*not*}", "marks can be written out");
            Equal(Show(Markdown.Bits("[here](https://a.b/c_d_e)")), "{:here}{q: (https://a.b/c_d_e)}", "a link is its words and its address");
            Equal(Show(Markdown.Bits("[**go**](javascript:alert(1))")), "{b:go}{q: (javascript:alert(1))}", "any address is only text");
            Equal(Show(Markdown.Bits("![chart](https://a.b/c.png)")), "{:chart}", "a picture is its words");
            Equal(Show(Markdown.Bits("<https://a.b>")), "{:https://a.b}", "an address in brackets");
            Equal(Show(Markdown.Bits("<b>x</b> <script>")), "{:<b>x</b> <script>}", "HTML is text");
            Equal(Show(Markdown.Bits("[x] [y")), "{:[x] [y}", "brackets that are no link");

            List<Markdown.Block> blocks = Markdown.Read("# T\ntext\nmore\n\n- a\n  - b\n- c\n\n3. d\n   ```\n   code\n     in\n   ```\n4. e\n\n---\n> q\n> r\n\n| a | b |\n|---|---|\n| 1 | 2 |\n");
            StringBuilder kinds = new StringBuilder();
            foreach (Markdown.Block b in blocks) kinds.Append(b.Kind).Append(b.Level > 0 ? b.Level.ToString() : "").Append(b.Inside ? "+" : "").Append(' ');
            Equal(kinds.ToString().Trim(), "Heading1 Text Item Item1 Item Item Code+ Item Rule Quote Table", "blocks");
            Equal(blocks[1].Text, "text\nmore", "lines of a paragraph");
            Equal(blocks[6].Text, "code\n  in", "code in a list loses the list's spaces");
            Equal(blocks[5].Number, 3, "a list can start at 3");

            FlowDocument d = Markdown.Render(Shots.LongAnswer, 13);
            string plain = Plain(d);
            foreach (string word in new string[] { "Export the search results", "Search", "invoice", "newest is on top", "Ctrl+P", "Print", "What it does", "manual", "https://example.com/manual/pdf" })
                Check(plain.Contains(word), "the document has \"" + word + "\"");
            Check(!plain.Contains("**") && !plain.Contains("```") && !plain.Contains("##"), "and no marks");
            Equal(Elements<Hyperlink>(d), 0, "nothing to click");
            Equal(Elements<Image>(d), 0, "no pictures");
            SolidColorBrush ink = d.Foreground as SolidColorBrush;
            Equal(ink == null ? Colors.Transparent : ink.Color, Palette.Ink, "in the theme's colour");
            Near(d.FontSize, 13, 1e-9, "in the size asked for");
            foreach (double odd in new double[] { double.NaN, 0, -3, 1e9 }) Near(Markdown.Render("x", odd).FontSize, 13, 1e-9, "an odd size is 13");
            Check(Markdown.Render("\u0645\u0631\u062D\u0628\u0627", 13).Blocks.FirstBlock.FlowDirection == FlowDirection.RightToLeft, "Arabic reads from the right");
        }

        static void TestHostileMarkdown()
        {
            Dictionary<string, string> bad = new Dictionary<string, string>();
            bad["nothing"] = null;
            bad["empty"] = "";
            bad["spaces"] = new string(' ', 50000);
            bad["lines"] = new string('\n', 50000);
            foreach (string s in new string[] { "*", "**", "_", "`", "~", "[", "](", "![", "<", ">", "#", "|", "-", "\\", "(", "[a](", "*a ", "**a", "`a``", "- ", "1. ", "> ", "|a", "***a*", "*a* ", "\u202E", "\uD83D", "\u0000", "&#0;" })
            {
                StringBuilder b = new StringBuilder();
                while (b.Length < 60000) b.Append(s);
                bad["many " + s] = b.ToString();
                StringBuilder l = new StringBuilder();
                while (l.Length < 60000) l.Append(s).Append("x\n");
                bad["lines of " + s] = l.ToString();
            }
            StringBuilder deep = new StringBuilder();
            for (int i = 0; i < 300; i++) deep.Append(' ', i * 2).Append("- level ").Append(i).Append('\n');
            bad["deep lists"] = deep.ToString();
            StringBuilder wide = new StringBuilder("|");
            for (int i = 0; i < 3000; i++) wide.Append("c|");
            wide.Append("\n|");
            for (int i = 0; i < 3000; i++) wide.Append("-|");
            for (int i = 0; i < 300; i++) wide.Append("\n|a|b|c|");
            bad["a wide table"] = wide.ToString();
            bad["an open fence"] = "```\n" + new string('x', 30000);
            bad["one long word"] = new string('w', 30000);
            Random random = new Random(11);
            const string letters = "ab *_`~[]()<>#|-\\!\n\n 1.>:\"\u0915\u0645\U0001F600";
            for (int i = 0; i < 150; i++)
            {
                StringBuilder s = new StringBuilder();
                for (int k = random.Next(2000); k > 0; k--) s.Append(letters[random.Next(letters.Length)]);
                bad["random " + i] = s.ToString();
            }
            List<KeyValuePair<long, string>> cards = new List<KeyValuePair<long, string>>();
            long worst = 0, worstCard = 0;
            string which = "", whichCard = "";
            int n = 0;
            foreach (KeyValuePair<string, string> one in bad)
            {
                Stopwatch t = Stopwatch.StartNew();
                FlowDocument d = Markdown.Render(one.Value, 13);
                if (t.ElapsedMilliseconds > worst) { worst = t.ElapsedMilliseconds; which = one.Key; }
                Check(d != null && Elements<Hyperlink>(d) + Elements<Image>(d) + Elements<InlineUIContainer>(d) + Elements<BlockUIContainer>(d) == 0, one.Key + ": only text");
                // The card lays it out too: every one of the built ones, some of the random ones.
                if (++n % (one.Key.StartsWith("random") ? 25 : 5) != 0) continue;
                t.Restart();
                new AnswerView(one.Value, Palette.Canopy, false).Natural();
                cards.Add(new KeyValuePair<long, string>(t.ElapsedMilliseconds, one.Key));
                if (t.ElapsedMilliseconds > worstCard) { worstCard = t.ElapsedMilliseconds; whichCard = one.Key; }
            }
            Check(worst < 1500, "the slowest is \"" + which + "\" with " + worst + " ms");
            Check(worstCard < 4000, "the slowest card is \"" + whichCard + "\" with " + worstCard + " ms");
            Console.WriteLine("    slowest to render: \"" + which + "\", " + worst + " ms; in a card: \"" + whichCard + "\", " + worstCard + " ms");
        }

        // ---- the end ----

        static void TestDispose()
        {
            Fake f = new Fake(1366, 768, 1);
            f.Run(0.3);
            f.Overlay.Activity("thinking", "");
            f.Overlay.Say("Hi");
            f.Overlay.Confirm("a", "Go?", "", 15);
            f.Draw("key", 1, "kind", "box", "x", 100, "y", 100, "w", 100, "h", 100);
            f.Draw("key", 2, "kind", "answer", "text", "x");
            f.Run(0.7);
            Check(f.Stage.ShownPanes().Count >= 7, "everything is up: " + f.Stage.ShownPanes().Count);
            f.Heard.Clear();
            f.Overlay.Dispose();
            f.Overlay.Dispose();
            Equal(f.Stage.ShownPanes().Count, 0, "everything is closed");
            f.Overlay.Apply(null);
            f.Overlay.Activity("error", "x");
            f.Overlay.Level(1);
            f.Overlay.Fly(1, 1, "", "act");
            f.Overlay.Home();
            f.Overlay.Say("x");
            f.Overlay.Confirm("b", "x", "", 5);
            f.Overlay.ConfirmEnd("b");
            f.Draw("key", 1, "kind", "box", "x", 100, "y", 100, "w", 100, "h", 100);
            f.Overlay.ClearDrawings();
            Check(double.IsInfinity(f.Stage.Step()), "no step is wanted");
            Equal(f.Stage.ShownPanes().Count, 0, "calls after the end open nothing");
            Equal(Heard(f), "", "and say nothing");
        }
    }
}

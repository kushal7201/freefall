// Freefall.exe --check FILE: the rules of the app, checked in one process with
// no window, no engine and nothing of the user's: JSON, settings, shortcuts,
// Markdown, what is said about data, the state machine, contrast, and that
// every control has a name. tests/test_app.ps1 runs it first.

using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;

namespace Freefall.App
{
    static class Check
    {
        static readonly List<string> lines = new List<string>();
        static int bad, good;

        static void That(string what, bool ok, object got = null)
        {
            if (ok) good++; else bad++;
            lines.Add((ok ? "ok    " : "FAIL  ") + what + (ok || got == null ? "" : ": got " + got));
        }

        static void Same(string what, object got, object want) { That(what, Equals(got, want), "\"" + got + "\", want \"" + want + "\""); }

        static void Part(string name, Action run)
        {
            try { run(); }
            catch (Exception e) { That(name + " runs", false, e.GetType().Name + " " + e.Message + " " + e.StackTrace); }
        }

        public static int Run(string file)
        {
            string temp = Path.Combine(Path.GetTempPath(), "freefall-check-" + System.Diagnostics.Process.GetCurrentProcess().Id);
            Directory.CreateDirectory(temp);
            Paths.Override = temp;
            try
            {
                Program.Pretend();
                Part("json", JsonRules);
                Part("settings", SettingsRules);
                Part("shortcuts", KeyRules);
                Part("markdown", MarkdownRules);
                Part("words", WordRules);
                Part("updates", UpdateRules);
                Part("arguments", ArgumentRules);
                Part("credentials", CredentialRules);
                Application app = new Application();
                app.ShutdownMode = ShutdownMode.OnExplicitShutdown;
                Theme.Start(app, true);
                Part("state", StateRules);
                Part("contrast", ContrastRules);
                Part("names", NameRules);
                Part("panel", PanelRules);
            }
            finally
            {
                try { Directory.Delete(temp, true); } catch (IOException) { }
            }
            lines.Add(good + " ok, " + bad + " failed");
            string text = string.Join("\r\n", lines.ToArray()) + "\r\n";
            if (file.Length > 0) File.WriteAllText(file, text);
            return bad == 0 ? 0 : 1;
        }

        // ---- rules without a window ----

        static void JsonRules()
        {
            foreach (string garbage in new[] { "", "hello", "[1,2]", "{\"ev\":", "null", "\u0001\u0002", new string('[', 5000), new string('{', 5000), "{\"a\":\"\\u12\"}", "NaN" })
                That("not an object: " + (garbage.Length > 12 ? garbage.Length + " characters" : garbage), Json.Parse(garbage) == null);
            Dictionary<string, object> d = Json.Parse("{\"s\":\"\\u20ac \\\"q\\\" \\n\",\"i\":3,\"f\":0.5,\"b\":true,\"n\":null,\"l\":[1,\"a\",{\"x\":1}],\"big\":133000000000000000,\"neg\":-2}");
            Same("text", J.Str(d, "s"), "\u20ac \"q\" \n");
            Same("number as number", J.Num(d, "f"), 0.5);
            Same("big number", J.Long(d, "big"), 133000000000000000L);
            Same("true", J.Bool(d, "b"), true);
            Same("missing text", J.Str(d, "none", "x"), "x");
            Same("null text", J.Str(d, "n", "x"), "x");
            Same("text where a number should be", J.Num(d, "s", 7), 7.0);
            Same("list where a text should be", J.Str(d, "l", "x"), "x");
            Same("strings of a mixed list", string.Join(",", J.Strings(d, "l").ToArray()), "a");
            Same("objects of a mixed list", J.Maps(d, "l").Count, 1);
            string hard = "\u2028 </script> \u00e9 \U0001F600 \\ \t \u0007";
            Same("text survives both ways", J.Str(Json.Parse(Json.Write(Json.Do("ask", "text", hard))), "text"), hard);
            That("one line", Json.Write(Json.Do("ask", "text", "a\nb\rc")).IndexOfAny(new[] { '\n', '\r' }) < 0);
        }

        static void SettingsRules()
        {
            string path = Path.Combine(Paths.Override, "settings.json");
            Settings s = new Settings(path);
            s.Load();
            That("no file is not damage", !s.Damaged);
            Same("mode by default", s.S("mode"), "background");
            Same("no consent by default", s.Consent, null);
            That("a wrong mode is refused", !s.Set("mode", "chaos"));
            That("a number for a text is refused", !s.Set("talk_key", 3));
            s.Set("countdown", 500);
            Same("the countdown has an end", s.I("countdown"), 60);
            s.Set("mode", "guide");
            s.Set("speak_replies", true);
            s.Consent = new List<string> { "OpenAI" };
            That("saved", s.Save());
            Settings again = new Settings(path);
            again.Load();
            Same("mode comes back", again.S("mode"), "guide");
            Same("consent comes back", string.Join(",", again.Consent.ToArray()), "OpenAI");
            File.WriteAllText(path, "{\"mode\":7,\"countdown\":\"soon\",\"draw\":false,\"from_the_future\":{\"a\":1},\"consent\":\"yes\",\"voice_rate\":9}");
            Settings odd = new Settings(path);
            odd.Load();
            That("values that do not fit take the default", odd.S("mode") == "background" && odd.I("countdown") == 15 && !odd.B("draw") && odd.D("voice_rate") == 1);
            Same("only a list is a yes", odd.Consent, null);
            odd.Save();
            That("keys of a newer version stay", File.ReadAllText(path).Contains("from_the_future"));
            File.WriteAllText(path, "{\"mode\":\"drive\",\"drive_allowed\":false}");
            Settings drive = new Settings(path);
            drive.Load();
            Same("no Drive without the permission", drive.S("mode"), "background");
            File.WriteAllText(path, "{\"mode\": \"gui");
            Settings broken = new Settings(path);
            broken.Load();
            That("damage is seen", broken.Damaged && broken.S("mode") == "background");
            That("the damaged file is kept", File.Exists(path + ".bad") && !File.Exists(path));
            That("every engine setting is sent", broken.ForEngine().Count == 26, broken.ForEngine().Count);
        }

        static string Refused(string chord, bool talk, params string[] others)
        {
            Keys.Problem p = Keys.Check(chord, talk, others);
            return p == null ? "fine" : p.Refused ? "refused" : "warned";
        }

        static string Recorded(params string[] keys)
        {
            ChordRecorder r = new ChordRecorder();
            foreach (string k in keys) r.Key(k.Substring(1), k[0] == '+');
            return r.Result;
        }

        static void KeyRules()
        {
            Same("one order", Keys.Normal("Win+Control"), "ctrl+win");
            Same("shown", Keys.Words("ctrl+alt+space"), "Ctrl+Alt+Space");
            Same("letters shown", Keys.Words("alt+k"), "Alt+K");
            Same("two modifiers may talk", Refused("ctrl+win", true), "fine");
            Same("one modifier may not", Refused("ctrl", true), "refused");
            Same("modifiers alone do not open", Refused("ctrl+win", false), "refused");
            Same("a plain letter never", Refused("a", true), "refused");
            Same("shift and a letter never", Refused("shift+a", true), "refused");
            Same("a function key may", Refused("f8", true), "fine");
            Same("copy is taken", Refused("ctrl+c", false), "refused");
            Same("Esc is taken", Refused("ctrl+escape", false), "refused");
            Same("the same twice", Refused("ctrl+alt+space", false, "ctrl+win", "Alt+Ctrl+Space"), "refused");
            Same("Windows uses it too", Refused("win+h", false), "warned");
            Same("AltGr", Refused("ctrl+alt", true), "warned");
            Same("overlap", Refused("ctrl+win+k", false, "ctrl+win"), "warned");
            Same("the open key is fine", Refused("ctrl+alt+space", false, "ctrl+win", ""), "fine");
            Same("record two modifiers", Recorded("+ctrl", "+win", "-win", "-ctrl"), "ctrl+win");
            Same("record in the other order", Recorded("+win", "+ctrl", "-ctrl"), "ctrl+win");
            Same("record with a key", Recorded("+ctrl", "+alt", "+space"), "ctrl+alt+space");
            Same("a repeated modifier", Recorded("+ctrl", "+ctrl", "+ctrl", "+win", "-ctrl"), "ctrl+win");
            Same("Esc cancels", Recorded("+escape"), "");
            Same("nothing yet", Recorded("+ctrl", "+win"), null);
            Same("a key code", Keys.FromCode(0x70), "f1");
            Same("an unknown key code", Keys.FromCode(0xFF), null);
        }

        static void MarkdownRules()
        {
            List<Markdown.Block> b = Markdown.Blocks("# Title\n\nOne\ntwo\n\n- a\n  - b\n1. c\n\n```\nx = 1\n  y\n```\n---\nend");
            string kinds = "";
            foreach (Markdown.Block x in b) kinds += x.Kind.ToString()[0];
            Same("blocks", kinds, "HPBBNCRP");
            Same("a paragraph keeps its lines", b[1].Text, "One\ntwo");
            Same("depth", b[3].Level, 1);
            Same("code keeps its spaces", b[5].Text, "x = 1\n  y");
            string pieces = "";
            foreach (Markdown.Piece p in Markdown.Pieces("a **b** *c* `d*e*` 2 * 3 * 4 snake_case **open"))
                pieces += "[" + (p.Bold ? "b" : "") + (p.Italic ? "i" : "") + (p.Code ? "c" : "") + ":" + p.Text + "]";
            Same("inline", pieces, "[:a ][b:b][: ][i:c][: ][c:d*e*][: 2 * 3 * 4 snake_case **open]");
            Same("an open fence", Markdown.Blocks("```\nabc").Count, 1);
            Same("nothing", Markdown.Blocks("").Count, 0);
            Same("read out without marks", Voice.Plain("## Hi\n- **one**\n```\ncode\n```\n`two`"), "Hi\none\ntwo");
            That("not read for ever", Voice.Plain(new string('a', 100000)).Length <= 1200);
            That("a page is read longer", Voice.Plain(new string('a', 100000), Voice.MaxAloud).Length == Voice.MaxAloud);
        }

        static void WordRules()
        {
            Same("one name", Disclosure.List(new[] { "A" }), "A");
            Same("three names", Disclosure.List(new[] { "A", "B", "C" }), "A, B and C");
            Same("Ollama stays here", Disclosure.Company("ollama:qwen3-vl:4b"), null);
            Same("a router and its model", Disclosure.Company("openrouter:google/gemini-3.1-flash-lite"), "OpenRouter (Google model)");
            Same("the same company once", Disclosure.Company("openai:gpt-6-luna"), "OpenAI");
            Same("an unknown one is named", Disclosure.Company("acme:x"), "acme");
            That("local words name nobody", Disclosure.FirstRun(new string[0], true, true).Contains("on this PC only"));
            That("sent words name who", Disclosure.FirstRun(new[] { "OpenAI" }, true, false) ==
                "Freefall sends your screen and the text of the app you are using to OpenAI, while it is running. Your voice stays on this PC.");
            Same("private and local", Disclosure.Indicator(true, "Notepad", new string[0], false, true), "Private: only Notepad, and it stays on this PC");
            Same("private without an app", Disclosure.Indicator(true, "", new[] { "X" }, false, true), "Private mode: pick an app to share");
            foreach (string words in new[] { Disclosure.Report, Disclosure.MemoryLocal, Disclosure.MemorySent, Disclosure.Notes(null), Disclosure.Scope(true, true) })
                That("no Mac in: " + words.Substring(0, 20), words.IndexOf("Mac", StringComparison.Ordinal) < 0);
            Same("short time", Ui.Seconds(940), "0.9 s");
            Same("long time", Ui.Seconds(95000), "2 min");
            Same("clock", Ui.Clock(184), "3:04");
            Same("size", Ui.Size(3300000000), "3.3 GB");
            Same("small size", Ui.Size(815000000), "815 MB");
            Same("timer", ToastView.Words("Tea", 300), "Tea, 5 minutes");
            Same("one minute", ToastView.Words("Tea", 60), "Tea, 1 minute");
            That("examples are there", Phrases.Groups.Count >= 8 && Phrases.Chips.Count >= 3 && Phrases.Models.Count >= 1);
            foreach (Phrases.Group g in Phrases.Groups) That("examples for " + g.Title, g.Title.Length > 0 && g.Say.Count > 0);
        }

        static void UpdateRules()
        {
            That("newer", Updates.IsNewer("0.4.0", "0.3.9") && Updates.IsNewer("0.3.10", "0.3.9") && Updates.IsNewer("1.0.0", "0.9.9"));
            That("not newer", !Updates.IsNewer("0.3.0", "0.3.0") && !Updates.IsNewer("0.2.9", "0.3.0") && !Updates.IsNewer("x", "0.3.0") && !Updates.IsNewer("0.4", "0.3.0"));
            Updates.Answer a = Updates.Read("{\"tag_name\":\"v9.1.2\",\"html_url\":\"https://github.com/kushal7201/freefall/releases/tag/v9.1.2\"}", "0.3.0");
            That("an update is told", a.Newer == "9.1.2" && a.Page.EndsWith("v9.1.2"));
            a = Updates.Read("{\"tag_name\":\"v9.1.2\",\"html_url\":\"https://evil.example/x\"}", "0.3.0");
            Same("only our own pages", a.Page, Updates.Releases);
            That("garbage is no update", Updates.Read("<html>", "0.3.0").Newer == null);
        }

        [DllImport("shell32.dll", SetLastError = true)]
        static extern IntPtr CommandLineToArgvW([MarshalAs(UnmanagedType.LPWStr)] string line, out int count);
        [DllImport("kernel32.dll")]
        static extern IntPtr LocalFree(IntPtr memory);

        static void ArgumentRules()
        {
            string[] args = { "--tray", "a b", "", "c:\\x y\\", "say \"hi\"", "\\\\\"", "tail\\" };
            int count;
            IntPtr found = CommandLineToArgvW("x.exe " + Program.Quote(args), out count);
            string[] back = new string[Math.Max(0, count - 1)];
            for (int i = 1; i < count; i++) back[i - 1] = Marshal.PtrToStringUni(Marshal.ReadIntPtr(found, i * IntPtr.Size));
            LocalFree(found);
            Same("arguments survive", string.Join("|", back), string.Join("|", args));
        }

        static void CredentialRules()
        {
            That("an empty key is refused", Credentials.Save("X", "  ") != null);
            That("a sentence is no key", Credentials.Save("X", "my key is abc") != null);
            That("pretend keys", Credentials.Save("X", " sk-123 ") == null && Credentials.Has("X") && Credentials.Delete("X") && !Credentials.Has("X"));
            // The real call, kept in memory by Windows for this session only and taken away again.
            string name = "FREEFALL_CHECK_" + Guid.NewGuid().ToString("N");
            Dictionary<string, bool> pretend = Credentials.Pretend;
            Credentials.Pretend = null;
            try
            {
                That("not there before", !Credentials.Has(name));
                Same("Windows takes it", Credentials.Write("Freefall:" + name, name, "not-a-key-\u00e9", 1), null);
                IntPtr p;
                bool read = Native.CredReadW("Freefall:" + name, 1, 0, out p);
                That("Windows has it", read);
                if (read)
                {
                    Native.Credential c = (Native.Credential)Marshal.PtrToStructure(p, typeof(Native.Credential));
                    byte[] bytes = new byte[c.BlobSize];
                    Marshal.Copy(c.Blob, bytes, 0, bytes.Length);
                    Native.CredFree(p);
                    Same("as UTF-8", System.Text.Encoding.UTF8.GetString(bytes), "not-a-key-\u00e9");
                }
                That("there now", Credentials.Has(name));
            }
            finally
            {
                That("gone again", Credentials.Delete(name) && !Credentials.Has(name));
                Credentials.Pretend = pretend;
            }
        }

        // ---- the state machine ----

        static void StateRules()
        {
            List<Dictionary<string, object>> sent = new List<Dictionary<string, object>>();
            AppState s = Shots.State();
            s.Tap = delegate(Dictionary<string, object> m) { sent.Add(m); };
            Func<string, int> count = delegate(string verb) { return sent.FindAll(delegate(Dictionary<string, object> m) { return J.Str(m, "do") == verb; }).Count; };

            Shots.Feed(s, "{'ev':'task','id':'7','title':'A','state':'active','origin':'text','started':@-1,'ms':0}", "{'ev':'step','task':'7','id':'a','text':'One','state':'active','ms':0}",
                "{'ev':'step','task':'7','id':'a','text':'One','state':'done','ms':900}", "{'ev':'step','task':'7','id':'b','text':'Two','state':'active','ms':0}");
            That("steps replace by id", s.Current != null && s.Current.Steps.Count == 2 && s.Current.Steps[0].State == "done");
            Shots.Feed(s, "{'ev':'confirm','id':'c','text':'Send?','detail':'','seconds':15}");
            s.Answered("c", true);
            s.Answered("c", false);
            s.Answered("zz", true);
            Same("a question is answered once", count("confirm"), 1);
            Shots.Feed(s, "{'ev':'confirm','id':'d','text':'Delete?','detail':'','seconds':15}", "{'ev':'confirm_end','id':'d','approved':false}");
            s.Answered("d", true);
            Same("not after it ended", count("confirm"), 1);
            Shots.Feed(s, "{'ev':'task','id':'7','title':'A','state':'done','origin':'text','started':@-1,'ms':1500}");
            That("done ends it", s.Current == null && s.Tasks[0].Steps[1].State == "done" && s.Recent(3).Count == 1);
            Shots.Feed(s, "{'ev':'list','what':'history','items':[{'title':'A','at':@-1,'ms':1500,'ok':true}]}");
            Same("history does not list it twice", s.AllHistory().Count, 1);
            Shots.Feed(s, "{'ev':'task','id':'7','title':'B','state':'active','started':@-0,'ms':0}");
            That("an old number is a new task", s.Current != null && s.Current.Title == "B" && s.Tasks.Count == 2);

            s.Ask("  hello\r\nworld ");
            Dictionary<string, object> asked = sent.FindLast(delegate(Dictionary<string, object> m) { return J.Str(m, "do") == "ask"; });
            That("one line is asked", J.Str(asked, "text") == "hello world" && !J.Bool(asked, "replay", true));
            s.Ask("   ");
            Same("nothing is not asked", count("ask"), 1);

            s.Talk(true);
            s.Talk(true);
            Shots.Feed(s, "{'ev':'activity','state':'listening','text':''}", "{'ev':'activity','state':'thinking','text':''}");
            That("thinking ends talking", !s.Talking && count("talk") == 1);
            Shots.Feed(s, "{'ev':'speech','id':'whisper:small','state':'missing'}");
            s.SpeechModel("install", "whisper:small");
            Shots.Feed(s, "{'ev':'speech','id':'whisper:small','state':'installing','progress':0.5}", "{'ev':'speech','id':'whisper:small','state':'ready','progress':1}");
            Same("a wanted speech model is used", s.Settings.S("stt"), "whisper:small");
            Shots.Feed(s, "{'ev':'speech','id':'parakeet:v3','state':'ready'}");
            Same("another one changes nothing", s.Settings.S("stt"), "whisper:small");
            s.SpeechModel("remove", "whisper:small");
            Same("a removed one is not used", s.Settings.S("stt"), "");

            That("no model is said", !s.NeedsModel);
            Shots.Feed(s, "{'ev':'list','what':'models','items':[]}");
            That("no model is needed to say so", s.NeedsModel);
            s.PullModel("m:1");
            Shots.Feed(s, "{'ev':'pull','name':'m:1','state':'done','progress':1}", "{'ev':'list','what':'models','items':[{'name':'m:1','size':1}]}");
            That("a download ends it", !s.NeedsModel && s.Pull == null);

            s.Accept(new[] { "OpenAI" });
            That("a yes covers only who was named", s.ConsentCovers(new[] { "OpenAI" }) && !s.ConsentCovers(new[] { "OpenAI", "Google" }));
            foreach (string odd in new[] { "{'ev':'task'}", "{'ev':'step','task':'9'}", "{'ev':'list'}", "{'ev':'list','what':'models','items':[3,null,'x']}", "{'ev':'confirm'}", "{'ev':'nonsense','x':1}",
                "{'ev':'brain'}", "{'ev':'level','v':'loud'}", "{'ev':'fly'}", "{'ev':'notice'}", "{'ev':'front'}", "{'ev':'speech'}", "{'ev':'pull'}", "{'ev':'timer'}", "{'ev':'answer'}", "{'ev':'consent'}" })
                Shots.Feed(s, odd);
            That("odd events change nothing bad", true);
            string dot;
            AppState quiet = Shots.State("{'ev':'brain','state':'connected'}", "{'ev':'activity','state':'idle','text':'Stopped'}", "{'ev':'key','name':'escape'}");
            Same("Stopped is said", quiet.Status(out dot), "Stopped");
            Shots.Feed(quiet, "{'ev':'activity','state':'idle','text':''}");
            Same("and then Ready", quiet.Status(out dot), "Ready");
            s.Set("drive_allowed", true);
            s.Set("mode", "drive");
            s.Set("drive_allowed", false);
            Same("Drive ends with its permission", s.Settings.S("mode"), "background");
        }

        // ---- how it looks and reads ----

        static void ContrastRules()
        {
            string[] text = { "Ink", "Ink2", "Ink3", "Accent", "HoldText", "CutawayText", "OkText", "InfoText" };
            string[] places = { "Surface", "Sunken", "Card", "Raised", "FieldFill", "Selected" };
            foreach (bool dark in new[] { true, false })
            {
                Theme.Use(dark);
                Dictionary<string, Color> c = Theme.Colours();
                string theme = dark ? "dark" : "light";
                foreach (string t in text)
                    foreach (string p in places)
                    {
                        double r = Theme.Contrast(c[t], c[p]);
                        That(theme + " " + t + " on " + p + " " + r.ToString("0.0"), r >= 4.5, r);
                    }
                foreach (string b in new[] { "Action", "ActionHover", "ActionPressed" })
                    That(theme + " button text on " + b, Theme.Contrast(c["OnAction"], c[b]) >= 4.5, Theme.Contrast(c["OnAction"], c[b]));
                foreach (string m in new[] { "Focus" })
                    foreach (string p in places) That(theme + " " + m + " ring on " + p, Theme.Contrast(c[m], c[p]) >= 3, Theme.Contrast(c[m], c[p]));
            }
            Theme.Use(true);
        }

        static void NameRules()
        {
            foreach (KeyValuePair<string, ViewBase> v in Shots.Views())
            {
                Border root = new Border();
                root.Child = v.Value;
                using (HwndSource source = Shots.Host(root, 800, 900))
                {
                    Shots.Settle();
                    int controls = 0;
                    List<string> nameless = new List<string>();
                    foreach (DependencyObject d in Ui.Tree(root))
                    {
                        Control c = d as Control;
                        if (c == null || !c.IsVisible || !c.Focusable || c is ScrollViewer || c is UserControl) continue;
                        controls++;
                        AutomationPeer peer = UIElementAutomationPeer.CreatePeerForElement(c);
                        if (peer == null || peer.GetName().Trim().Length == 0) nameless.Add(c.GetType().Name + " " + AutomationProperties.GetAutomationId(c));
                        else if (AutomationProperties.GetAutomationId(c).Length == 0 && !(c is ListBoxItem) && c.TemplatedParent == null) nameless.Add("no id: " + peer.GetName());
                    }
                    That("names in " + v.Key + " (" + controls + " controls)", nameless.Count == 0 && controls > 0, string.Join(", ", nameless.ToArray()));
                }
            }
        }

        static void PanelRules()
        {
            List<Dictionary<string, object>> sent = new List<Dictionary<string, object>>();
            AppState s = Shots.State("{'ev':'ready','version':'0.3.0','pid':1}");
            s.Tap = delegate(Dictionary<string, object> m) { sent.Add(m); };
            PanelView panel = new PanelView(s, new NoHost());
            Border root = new Border();
            root.Child = panel;
            using (HwndSource source = Shots.Host(root, 382, 900))
            {
                Shots.Settle();
                TextBox ask = null;
                foreach (DependencyObject d in Ui.Tree(root))
                    if (d is TextBox && AutomationProperties.GetAutomationId(d) == "panel-ask") ask = (TextBox)d;
                Action<System.Windows.Input.Key> press = delegate(System.Windows.Input.Key k)
                {
                    System.Windows.Input.KeyEventArgs e = new System.Windows.Input.KeyEventArgs(System.Windows.Input.Keyboard.PrimaryDevice, source, 0, k);
                    e.RoutedEvent = UIElement.PreviewKeyDownEvent;
                    ask.RaiseEvent(e);
                };
                ask.Text = "first";
                press(System.Windows.Input.Key.Enter);
                ask.Text = "second";
                press(System.Windows.Input.Key.Enter);
                List<Dictionary<string, object>> asks = sent.FindAll(delegate(Dictionary<string, object> m) { return J.Str(m, "do") == "ask"; });
                That("Enter sends", asks.Count == 2 && J.Str(asks[1], "text") == "second" && ask.Text == "");
                press(System.Windows.Input.Key.Up);
                Same("Up brings back the last one", ask.Text, "second");
                press(System.Windows.Input.Key.Up);
                Same("and the one before", ask.Text, "first");
                press(System.Windows.Input.Key.Down);
                Same("Down goes forward", ask.Text, "second");
                press(System.Windows.Input.Key.Down);
                Same("to an empty field", ask.Text, "");
                double quiet = panel.NaturalHeight;
                Shots.Feed(s, "{'ev':'answer','text':'Hello **there**\\n\\n- one\\n- two\\n- three\\n- four\\n- five\\n- six','problem':false}");
                Shots.Settle();
                That("it grows with an answer", panel.NaturalHeight > quiet);
            }
            panel.Detach();
        }
    }
}

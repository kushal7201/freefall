// Shortcuts: how they are written ("ctrl+alt+space"), shown ("Ctrl" "Alt"
// "Space"), recorded, and which ones are refused or warned about. The engine
// watches the keys; the app only lets the user choose them.

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Threading;

namespace Freefall.App
{
    static class Keys
    {
        public static readonly string[] Modifiers = { "ctrl", "alt", "shift", "win" };

        static readonly Dictionary<string, string> Shown = new Dictionary<string, string>
        {
            { "ctrl", "Ctrl" }, { "alt", "Alt" }, { "shift", "Shift" }, { "win", "Win" }, { "space", "Space" }, { "enter", "Enter" },
            { "tab", "Tab" }, { "backspace", "Backspace" }, { "insert", "Insert" }, { "delete", "Delete" }, { "home", "Home" },
            { "end", "End" }, { "pageup", "Page Up" }, { "pagedown", "Page Down" }, { "left", "Left" }, { "right", "Right" },
            { "up", "Up" }, { "down", "Down" }, { "capslock", "Caps Lock" }, { "scrolllock", "Scroll Lock" }, { "pause", "Pause" },
            { "printscreen", "Print Screen" }, { "escape", "Esc" }, { "apps", "Menu" }
        };

        static readonly Dictionary<int, string> Codes = new Dictionary<int, string>
        {
            { 0x20, "space" }, { 0x0D, "enter" }, { 0x09, "tab" }, { 0x08, "backspace" }, { 0x2D, "insert" }, { 0x2E, "delete" },
            { 0x24, "home" }, { 0x23, "end" }, { 0x21, "pageup" }, { 0x22, "pagedown" }, { 0x25, "left" }, { 0x26, "up" },
            { 0x27, "right" }, { 0x28, "down" }, { 0x14, "capslock" }, { 0x91, "scrolllock" }, { 0x13, "pause" },
            { 0x2C, "printscreen" }, { 0x1B, "escape" }, { 0x5D, "apps" }, { 0xBA, ";" }, { 0xBB, "=" }, { 0xBC, "," }, { 0xBD, "-" },
            { 0xBE, "." }, { 0xBF, "/" }, { 0xC0, "`" }, { 0xDB, "[" }, { 0xDC, "\\" }, { 0xDD, "]" }, { 0xDE, "'" },
            { 0x10, "shift" }, { 0xA0, "shift" }, { 0xA1, "shift" }, { 0x11, "ctrl" }, { 0xA2, "ctrl" }, { 0xA3, "ctrl" },
            { 0x12, "alt" }, { 0xA4, "alt" }, { 0xA5, "alt" }, { 0x5B, "win" }, { 0x5C, "win" }
        };

        /// <summary>The name of a virtual key, or null for one that cannot be in a shortcut.</summary>
        public static string FromCode(int vk)
        {
            string name;
            if (Codes.TryGetValue(vk, out name)) return name;
            if (vk >= 'A' && vk <= 'Z') return ((char)(vk + 32)).ToString();
            if (vk >= '0' && vk <= '9') return ((char)vk).ToString();
            if (vk >= 0x70 && vk <= 0x87) return "f" + (vk - 0x6F);
            if (vk >= 0x60 && vk <= 0x69) return "numpad" + (vk - 0x60);
            return null;
        }

        public static bool IsModifier(string key) { return Array.IndexOf(Modifiers, key) >= 0; }

        static bool IsFunction(string key)
        {
            int n;
            return key.Length > 1 && key[0] == 'f' && int.TryParse(key.Substring(1), out n);
        }

        /// <summary>"Win+Ctrl" and "ctrl+win" are one shortcut: lower case, modifiers first, in one order.</summary>
        public static string Normal(string chord)
        {
            if (string.IsNullOrEmpty(chord)) return "";
            List<string> held = new List<string>(), rest = new List<string>();
            foreach (string part in chord.ToLowerInvariant().Split('+'))
            {
                string k = part.Trim();
                if (k == "control") k = "ctrl";
                if (k == "windows" || k == "super" || k == "cmd") k = "win";
                if (k == "esc") k = "escape";
                if (k.Length == 0) continue;
                if (IsModifier(k)) { if (!held.Contains(k)) held.Add(k); }
                else rest.Add(k);
            }
            held.Sort(delegate(string a, string b) { return Array.IndexOf(Modifiers, a) - Array.IndexOf(Modifiers, b); });
            held.AddRange(rest);
            return string.Join("+", held.ToArray());
        }

        public static string[] Names(string chord)
        {
            string normal = Normal(chord);
            if (normal.Length == 0) return new string[0];
            string[] parts = normal.Split('+');
            for (int i = 0; i < parts.Length; i++)
            {
                string shown;
                parts[i] = Shown.TryGetValue(parts[i], out shown) ? shown
                    : parts[i].StartsWith("numpad") ? "Num " + parts[i].Substring(6) : parts[i].ToUpperInvariant();
            }
            return parts;
        }

        /// <summary>"Ctrl+Win", for sentences and tooltips.</summary>
        public static string Words(string chord) { return string.Join("+", Names(chord)); }

        // ---- which ones are fine ----

        public sealed class Problem
        {
            public readonly string Text;
            public readonly bool Refused;
            public Problem(string text, bool refused) { Text = text; Refused = refused; }
        }

        // What Windows and nearly every app already do with these.
        static readonly Dictionary<string, string> Taken = new Dictionary<string, string>
        {
            { "ctrl+alt+delete", "the security screen" }, { "win+l", "locking this PC" }, { "alt+tab", "switching windows" },
            { "alt+shift+tab", "switching windows" }, { "ctrl+alt+tab", "switching windows" }, { "win+tab", "Task View" },
            { "alt+f4", "closing windows" }, { "ctrl+f4", "closing tabs" }, { "ctrl+c", "Copy" }, { "ctrl+v", "Paste" },
            { "ctrl+x", "Cut" }, { "ctrl+z", "Undo" }, { "ctrl+y", "Redo" }, { "ctrl+a", "Select all" }, { "ctrl+s", "Save" },
            { "ctrl+p", "Print" }, { "ctrl+n", "New" }, { "ctrl+o", "Open" }, { "ctrl+f", "Find" }, { "ctrl+t", "New tab" },
            { "ctrl+w", "closing tabs" }, { "ctrl+tab", "switching tabs" }, { "ctrl+shift+tab", "switching tabs" },
            { "ctrl+enter", "sending in many apps" }, { "alt+enter", "Properties and full screen" }
        };

        static readonly Dictionary<string, string> Shared = new Dictionary<string, string>
        {
            { "ctrl+shift", "switching the keyboard layout on some PCs" }, { "alt+shift", "switching the input language on some PCs" },
            { "ctrl+alt", "AltGr on many keyboards" }, { "win+space", "switching the input language" },
            { "ctrl+win+space", "switching the input language" }, { "ctrl+space", "turning an input method on and off" },
            { "alt+space", "the window menu" }, { "win+h", "voice typing" }, { "win+g", "the Game Bar" }, { "win+v", "clipboard history" },
            { "win+d", "showing the desktop" }, { "win+e", "File Explorer" }, { "win+r", "Run" }, { "win+i", "Settings" },
            { "win+s", "search" }, { "win+a", "quick settings" }, { "win+x", "the power menu" }, { "win+p", "the display mode" },
            { "win+k", "casting" }, { "win+m", "minimizing windows" }, { "win+.", "emoji" }, { "win+;", "emoji" },
            { "shift+win+s", "screenshots" }, { "win+printscreen", "screenshots" }, { "printscreen", "screenshots" },
            { "ctrl+win+d", "a new virtual desktop" }, { "ctrl+win+left", "switching virtual desktops" },
            { "ctrl+win+right", "switching virtual desktops" }, { "ctrl+win+enter", "Narrator" }, { "f1", "Help in most apps" }
        };

        /// <summary>
        /// Null when `chord` is fine. `talk`: held to talk, so two modifiers
        /// alone (Ctrl+Win) are allowed. `others`: Freefall's other shortcuts.
        /// </summary>
        public static Problem Check(string chord, bool talk, params string[] others)
        {
            chord = Normal(chord);
            string[] parts = chord.Split('+');
            string key = parts[parts.Length - 1];
            if (key == "escape") return new Problem("Esc is kept for stopping: Esc twice always stops everything.", true);
            foreach (string o in others)
                if (Normal(o).Length > 0 && Normal(o) == chord)
                    return new Problem(Words(chord) + " is already a Freefall shortcut. Each one needs its own keys.", true);
            string use;
            if (IsModifier(key))
            {
                if (!talk) return new Problem("This one needs a key as well, for example Ctrl+Alt+Space.", true);
                if (parts.Length < 2) return new Problem("Use two keys, for example Ctrl+Win, so normal typing never starts it.", true);
            }
            else
            {
                bool strong = Array.IndexOf(parts, "ctrl") >= 0 || Array.IndexOf(parts, "alt") >= 0 || Array.IndexOf(parts, "win") >= 0;
                bool rare = IsFunction(key) || key == "pause" || key == "scrolllock";
                if (!strong && !rare) return new Problem("Add Ctrl, Alt or Win so normal typing never starts it.", true);
                if (Taken.TryGetValue(chord, out use)) return new Problem(Words(chord) + " is used for " + use + ". Pick another one.", true);
            }
            if (Shared.TryGetValue(chord, out use)) return new Problem("Windows also uses " + Words(chord) + " for " + use + ".", false);
            if (parts.Length == 2 && parts[0] == "win" && (key.Length == 1 || IsFunction(key)))
                return new Problem("Windows uses many Win shortcuts. If this one does two things, pick another.", false);
            // Overlap with the talk keys: holding Ctrl+Win on the way to Ctrl+Win+F starts the microphone for a moment.
            foreach (string o in others)
            {
                string other = Normal(o);
                if (other.Length == 0) continue;
                if (chord.StartsWith(other + "+") || other.StartsWith(chord + "+"))
                    return new Problem("This overlaps with " + Words(other) + ". If one starts the other, pick different keys.", false);
            }
            return null;
        }
    }

    /// <summary>Key presses in, one shortcut out. No keyboard here, so it can be tested.</summary>
    sealed class ChordRecorder
    {
        readonly List<string> held = new List<string>(), most = new List<string>();

        /// <summary>The recorded shortcut, once there is one. "" when Esc alone cancelled.</summary>
        public string Result { get; private set; }
        /// <summary>The modifiers held now, to show while recording.</summary>
        public string Held { get { return Keys.Normal(string.Join("+", held.ToArray())); } }

        public void Key(string key, bool down)
        {
            if (Result != null || key == null) return;
            if (Keys.IsModifier(key))
            {
                if (down)
                {
                    if (!held.Contains(key)) held.Add(key);
                    if (held.Count >= most.Count)
                    {
                        most.Clear();
                        most.AddRange(held);
                    }
                }
                else
                {
                    // Letting go of the first modifier ends a shortcut of modifiers only.
                    if (most.Count > 0) Result = Keys.Normal(string.Join("+", most.ToArray()));
                    held.Remove(key);
                }
                return;
            }
            if (!down) return;
            Result = key == "escape" && held.Count == 0 ? "" : Keys.Normal(string.Join("+", held.ToArray()) + "+" + key);
        }
    }

    /// <summary>Shows a shortcut and records a new one. Esc cancels.</summary>
    sealed class ShortcutBox : StackPanel
    {
        /// <summary>Off in tests: nothing may listen to the whole keyboard then.</summary>
        public static bool WatchKeyboard = true;

        readonly Func<string> current;
        readonly Func<string[]> others;
        readonly Func<string, bool> save;
        readonly Action<bool> recordingChanged;
        readonly bool talk, clearable;
        readonly string name, id;
        readonly Border caps = new Border();
        readonly Button change, remove;
        readonly TextBlock note = Ui.Text("", Theme.Callout, "HoldText");
        readonly DispatcherTimer limit = new DispatcherTimer();
        readonly Native.HookProc proc;
        ChordRecorder recorder;
        IntPtr hook = IntPtr.Zero;
        readonly List<int> down = new List<int>();
        string message = "";
        bool refused;

        public ShortcutBox(string name, string id, bool talk, bool clearable, Func<string> current, Func<string[]> others,
                           Func<string, bool> save, Action<bool> recordingChanged)
        {
            this.name = name;
            this.id = id;
            this.talk = talk;
            this.clearable = clearable;
            this.current = current;
            this.others = others;
            this.save = save;
            this.recordingChanged = recordingChanged;
            proc = Hook; // kept, or it would be collected while Windows still calls it
            caps.VerticalAlignment = VerticalAlignment.Center;
            change = Ui.Button("Secondary", "Change", id + "-change", delegate { if (recorder == null) Start(); else Stop(); });
            remove = Ui.Button("Link", "Remove", id + "-remove", delegate { message = ""; save(""); Show(); });
            Ui.At(change, 10, 0, 0, 0);
            Ui.At(remove, 4, 0, 0, 0);
            StackPanel row = Ui.Row(caps, change, remove);
            row.HorizontalAlignment = HorizontalAlignment.Right;
            note.TextAlignment = TextAlignment.Right;
            note.MaxWidth = 300;
            note.HorizontalAlignment = HorizontalAlignment.Right;
            Ui.Live(note);
            Ui.Name(note, null, id + "-note");
            Children.Add(row);
            Children.Add(Ui.At(note, 0, 5, 0, 0));
            limit.Interval = TimeSpan.FromSeconds(12);
            limit.Tick += delegate { Stop(); };
            PreviewKeyDown += delegate(object s, KeyEventArgs e) { Typed(e, true); };
            PreviewKeyUp += delegate(object s, KeyEventArgs e) { Typed(e, false); };
            LostKeyboardFocus += delegate { if (recorder != null && hook == IntPtr.Zero) Stop(); };
            Unloaded += delegate { Stop(); };
            Show();
        }

        public void Show()
        {
            string chord = current();
            if (recorder != null)
            {
                caps.Child = recorder.Held.Length > 0 ? (UIElement)Ui.Keycaps(recorder.Held) : Ui.Text("Press the keys", Theme.Body, "Accent", true);
            }
            else caps.Child = chord.Length > 0 ? (UIElement)Ui.Keycaps(chord) : Ui.Text("None", Theme.Body, "Ink2");
            change.Content = recorder != null ? "Cancel" : "Change";
            Ui.Name(change, (recorder != null ? "Cancel: " : "Change: ") + name + ", now " + (chord.Length > 0 ? Keys.Words(chord) : "none"));
            Ui.Name(remove, "Remove: " + name);
            Ui.Show(remove, clearable && chord.Length > 0 && recorder == null);
            string text = message;
            bool bad = refused;
            if (text.Length == 0 && chord.Length > 0 && recorder == null)
            {
                Keys.Problem p = Keys.Check(chord, talk, others());
                if (p != null) { text = p.Text; bad = p.Refused; }
            }
            note.Text = text;
            Ui.Paint(note, TextBlock.ForegroundProperty, bad ? "CutawayText" : "HoldText");
            Ui.Show(note, text.Length > 0);
        }

        void Start()
        {
            message = "";
            recorder = new ChordRecorder();
            down.Clear();
            recordingChanged(true); // the engine lets go of the keys, so pressing them here does nothing else
            if (WatchKeyboard) hook = Native.SetWindowsHookExW(13, proc, Native.GetModuleHandleW(null), 0); // WH_KEYBOARD_LL
            limit.Start();
            Ui.Focus(change);
            Show();
        }

        void Stop()
        {
            if (recorder == null && hook == IntPtr.Zero) return;
            bool was = recorder != null;
            recorder = null;
            limit.Stop();
            if (hook != IntPtr.Zero) Native.UnhookWindowsHookEx(hook);
            hook = IntPtr.Zero;
            if (was) recordingChanged(false);
            Show();
        }

        // Without the hook (tests, or Windows refused it) the window's own keys do.
        void Typed(KeyEventArgs e, bool isDown)
        {
            if (recorder == null || hook != IntPtr.Zero) return;
            e.Handled = true;
            Take(KeyInterop.VirtualKeyFromKey(e.Key == Key.System ? e.SystemKey : e.Key), isDown);
        }

        IntPtr Hook(int code, IntPtr w, IntPtr l)
        {
            if (code < 0 || recorder == null && down.Count == 0) return Native.CallNextHookEx(hook, code, w, l);
            int vk = Marshal.ReadInt32(l), message = w.ToInt32();
            bool isDown = message == 0x100 || message == 0x104;
            if (isDown) { if (recorder != null && !down.Contains(vk)) down.Add(vk); }
            else if (!down.Remove(vk)) return Native.CallNextHookEx(hook, code, w, l); // pressed before: its release belongs to others
            Dispatcher.BeginInvoke(DispatcherPriority.Input, (Action)delegate { Take(vk, isDown); });
            return new IntPtr(1); // Windows does not see it: Win must not open Start here
        }

        void Take(int vk, bool isDown)
        {
            if (recorder == null)
            {
                if (down.Count == 0) Stop(); // the last key of the shortcut was let go
                return;
            }
            string key = Keys.FromCode(vk);
            if (key == null)
            {
                if (isDown) { message = "That key cannot be part of a shortcut."; refused = true; Show(); }
                return;
            }
            recorder.Key(key, isDown);
            if (recorder.Result == null) { Show(); return; }
            string chord = recorder.Result;
            if (chord.Length > 0)
            {
                Keys.Problem p = Keys.Check(chord, talk, others());
                message = p != null ? p.Text : "";
                refused = p != null && p.Refused;
                if (!refused) save(chord);
            }
            recorder = null;
            recordingChanged(false);
            if (hook == IntPtr.Zero || down.Count == 0) Stop();
            limit.Stop();
            Show();
            if (message.Length > 0) Ui.Announce(note);
            if (hook != IntPtr.Zero) limit.Start(); // never keeps the hook for long, whatever happens to the releases
        }
    }
}

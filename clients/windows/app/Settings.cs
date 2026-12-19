// settings.json: the engine's settings (APP.md, "Settings") and the app's own,
// in one flat file. A value that makes no sense takes its default, a file that
// cannot be read is kept as settings.json.bad, and keys of a newer version stay.

using System;
using System.Collections.Generic;
using System.IO;

namespace Freefall.App
{
    sealed class Settings
    {
        sealed class Def
        {
            public string Key;
            public object Default;
            public bool Engine;
            public string[] Choices;
            public double Min, Max;
        }

        static readonly Dictionary<string, Def> Defs = new Dictionary<string, Def>();

        static Def Add(string key, object value, bool engine, params string[] choices)
        {
            Def d = new Def();
            d.Key = key;
            d.Default = value;
            d.Engine = engine;
            d.Choices = choices.Length > 0 ? choices : null;
            Defs[key] = d;
            return d;
        }

        static void Range(Def d, double min, double max)
        {
            d.Min = min;
            d.Max = max;
        }

        static Settings()
        {
            // What the engine gets with `configure`.
            Add("mode", "background", true, "dry-run", "background", "drive", "guide");
            Add("capture", "screen", true, "screen", "app");
            Add("private_app", "", true);
            Add("provider", "", true);
            Add("stt", "", true);
            Add("stt_language", "", true);
            Add("live_provider", "local", true);
            Add("live_nameless", false, true);
            Add("speak", false, true);
            Add("confirmations", true, true);
            Range(Add("countdown", 15, true), 3, 60);
            Add("drive_allowed", false, true);
            Add("raise_apps", true, true);
            Add("draw", true, true);
            Add("draw_visible", true, true);
            Add("memory", true, true);
            Add("microphone", "", true);
            Add("pointer_tolerance", "standard", true, "standard", "assistive");
            Add("talk_key", "ctrl+win", true);
            Add("open_key", "ctrl+alt+space", true);
            Add("stop_key", "", true);
            Add("brain_url", "ws://127.0.0.1:8765/v1/session", true);
            Add("start_brain", true, true);
            Add("start_ollama", true, true);
            Add("ollama_dir", "", true);

            // The app's own.
            Add("show_companion", true, false);
            Add("follow_cursor", true, false);
            Add("pointer_speed", "normal", false, "slow", "normal", "fast");
            Add("see_freefall", false, false);
            Add("speak_replies", false, false);
            Add("voice_name", "", false);
            Range(Add("voice_rate", 0.5, false), 0, 1);
            Add("onboarded", false, false);
            Range(Add("welcome_step", 0, false), 0, 4);
            Add("tray_hint_shown", false, false);
            Add("update_daily", false, false);
            Range(Add("update_checked", 0.0, false), 0, 1e12);
            Add("panel_placed", false, false);
            Range(Add("panel_x", 0, false), -100000, 100000);
            Range(Add("panel_y", 0, false), -100000, 100000);
            Add("panel_from_bottom", true, false);
        }

        readonly Dictionary<string, object> values = new Dictionary<string, object>();
        readonly Dictionary<string, object> others = new Dictionary<string, object>();
        readonly string path;

        /// <summary>The recipients accepted so far; null before the first yes.</summary>
        public List<string> Consent;
        /// <summary>The file could not be read: the defaults are in use and the old file is kept.</summary>
        public bool Damaged { get; private set; }

        public Settings(string path)
        {
            this.path = path;
            foreach (Def d in Defs.Values) values[d.Key] = d.Default;
        }

        public bool B(string key) { return (bool)values[key]; }
        public string S(string key) { return (string)values[key]; }
        public int I(string key) { return (int)values[key]; }
        public double D(string key) { return (double)values[key]; }

        /// <summary>Stores a value that fits the key; true when it changed.</summary>
        public bool Set(string key, object value)
        {
            object ok = Fit(Defs[key], value);
            if (ok == null || ok.Equals(values[key])) return false;
            values[key] = ok;
            return true;
        }

        public static object Default(string key) { return Defs[key].Default; }
        public static bool ForEngine(string key) { return Defs[key].Engine; }

        static object Fit(Def d, object v)
        {
            if (d.Default is bool) return v is bool ? v : null;
            if (d.Default is string)
            {
                string s = v as string;
                if (s == null || s.Length > 2000) return null;
                return d.Choices == null || Array.IndexOf(d.Choices, s) >= 0 ? s : null;
            }
            if (!J.IsNumber(v)) return null;
            double n = Convert.ToDouble(v, System.Globalization.CultureInfo.InvariantCulture);
            if (double.IsNaN(n)) return null;
            n = Math.Max(d.Min, Math.Min(d.Max, n));
            return d.Default is int ? (object)(int)Math.Round(n) : n;
        }

        // ---- the file ----

        public void Load()
        {
            string text;
            try
            {
                if (!File.Exists(path)) return;
                text = File.ReadAllText(path);
            }
            catch (IOException e) { Log.Error("read settings", e); return; }
            catch (UnauthorizedAccessException e) { Log.Error("read settings", e); return; }
            Dictionary<string, object> map = Json.Parse(text);
            if (map == null)
            {
                Damaged = true;
                Log.Line("settings.json could not be read; kept as settings.json.bad, defaults in use");
                if (!Native.MoveFileExW(path, path + ".bad", 0x1)) Log.Line("settings.json.bad could not be written");
                return;
            }
            foreach (KeyValuePair<string, object> pair in map)
            {
                if (pair.Key == "consent")
                {
                    // Only a list is a yes. Anything else asks again.
                    if (pair.Value is object[] || pair.Value is System.Collections.ArrayList) Consent = J.Strings(map, "consent");
                    continue;
                }
                Def d;
                if (!Defs.TryGetValue(pair.Key, out d)) { others[pair.Key] = pair.Value; continue; }
                object ok = Fit(d, pair.Value);
                if (ok != null) values[pair.Key] = ok;
                else Log.Line("settings.json: " + pair.Key + " has a value that does not fit; default in use");
            }
            if (S("mode") == "drive" && !B("drive_allowed")) values["mode"] = "background";
        }

        public bool Save()
        {
            Dictionary<string, object> map = new Dictionary<string, object>(others);
            foreach (KeyValuePair<string, object> pair in values) map[pair.Key] = pair.Value;
            map["consent"] = Consent;
            return Files.WriteWhole(path, Json.WriteLines(map));
        }

        /// <summary>The `settings` of `configure`.</summary>
        public Dictionary<string, object> ForEngine()
        {
            Dictionary<string, object> map = new Dictionary<string, object>();
            foreach (Def d in Defs.Values) if (d.Engine) map[d.Key] = values[d.Key];
            map["consent"] = Consent;
            return map;
        }
    }
}

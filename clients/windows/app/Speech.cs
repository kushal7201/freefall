// Spoken replies with the voices of Windows (System.Speech). Nothing leaves
// the PC. Loaded on the first use: most people never turn this on.

using System;
using System.Collections.Generic;
using System.Speech.Synthesis;

namespace Freefall.App
{
    sealed class Voice : IDisposable
    {
        /// <summary>A reply nobody asked to hear in full, and a text the user wants to have read.</summary>
        internal const int MaxChars = 1200, MaxAloud = 6000;

        readonly Settings settings;
        readonly bool silent;
        SpeechSynthesizer synth;
        bool speaking, failed;

        /// <summary>A reply starts or stops being read: hands-free must not listen to it.</summary>
        public event Action<bool> SpeakingChanged;

        /// <param name="silent">Tests: everything runs, into nothing.</param>
        public Voice(Settings settings, bool silent)
        {
            this.settings = settings;
            this.silent = silent;
        }

        bool Open()
        {
            if (synth != null) return true;
            if (failed) return false;
            try
            {
                synth = new SpeechSynthesizer();
                if (silent) synth.SetOutputToNull();
                else synth.SetOutputToDefaultAudioDevice();
                synth.SpeakCompleted += delegate { Speaking(synth != null && synth.State == SynthesizerState.Speaking); };
                return true;
            }
            catch (Exception e) // no voices, no speakers, a broken speech install
            {
                Log.Error("open the Windows voice", e);
                Dispose();
                failed = true;
                return false;
            }
        }

        void Speaking(bool on)
        {
            if (speaking == on) return;
            speaking = on;
            Action<bool> changed = SpeakingChanged;
            if (changed != null) changed(on);
        }

        /// <summary>Reads a reply, after the one that is being read. False when Windows has no voice.</summary>
        /// <param name="aloud">The user asked for it: more of it, and at once.</param>
        public bool Speak(string text, bool aloud = false)
        {
            if (aloud) Stop();
            text = Plain(text, aloud ? MaxAloud : MaxChars);
            if (text.Length == 0 || !Open()) return text.Length == 0;
            try
            {
                synth.Rate = (int)Math.Round(settings.D("voice_rate") * 12 - 6); // 0.5 is the voice's own pace
                string wanted = settings.S("voice_name");
                if (wanted.Length > 0 && synth.Voice.Name != wanted)
                {
                    try { synth.SelectVoice(wanted); }
                    catch (ArgumentException) { } // a voice that was removed: the default one speaks
                }
                synth.SpeakAsync(text);
                Speaking(true);
                return true;
            }
            catch (Exception e)
            {
                Log.Error("speak", e);
                Dispose();
                return false;
            }
        }

        /// <summary>Silent at once. True when something was being read.</summary>
        public bool Stop()
        {
            if (synth == null || !speaking) return false;
            try { synth.SpeakAsyncCancelAll(); }
            catch (Exception e) { Log.Error("stop speaking", e); }
            Speaking(false);
            return true;
        }

        public List<string> Names()
        {
            List<string> names = new List<string>();
            if (!Open()) return names;
            try
            {
                foreach (InstalledVoice v in synth.GetInstalledVoices()) if (v.Enabled) names.Add(v.VoiceInfo.Name);
            }
            catch (Exception e) { Log.Error("list voices", e); }
            return names;
        }

        /// <summary>The words of an answer without its markup, and not longer than anyone listens.</summary>
        public static string Plain(string text, int max = MaxChars)
        {
            List<string> lines = new List<string>();
            bool code = false;
            foreach (string raw in (text ?? "").Replace("\r", "").Split('\n'))
            {
                string line = raw.Trim();
                if (line.StartsWith("```")) { code = !code; continue; }
                if (code) continue;
                line = line.TrimStart('#', '>', '*', '-', ' ').Replace("**", "").Replace("__", "").Replace("`", "");
                if (line.Length > 0) lines.Add(line);
            }
            string all = string.Join("\n", lines.ToArray());
            if (all.Length <= max) return all;
            int end = all.LastIndexOf(". ", max, StringComparison.Ordinal);
            return all.Substring(0, end > max / 2 ? end + 1 : max);
        }

        public void Dispose()
        {
            SpeechSynthesizer s = synth;
            synth = null;
            Speaking(false);
            if (s == null) return;
            try { s.SpeakAsyncCancelAll(); s.Dispose(); }
            catch (Exception e) { Log.Error("close the Windows voice", e); }
        }
    }
}

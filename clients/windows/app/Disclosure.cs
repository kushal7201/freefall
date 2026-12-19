// What Freefall tells people about the data it uses, and who gets it: the
// words of the Mac app (Disclosure.swift) for this PC. Pure, so it is checked.

using System;
using System.Collections.Generic;

namespace Freefall.App
{
    static class Disclosure
    {
        /// <summary>"OpenAI", "OpenAI and Google", "OpenRouter, Google and OpenAI".</summary>
        public static string List(IList<string> names)
        {
            if (names == null || names.Count == 0) return "";
            if (names.Count == 1) return names[0];
            List<string> first = new List<string>(names);
            first.RemoveAt(first.Count - 1);
            return string.Join(", ", first.ToArray()) + " and " + names[names.Count - 1];
        }

        /// <summary>Who gets data for a planner or Live spec; null when it runs on this PC.</summary>
        public static string Company(string spec)
        {
            if (string.IsNullOrEmpty(spec)) return null;
            string vendor = spec.Split(':')[0].Trim().ToLowerInvariant();
            string model = spec.Length > vendor.Length + 1 ? spec.Substring(vendor.Length + 1) : "";
            string company;
            switch (vendor)
            {
                case "openrouter": company = "OpenRouter"; break;
                case "openai": case "openai-responses": case "openai-realtime": case "realtime": company = "OpenAI"; break;
                case "anthropic": case "claude": company = "Anthropic"; break;
                case "gemini": case "google": case "gemini-live": case "gemini-duplex": company = "Google"; break;
                case "deepseek": company = "DeepSeek"; break;
                case "ollama": case "local": case "fake": case "demo": case "off": case "parakeet": case "shruti": case "canary": case "whisper": return null;
                default: return vendor; // named by its own id, never left out
            }
            string made = model.IndexOf('/') > 0 ? Maker(model.Substring(0, model.IndexOf('/'))) : null;
            return made == null || made == company ? company : company + " (" + made + " model)";
        }

        static string Maker(string prefix)
        {
            switch (prefix.ToLowerInvariant())
            {
                case "google": return "Google";
                case "openai": return "OpenAI";
                case "anthropic": return "Anthropic";
                case "meta-llama": case "meta": return "Meta";
                case "mistralai": case "mistral": return "Mistral";
                case "qwen": return "Alibaba Cloud";
                case "x-ai": case "xai": return "xAI";
                case "deepseek": return "DeepSeek";
                case "moonshotai": return "Moonshot AI";
                case "z-ai": return "Zhipu AI";
                case "amazon": return "Amazon";
                case "microsoft": return "Microsoft";
                default: return null;
            }
        }

        /// <summary>The text the user says yes to.</summary>
        public static string FirstRun(IList<string> recipients, bool voiceLocal, bool memory)
        {
            if (recipients == null || recipients.Count == 0)
                return "Freefall reads your screen, your voice and the text of the app you are using on this PC only, while it is running."
                    + (memory ? " " + MemoryLocal : "");
            string who = List(recipients);
            return (voiceLocal
                    ? "Freefall sends your screen and the text of the app you are using to " + who + ", while it is running. Your voice stays on this PC."
                    : "Freefall sends your screen, your voice and the text of the app you are using to " + who + ", while it is running.")
                + (memory ? " " + MemorySent : "");
        }

        public static string New(IList<string> names)
        {
            return names == null || names.Count == 0 ? "" : "New since you last agreed: " + List(names) + ".";
        }

        /// <summary>One sentence for now: what is used, and who gets it.</summary>
        public static string Indicator(bool oneApp, string app, IList<string> recipients, bool active, bool voiceLocal)
        {
            bool local = recipients == null || recipients.Count == 0;
            string who = local ? "" : List(recipients), stays = voiceLocal ? "; your voice stays on this PC" : "";
            if (!oneApp)
            {
                if (local) return "Your screen, voice and app text stay on this PC";
                string what = voiceLocal ? "your screen and app text" : "your screen, voice and app text";
                return active ? "Sending " + what + " to " + who + stays : "Shared with " + who + " when you ask: " + what + stays;
            }
            if (string.IsNullOrEmpty(app)) return "Private mode: pick an app to share";
            if (local) return "Private: only " + app + ", and it stays on this PC";
            return active ? "Private: sending only " + app + " to " + who + stays
                : "Private: " + app + " only, shared with " + who + " when you ask" + stays;
        }

        public static string Scope(bool oneApp, bool local)
        {
            if (oneApp) return "Only that app's windows are used. Everything else is blacked out, and Freefall reads and acts in that app only.";
            return local
                ? "Every window on the display you are using is read by the model on this PC while Freefall works, plus your voice and the text of the app you are using."
                : "Every window on the display you are using goes to the model while Freefall works, plus your voice and the text of the app you are using.";
        }

        public static string Notes(string planner)
        {
            return planner == null ? "Notes for one app stay on this PC: the model you picked runs here."
                : "Notes for one app go to " + planner + " with requests while that app is the one Freefall works in or the one in front.";
        }

        public const string PrivateHint = "Private mode uses only the windows of one app you pick.";
        public const string MemorySent =
            "Memory is on: your requests also carry a short list of your recent tasks and stated preferences, kept only on this PC.";
        public const string MemoryLocal = "Memory is on: your recent tasks and stated preferences stay on this PC.";
        public const string Report =
            "Copies the app and Windows versions, mode, model name, whether a key is saved, the last task's state and error lines from the logs, "
            + "for a GitHub issue. No keys, no request text and nothing seen on screen.";
    }
}

// API keys for people who pick a hosted provider. They live in Windows
// Credential Manager as "Freefall:OPENAI_API_KEY" and so on, for the engine to
// read. The app writes and deletes them and asks whether one exists; it never
// reads a value back, shows it, logs it or sends it over the pipe.

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace Freefall.App
{
    /// <summary>A hosted planner: never the default, used only after the user picked it, saved a key and said yes.</summary>
    sealed class Provider
    {
        public readonly string Name, Vendor, KeyName, Model, KeyPage;

        Provider(string name, string vendor, string keyName, string model, string keyPage)
        {
            Name = name;
            Vendor = vendor;
            KeyName = keyName;
            Model = model;
            KeyPage = keyPage;
        }

        public static readonly Provider[] All =
        {
            new Provider("OpenRouter", "openrouter", "OPENROUTER_API_KEY", "anthropic/claude-haiku-5.5", "openrouter.ai/keys"),
            new Provider("OpenAI", "openai", "OPENAI_API_KEY", "gpt-6-luna", "platform.openai.com/api-keys"),
            new Provider("Anthropic", "anthropic", "ANTHROPIC_API_KEY", "claude-haiku-5-5", "console.anthropic.com/settings/keys"),
            new Provider("Gemini", "gemini", "GEMINI_API_KEY", "gemini-3.1-flash-lite", "aistudio.google.com/apikey"),
            new Provider("DeepSeek", "deepseek", "DEEPSEEK_API_KEY", "deepseek-flash", "platform.deepseek.com/api_keys")
        };

        public static Provider ByVendor(string vendor)
        {
            foreach (Provider p in All) if (p.Vendor == vendor) return p;
            return null;
        }
    }

    static class Credentials
    {
        const uint Generic = 1, LocalMachine = 2;
        const int MaxBytes = 2560; // CRED_MAX_CREDENTIAL_BLOB_SIZE

        /// <summary>Tests keep keys in memory instead: key name -> whether one is saved.</summary>
        public static Dictionary<string, bool> Pretend;

        static string Target(string keyName) { return "Freefall:" + keyName; }

        public static bool Has(string keyName)
        {
            bool saved;
            if (Pretend != null) return Pretend.TryGetValue(keyName, out saved) && saved;
            IntPtr found;
            if (!Native.CredReadW(Target(keyName), Generic, 0, out found)) return false;
            Native.CredFree(found);
            return true;
        }

        /// <summary>Null when it is saved, else why not.</summary>
        public static string Save(string keyName, string key)
        {
            key = (key ?? "").Trim();
            if (key.Length == 0) return "Paste the key first.";
            foreach (char c in key)
                if (c <= ' ' || c > '~') return "That does not look like a key: it has spaces or unusual characters.";
            if (Pretend != null) { Pretend[keyName] = true; return null; }
            return Write(Target(keyName), keyName, key, LocalMachine);
        }

        internal static string Write(string target, string user, string key, uint persist)
        {
            byte[] bytes = Encoding.UTF8.GetBytes(key);
            if (bytes.Length > MaxBytes) return "That is too long for a key.";
            IntPtr blob = Marshal.AllocHGlobal(bytes.Length);
            try
            {
                Marshal.Copy(bytes, 0, blob, bytes.Length);
                Native.Credential c = new Native.Credential();
                c.Type = Generic;
                c.TargetName = target;
                c.UserName = user;
                c.Blob = blob;
                c.BlobSize = (uint)bytes.Length;
                c.Persist = persist;
                if (Native.CredWriteW(ref c, 0)) return null;
                int error = Marshal.GetLastWin32Error();
                Log.Line("could not save a key, Windows error " + error);
                return "Windows could not save the key (error " + error + ").";
            }
            finally
            {
                Array.Clear(bytes, 0, bytes.Length);
                Marshal.Copy(bytes, 0, blob, bytes.Length); // no copy of the key stays in memory here
                Marshal.FreeHGlobal(blob);
            }
        }

        public static bool Delete(string keyName)
        {
            if (Pretend != null) return Pretend.Remove(keyName);
            return Native.CredDeleteW(Target(keyName), Generic, 0);
        }
    }
}

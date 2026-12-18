// Is there a newer release? Asks GitHub only when the user clicks, or once a
// day when they turned that on. It tells; it never downloads anything.

using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Threading;
using System.Windows.Threading;

namespace Freefall.App
{
    static class Updates
    {
        const string Repository = "kushal7201/freefall";
        const string Latest = "https://api.github.com/repos/" + Repository + "/releases/latest";
        public const string Pages = "https://github.com/" + Repository;
        public const string Releases = Pages + "/releases";

        public sealed class Answer
        {
            /// <summary>The newer version, or null.</summary>
            public string Newer;
            public string Page = Releases;
            /// <summary>One sentence for the user.</summary>
            public string Text;
        }

        public static void Check(Dispatcher ui, Action<Answer> done)
        {
            ThreadPool.QueueUserWorkItem(delegate
            {
                Answer a;
                try { a = Read(Fetch(), Program.Version); }
                catch (WebException e)
                {
                    HttpWebResponse r = e.Response as HttpWebResponse;
                    a = new Answer();
                    a.Text = r != null && r.StatusCode == HttpStatusCode.NotFound ? "No release has been published yet."
                        : "Could not reach GitHub. Check your connection and try again.";
                }
                catch (Exception e)
                {
                    Log.Error("check for updates", e);
                    a = new Answer();
                    a.Text = "Could not read GitHub's answer. Try again later.";
                }
                ui.BeginInvoke(DispatcherPriority.Background, (Action)delegate { done(a); });
            });
        }

        static string Fetch()
        {
            HttpWebRequest q = (HttpWebRequest)WebRequest.Create(Latest);
            q.UserAgent = "Freefall-Windows";
            q.Accept = "application/vnd.github+json";
            q.Timeout = q.ReadWriteTimeout = 10000;
            q.AllowAutoRedirect = true;
            using (WebResponse r = q.GetResponse())
            using (StreamReader s = new StreamReader(r.GetResponseStream()))
            {
                char[] text = new char[1 << 20]; // no release answer is longer
                int n, all = 0;
                while (all < text.Length && (n = s.Read(text, all, text.Length - all)) > 0) all += n;
                return new string(text, 0, all);
            }
        }

        internal static Answer Read(string json, string current)
        {
            Answer a = new Answer();
            Dictionary<string, object> m = Json.Parse(json);
            string tag = J.Str(m, "tag_name"), page = J.Str(m, "html_url");
            if (Ours(page)) a.Page = page;
            string version = tag.StartsWith("v") ? tag.Substring(1) : tag;
            if (Parts(version) == null) a.Text = "Could not read GitHub's answer. Try again later.";
            else if (IsNewer(version, current))
            {
                a.Newer = version;
                a.Text = "Freefall " + version + " is out. You have " + current + ".";
            }
            else a.Text = "Freefall " + current + " is the latest version.";
            return a;
        }

        static int[] Parts(string version)
        {
            string[] p = (version ?? "").Split('.');
            if (p.Length != 3) return null;
            int[] n = new int[3];
            for (int i = 0; i < 3; i++) if (p[i].Length > 6 || !int.TryParse(p[i], out n[i]) || n[i] < 0) return null;
            return n;
        }

        /// <summary>Strictly newer, and both well formed.</summary>
        internal static bool IsNewer(string candidate, string current)
        {
            int[] a = Parts(candidate), b = Parts(current);
            if (a == null || b == null) return false;
            for (int i = 0; i < 3; i++) if (a[i] != b[i]) return a[i] > b[i];
            return false;
        }

        static bool Ours(string url)
        {
            return url.StartsWith(Pages + "/", StringComparison.OrdinalIgnoreCase);
        }

        /// <summary>Opens a page of this project in the browser; anything else opens the releases page.</summary>
        public static void OpenPage(string url) { Open(Ours(url ?? "") ? url : Releases); }

        /// <summary>A page, a folder or a Windows settings page.</summary>
        public static void Open(string target)
        {
            if (ShellWindow.Testing) return;
            try
            {
                ProcessStartInfo i = new ProcessStartInfo(target);
                i.UseShellExecute = true;
                using (Process.Start(i)) { }
            }
            catch (Win32Exception e) { Log.Error("open a page", e); }
            catch (FileNotFoundException e) { Log.Error("open a page", e); }
        }
    }
}

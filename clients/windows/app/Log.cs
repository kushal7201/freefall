// Where files live, the app's log, and files that are never half written.

using System;
using System.IO;
using System.Text;

namespace Freefall.App
{
    /// <summary>
    /// %APPDATA%\Freefall (settings) and %LOCALAPPDATA%\Freefall (logs).
    /// FREEFALL_APP_DATA puts both in one folder, for tests; the engine follows it too.
    /// </summary>
    static class Paths
    {
        static string over;

        public static string Override
        {
            get
            {
                if (over == null) over = Environment.GetEnvironmentVariable("FREEFALL_APP_DATA") ?? "";
                return over;
            }
            set { over = value ?? ""; }
        }

        public static string Roaming { get { return Folder(Environment.SpecialFolder.ApplicationData); } }
        public static string Local { get { return Folder(Environment.SpecialFolder.LocalApplicationData); } }
        public static string Logs { get { return Path.Combine(Local, "logs"); } }
        public static string Settings { get { return Path.Combine(Roaming, "settings.json"); } }
        /// <summary>The folder Freefall.exe is in.</summary>
        public static string App { get { return AppDomain.CurrentDomain.BaseDirectory; } }

        static string Folder(Environment.SpecialFolder folder)
        {
            return Override.Length > 0 ? Override : Path.Combine(Environment.GetFolderPath(folder), "Freefall");
        }
    }

    /// <summary>A text file that never grows past a size: the older half moves to NAME.old.</summary>
    sealed class CappedFile
    {
        readonly string path;
        readonly long cap;
        readonly object gate = new object();

        public CappedFile(string path, long cap)
        {
            this.path = path;
            this.cap = cap;
        }

        public void Append(string text)
        {
            lock (gate)
            {
                try
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(path));
                    FileInfo info = new FileInfo(path);
                    if (info.Exists && info.Length > cap)
                    {
                        string old = path + ".old";
                        if (File.Exists(old)) File.Delete(old);
                        File.Move(path, old);
                    }
                    using (FileStream s = new FileStream(path, FileMode.Append, FileAccess.Write, FileShare.ReadWrite | FileShare.Delete))
                    {
                        byte[] bytes = new UTF8Encoding(false).GetBytes(text);
                        s.Write(bytes, 0, bytes.Length);
                    }
                }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }
            }
        }
    }

    /// <summary>
    /// app.log: what went wrong and where. Never the text of a request, an
    /// answer, a key or a line of the engine: only kinds, counts and places.
    /// </summary>
    static class Log
    {
        static CappedFile file;

        static CappedFile Open()
        {
            if (file == null) file = new CappedFile(Path.Combine(Paths.Logs, "app.log"), 512 * 1024);
            return file;
        }

        public static void Line(string text)
        {
            Open().Append(DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss.fff", System.Globalization.CultureInfo.InvariantCulture)
                + " " + text.Replace("\r", " ").Replace("\n", " ") + "\r\n");
        }

        /// <summary>The kind of error and where, not its message: a message can quote what the user typed.</summary>
        public static void Error(string where, Exception e)
        {
            StringBuilder b = new StringBuilder("error in ").Append(where);
            for (Exception x = e; x != null; x = x.InnerException)
            {
                b.Append(" | ").Append(x.GetType().FullName);
                System.ComponentModel.Win32Exception w = x as System.ComponentModel.Win32Exception;
                if (w != null) b.Append(" ").Append(w.NativeErrorCode);
                IOException io = x as IOException;
                if (io != null) b.Append(" 0x").Append(io.HResult.ToString("X8"));
                if (x.StackTrace != null)
                {
                    string[] frames = x.StackTrace.Split('\n');
                    for (int i = 0; i < frames.Length && i < 12; i++) b.Append(" < ").Append(frames[i].Trim());
                }
            }
            Line(b.ToString());
        }

        /// <summary>The last lines, for a report when the engine cannot write one.</summary>
        public static string Tail(int lines)
        {
            try
            {
                string path = Path.Combine(Paths.Logs, "app.log");
                if (!File.Exists(path)) return "";
                string[] all = File.ReadAllLines(path);
                int from = Math.Max(0, all.Length - lines);
                return string.Join("\r\n", all, from, all.Length - from);
            }
            catch (IOException) { return ""; }
            catch (UnauthorizedAccessException) { return ""; }
        }
    }

    static class Files
    {
        /// <summary>Writes the whole file or none of it: a new file, flushed, then moved over the old one.</summary>
        public static bool WriteWhole(string path, string text)
        {
            string temp = path + ".new";
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(path));
                using (FileStream s = new FileStream(temp, FileMode.Create, FileAccess.Write, FileShare.None))
                {
                    byte[] bytes = new UTF8Encoding(false).GetBytes(text);
                    s.Write(bytes, 0, bytes.Length);
                    s.Flush(true);
                }
                if (Native.MoveFileExW(temp, path, 0x1 | 0x8)) return true; // REPLACE_EXISTING | WRITE_THROUGH
                Log.Line("could not replace " + Path.GetFileName(path));
                return false;
            }
            catch (IOException e) { Log.Error("write " + Path.GetFileName(path), e); return false; }
            catch (UnauthorizedAccessException e) { Log.Error("write " + Path.GetFileName(path), e); return false; }
        }
    }
}

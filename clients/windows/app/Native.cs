// Win32 calls the app needs. Nothing here decides anything.

using System;
using System.Runtime.InteropServices;

namespace Freefall.App
{
    static class Native
    {
        [StructLayout(LayoutKind.Sequential)]
        public struct Rect
        {
            public int Left, Top, Right, Bottom;
            public int Width { get { return Right - Left; } }
            public int Height { get { return Bottom - Top; } }
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct Point
        {
            public int X, Y;
        }

        [StructLayout(LayoutKind.Sequential)]
        struct MonitorInfo
        {
            public int Size;
            public Rect Monitor, Work;
            public int Flags;
        }

        // ---- the computer ----

        [StructLayout(LayoutKind.Sequential)]
        struct MemoryStatus
        {
            public uint Length, Load;
            public ulong TotalPhys, AvailPhys, TotalPage, AvailPage, TotalVirtual, AvailVirtual, AvailExtended;
        }

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool GlobalMemoryStatusEx(ref MemoryStatus status);

        /// <summary>The memory of this computer in GB as it is sold (12 for one that shows 11.9); 0: not known.</summary>
        public static double MemoryGb()
        {
            MemoryStatus s = new MemoryStatus();
            s.Length = (uint)Marshal.SizeOf(typeof(MemoryStatus));
            return GlobalMemoryStatusEx(ref s) ? Math.Ceiling(s.TotalPhys / 1073741824.0) : 0;
        }

        // ---- windows ----

        public const int SwpNoSize = 0x1, SwpNoMove = 0x2, SwpNoZOrder = 0x4, SwpNoActivate = 0x10, SwpFrameChanged = 0x20;
        public const int WmEndSession = 0x16, WmSettingChange = 0x1A, WmSysColorChange = 0x15, WmExitSizeMove = 0x232, WmDpiChanged = 0x2E0;
        const int GwlExStyle = -20;
        public const long ExNoActivate = 0x08000000, ExToolWindow = 0x80, ExTransparent = 0x20;

        [DllImport("user32.dll", SetLastError = true)]
        public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, int flags);
        [DllImport("user32.dll")]
        public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
        [DllImport("user32.dll")]
        public static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern bool GetCursorPos(out Point p);
        [DllImport("user32.dll")]
        static extern bool SetForegroundWindow(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")]
        static extern bool BringWindowToTop(IntPtr hwnd);
        [DllImport("user32.dll")]
        static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("kernel32.dll")]
        static extern uint GetCurrentThreadId();
        [DllImport("user32.dll")]
        static extern bool AttachThreadInput(uint from, uint to, bool attach);
        [DllImport("user32.dll")]
        static extern bool IsHungAppWindow(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern bool AllowSetForegroundWindow(int pid);
        [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")]
        static extern IntPtr GetWindowLongPtr64(IntPtr hwnd, int index);
        [DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW")]
        static extern IntPtr SetWindowLongPtr64(IntPtr hwnd, int index, IntPtr value);
        [DllImport("user32.dll", EntryPoint = "GetWindowLongW")]
        static extern int GetWindowLong32(IntPtr hwnd, int index);
        [DllImport("user32.dll", EntryPoint = "SetWindowLongW")]
        static extern int SetWindowLong32(IntPtr hwnd, int index, int value);
        [DllImport("user32.dll")]
        static extern bool SetWindowDisplayAffinity(IntPtr hwnd, uint affinity);
        [DllImport("dwmapi.dll")]
        static extern int DwmSetWindowAttribute(IntPtr hwnd, int attribute, ref int value, int size);
        [DllImport("user32.dll")]
        static extern IntPtr MonitorFromWindow(IntPtr hwnd, int flags);
        [DllImport("user32.dll")]
        static extern IntPtr MonitorFromPoint(Point p, int flags);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern bool GetMonitorInfoW(IntPtr monitor, ref MonitorInfo info);
        [DllImport("shcore.dll")]
        static extern int GetDpiForMonitor(IntPtr monitor, int type, out uint x, out uint y);
        [DllImport("user32.dll")]
        public static extern bool DestroyIcon(IntPtr icon);

        public static void AddExStyle(IntPtr hwnd, long bits)
        {
            if (IntPtr.Size == 8)
            {
                long old = GetWindowLongPtr64(hwnd, GwlExStyle).ToInt64();
                SetWindowLongPtr64(hwnd, GwlExStyle, new IntPtr(old | bits));
            }
            else
            {
                SetWindowLong32(hwnd, GwlExStyle, GetWindowLong32(hwnd, GwlExStyle) | (int)bits);
            }
        }

        /// <summary>True when this Windows can leave a window out of screen captures (10, version 2004).</summary>
        public static bool CanExcludeFromCapture { get { return Environment.OSVersion.Version.Build >= 19041; } }

        /// <summary>Keeps a window out of every screen capture, or lets it in again.</summary>
        public static void ExcludeFromCapture(IntPtr hwnd, bool exclude)
        {
            // Older versions would paint the window black instead, hiding what is under it.
            if (hwnd == IntPtr.Zero || !CanExcludeFromCapture) return;
            SetWindowDisplayAffinity(hwnd, exclude ? 0x11u : 0u);
        }

        /// <summary>Dark system parts (shadow, system menu) and, on Windows 11, round corners.</summary>
        public static void DressWindow(IntPtr hwnd, bool dark)
        {
            try
            {
                int on = dark ? 1 : 0;
                DwmSetWindowAttribute(hwnd, 20, ref on, 4);   // DWMWA_USE_IMMERSIVE_DARK_MODE
                int round = 2;
                DwmSetWindowAttribute(hwnd, 33, ref round, 4); // DWMWA_WINDOW_CORNER_PREFERENCE; unknown before Windows 11
            }
            catch (DllNotFoundException) { }
            catch (EntryPointNotFoundException) { }
        }

        /// <summary>The work area (screen minus taskbar) and the scale of the monitor nearest to a window or point.</summary>
        public static Rect WorkArea(IntPtr hwnd, Point? at, out double scale)
        {
            IntPtr monitor = at.HasValue ? MonitorFromPoint(at.Value, 2) : hwnd != IntPtr.Zero ? MonitorFromWindow(hwnd, 2)
                : MonitorFromPoint(new Point(), 1);
            MonitorInfo info = new MonitorInfo();
            info.Size = Marshal.SizeOf(typeof(MonitorInfo));
            scale = 1;
            if (!GetMonitorInfoW(monitor, ref info))
            {
                Rect fallback = new Rect();
                fallback.Right = 1280;
                fallback.Bottom = 680;
                return fallback;
            }
            try
            {
                uint x, y;
                if (GetDpiForMonitor(monitor, 0, out x, out y) == 0 && x > 0) scale = x / 96.0;
            }
            catch (DllNotFoundException) { }
            catch (EntryPointNotFoundException) { }
            return info.Work;
        }

        /// <summary>
        /// Brings a window to the front. The open key is seen by the engine, so
        /// Windows does not always count it as this app's input and may refuse;
        /// joining the front window's input queue for a moment settles that.
        /// </summary>
        public static bool BringToFront(IntPtr hwnd)
        {
            if (hwnd == IntPtr.Zero) return false;
            SetForegroundWindow(hwnd);
            IntPtr front = GetForegroundWindow();
            if (front == hwnd) return true;
            if (front == IntPtr.Zero || IsHungAppWindow(front)) return false;
            uint pid;
            uint other = GetWindowThreadProcessId(front, out pid), mine = GetCurrentThreadId();
            if (other == 0 || other == mine || !AttachThreadInput(mine, other, true)) return false;
            try
            {
                BringWindowToTop(hwnd);
                SetForegroundWindow(hwnd);
            }
            finally { AttachThreadInput(mine, other, false); }
            return GetForegroundWindow() == hwnd;
        }

        // ---- the engine's job ----

        [StructLayout(LayoutKind.Sequential)]
        struct BasicLimits
        {
            public long PerProcessUserTimeLimit, PerJobUserTimeLimit;
            public uint LimitFlags;
            public UIntPtr MinimumWorkingSetSize, MaximumWorkingSetSize;
            public uint ActiveProcessLimit;
            public UIntPtr Affinity;
            public uint PriorityClass, SchedulingClass;
        }

        [StructLayout(LayoutKind.Sequential)]
        struct ExtendedLimits
        {
            public BasicLimits Basic;
            public ulong ReadOps, WriteOps, OtherOps, ReadBytes, WriteBytes, OtherBytes;
            public UIntPtr ProcessMemoryLimit, JobMemoryLimit, PeakProcessMemoryUsed, PeakJobMemoryUsed;
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
        static extern IntPtr CreateJobObjectW(IntPtr security, string name);
        [DllImport("kernel32.dll")]
        static extern bool SetInformationJobObject(IntPtr job, int infoClass, ref ExtendedLimits info, int size);
        [DllImport("kernel32.dll")]
        public static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
        [DllImport("kernel32.dll")]
        public static extern bool CloseHandle(IntPtr handle);

        /// <summary>
        /// A job that ends the engine when this process ends, however it ends.
        /// What the engine starts is not in it (silent breakaway): an app the
        /// user opened through Freefall must stay open when Freefall closes.
        /// The engine looks after its own brain.
        /// </summary>
        public static IntPtr KillOnCloseJob()
        {
            IntPtr job = CreateJobObjectW(IntPtr.Zero, null);
            if (job == IntPtr.Zero) return IntPtr.Zero;
            ExtendedLimits limits = new ExtendedLimits();
            limits.Basic.LimitFlags = 0x2000 | 0x1000; // KILL_ON_JOB_CLOSE | SILENT_BREAKAWAY_OK
            if (SetInformationJobObject(job, 9, ref limits, Marshal.SizeOf(typeof(ExtendedLimits)))) return job;
            CloseHandle(job);
            return IntPtr.Zero;
        }

        // ---- files and memory ----

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        public static extern bool MoveFileExW(string from, string to, int flags);
        [DllImport("kernel32.dll")]
        static extern bool SetProcessWorkingSetSize(IntPtr process, IntPtr min, IntPtr max);
        [DllImport("kernel32.dll")]
        static extern IntPtr GetCurrentProcess();

        /// <summary>Gives memory back to Windows while the app sits in the tray.</summary>
        public static void TrimMemory()
        {
            GC.Collect();
            SetProcessWorkingSetSize(GetCurrentProcess(), new IntPtr(-1), new IntPtr(-1));
        }

        // ---- keyboard, while a shortcut is being recorded ----

        public delegate IntPtr HookProc(int code, IntPtr w, IntPtr l);
        [DllImport("user32.dll", SetLastError = true)]
        public static extern IntPtr SetWindowsHookExW(int kind, HookProc proc, IntPtr module, uint thread);
        [DllImport("user32.dll")]
        public static extern bool UnhookWindowsHookEx(IntPtr hook);
        [DllImport("user32.dll")]
        public static extern IntPtr CallNextHookEx(IntPtr hook, int code, IntPtr w, IntPtr l);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
        public static extern IntPtr GetModuleHandleW(string name);

        // ---- Credential Manager ----

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        public struct Credential
        {
            public uint Flags, Type;
            public string TargetName, Comment;
            public long LastWritten;
            public uint BlobSize;
            public IntPtr Blob;
            public uint Persist, AttributeCount;
            public IntPtr Attributes;
            public string TargetAlias, UserName;
        }

        [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        public static extern bool CredWriteW(ref Credential credential, uint flags);
        [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        public static extern bool CredReadW(string target, uint type, uint flags, out IntPtr credential);
        [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        public static extern bool CredDeleteW(string target, uint type, uint flags);
        [DllImport("advapi32.dll")]
        public static extern void CredFree(IntPtr buffer);

        // ---- dark native menus (the tray menu) ----

        [DllImport("uxtheme.dll", EntryPoint = "#135")]
        static extern int SetPreferredAppMode(int mode);
        [DllImport("uxtheme.dll", EntryPoint = "#136")]
        static extern void FlushMenuThemes();

        /// <summary>Lets the tray menu follow the dark theme. Windows 10 1903 and later; light otherwise.</summary>
        public static void DarkMenus(bool dark)
        {
            if (Environment.OSVersion.Version.Build < 18362) return;
            try
            {
                SetPreferredAppMode(dark ? 2 : 3); // force dark, force light
                FlushMenuThemes();
            }
            catch (EntryPointNotFoundException) { }
            catch (DllNotFoundException) { }
        }
    }
}

// UI Automation for test_app.ps1, through Windows' COM client with
// AutoSetFocus off. The managed client (UIAutomationClient.dll) brings a window
// to the front before every click, which a test on a PC in use must never do.
// Compiled by the test against the type library inside UIAutomationCore.dll.

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using Interop.Uia;

public sealed class El
{
    readonly IUIAutomationElement e;
    internal El(IUIAutomationElement e) { this.e = e; }

    public string Name { get { return e.CurrentName ?? ""; } }
    public string Id { get { return e.CurrentAutomationId ?? ""; } }
    public bool Enabled { get { return e.CurrentIsEnabled != 0; } }

    T Pattern<T>(int id) where T : class
    {
        T p = e.GetCurrentPattern(id) as T;
        if (p == null) throw new InvalidOperationException(Id + " has no " + typeof(T).Name);
        return p;
    }

    public void Invoke() { Pattern<IUIAutomationInvokePattern>(10000).Invoke(); }
    public void Select() { Pattern<IUIAutomationSelectionItemPattern>(10010).Select(); }
    public bool Selected { get { return Pattern<IUIAutomationSelectionItemPattern>(10010).CurrentIsSelected != 0; } }
    public void Toggle() { Pattern<IUIAutomationTogglePattern>(10015).Toggle(); }
    public bool IsOn { get { return (int)Pattern<IUIAutomationTogglePattern>(10015).CurrentToggleState == 1; } }
    public void Expand() { Pattern<IUIAutomationExpandCollapsePattern>(10005).Expand(); }
    public string Value
    {
        get { return Pattern<IUIAutomationValuePattern>(10002).CurrentValue ?? ""; }
        set { Pattern<IUIAutomationValuePattern>(10002).SetValue(value); }
    }
    public double Number { set { Pattern<IUIAutomationRangeValuePattern>(10003).SetValue(value); } }
    public string Text { get { return Pattern<IUIAutomationTextPattern>(10014).DocumentRange.GetText(-1) ?? ""; } }

    public El[] All(int property, object value) { return Uia.List(e.FindAll(TreeScope.TreeScope_Descendants, Uia.Is(property, value))); }
    internal El First(string id)
    {
        IUIAutomationElement found = e.FindFirst(TreeScope.TreeScope_Descendants, Uia.Is(30011, id));
        return found != null ? new El(found) : null;
    }
}

public static class Uia
{
    static readonly IUIAutomation2 uia = Start();

    static IUIAutomation2 Start()
    {
        IUIAutomation2 u = (IUIAutomation2)new CUIAutomation8();
        u.AutoSetFocus = 0;
        return u;
    }

    internal static IUIAutomationCondition Is(int property, object value) { return uia.CreatePropertyCondition(property, value); }

    internal static El[] List(IUIAutomationElementArray all)
    {
        El[] found = new El[all.Length];
        for (int i = 0; i < found.Length; i++) found[i] = new El(all.GetElement(i));
        return found;
    }

    /// <summary>Straight from the handles: asking the desktop for them would wait for every other app too.</summary>
    public static El[] Windows(int pid)
    {
        List<El> found = new List<El>();
        foreach (IntPtr h in Visible(pid))
        {
            try { found.Add(new El(uia.ElementFromHandle(h))); }
            catch (COMException) { } // closed in between
        }
        return found.ToArray();
    }

    /// <summary>The element with this automation id in any window of the process, or null.</summary>
    public static El Find(int pid, string id)
    {
        try
        {
            foreach (El w in Windows(pid))
            {
                if (w.Id == id) return w;
                El found = w.First(id);
                if (found != null) return found;
            }
        }
        catch (COMException) { } // it went away while we looked
        return null;
    }

    /// <summary>The one among several with this id whose name fits ("recent", "search*").</summary>
    public static El FindNamed(int pid, string id, string like)
    {
        try
        {
            foreach (El w in Windows(pid))
                foreach (El x in w.All(30011, id))
                    if (Fits(x.Name, like)) return x;
        }
        catch (COMException) { }
        return null;
    }

    /// <summary>A line of an open list.</summary>
    public static El Item(int pid, string list, string like)
    {
        El l = Find(pid, list);
        if (l == null) return null;
        try { foreach (El x in l.All(30003, 50007)) if (Fits(x.Name, like)) return x; }
        catch (COMException) { }
        return null;
    }

    static bool Fits(string name, string like)
    {
        return Regex.IsMatch(name, "^" + Regex.Escape(like).Replace("\\*", ".*") + "$", RegexOptions.Singleline);
    }

    // ---- what the user would notice ----

    [StructLayout(LayoutKind.Sequential)] struct Rect { public int Left, Top, Right, Bottom; }
    delegate bool Each(IntPtr hwnd, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out Rect r);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromRect(ref Rect r, int flags);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool GetWindowDisplayAffinity(IntPtr hwnd, out uint affinity);

    static List<IntPtr> Visible(int pid)
    {
        List<IntPtr> found = new List<IntPtr>();
        EnumWindows(delegate(IntPtr h, IntPtr l)
        {
            uint p;
            GetWindowThreadProcessId(h, out p);
            if (p == pid && IsWindowVisible(h)) found.Add(h);
            return true;
        }, IntPtr.Zero);
        return found;
    }

    /// <summary>Windows of the process that touch a monitor. There must be none.</summary>
    public static int OnScreen(int pid)
    {
        int n = 0;
        foreach (IntPtr h in Visible(pid))
        {
            Rect r;
            if (GetWindowRect(h, out r) && r.Right > r.Left && r.Bottom > r.Top && MonitorFromRect(ref r, 0) != IntPtr.Zero) n++;
        }
        return n;
    }

    public static bool InFront(int pid)
    {
        uint p;
        GetWindowThreadProcessId(GetForegroundWindow(), out p);
        return p == pid;
    }

    /// <summary>17 (left out of captures) for every window.</summary>
    public static string Affinities(int pid)
    {
        List<string> found = new List<string>();
        foreach (IntPtr h in Visible(pid))
        {
            uint a;
            if (GetWindowDisplayAffinity(h, out a)) found.Add(a.ToString());
        }
        return string.Join(",", found.ToArray());
    }
}

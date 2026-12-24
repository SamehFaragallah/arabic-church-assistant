# The visible top-level windows of one process, front to back: left top width height kind (no titles are read).
param([int]$OurPid)
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public class Ow {
  public delegate bool Cb(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] public static extern bool EnumWindows(Cb cb, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
  public static List<string> List(uint pid) { var o = new List<string>(); EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) { RECT r; GetWindowRect(h, out r); int ex = GetWindowLong(h, -20); o.Add(r.L + " " + r.T + " " + (r.R - r.L) + " " + (r.B - r.T) + " " + (((ex & 8) != 0) ? "topmost" : "ordinary")); } return true; }, IntPtr.Zero); return o; }
}
"@
[void][Ow]::SetProcessDpiAwarenessContext([IntPtr](-4))
[Ow]::List($OurPid)

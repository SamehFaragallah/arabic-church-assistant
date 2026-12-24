# Says whether the window at a point belongs to our test program (no titles are read).
param([int]$X, [int]$Y, [int]$OurPid)
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Tw {
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
}
"@
[void][Tw]::SetProcessDpiAwarenessContext([IntPtr](-4))
$p = New-Object Tw+POINT; $p.X = $X; $p.Y = $Y
$h = [Tw]::WindowFromPoint($p); $root = [Tw]::GetAncestor($h, 2)
$wpid = 0; [void][Tw]::GetWindowThreadProcessId($root, [ref]$wpid)
$hp = 0; [void][Tw]::GetWindowThreadProcessId($h, [ref]$hp)
if ($wpid -eq $OurPid) { if ($hp -eq $OurPid) { "ours" } else { "ours-with-a-view" } } else { "other" }

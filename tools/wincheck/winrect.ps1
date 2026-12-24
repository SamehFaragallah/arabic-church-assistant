# Where our test program's window at a point is, and who has the keyboard (no titles are read).
param([int]$X, [int]$Y, [int]$OurPid)
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Wr {
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
}
"@
[void][Wr]::SetProcessDpiAwarenessContext([IntPtr](-4))
$p = New-Object Wr+POINT; $p.X = $X; $p.Y = $Y
$h = [Wr]::WindowFromPoint($p); $root = [Wr]::GetAncestor($h, 2)
$wpid = 0; [void][Wr]::GetWindowThreadProcessId($root, [ref]$wpid)
$fg = [Wr]::GetForegroundWindow(); $fpid = 0; [void][Wr]::GetWindowThreadProcessId($fg, [ref]$fpid)
$kb = if ($fg -eq $root) { "this window" } elseif ($fpid -eq $OurPid) { "another window of ours" } else { "another program" }
if ($wpid -ne $OurPid) { "other program's window there; keyboard: $kb"; exit }
$r = New-Object Wr+RECT; [void][Wr]::GetWindowRect($root, [ref]$r)
$view = if ($h -ne $root) { $hp = 0; [void][Wr]::GetWindowThreadProcessId($h, [ref]$hp); if ($hp -ne $OurPid) { " +video view" } else { " +child" } } else { "" }
$c = New-Object Wr+RECT; [void][Wr]::GetClientRect($root, [ref]$c); $fr = if ((($r.B - $r.T) - $c.B) -gt 20) { "framed" } else { "frameless" }
"ours at $($r.L),$($r.T) $($r.R - $r.L)x$($r.B - $r.T) $fr$view; keyboard: $kb"

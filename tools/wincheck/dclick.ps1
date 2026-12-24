# A real double click at one point, ONLY if the window there belongs to our test program (its top window's process id).
param([int]$X, [int]$Y, [int]$OurPid, [int]$Clicks = 2)
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Clk {
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}
"@
[void][Clk]::SetProcessDpiAwarenessContext([IntPtr](-4))
$p = New-Object Clk+POINT; $p.X = $X; $p.Y = $Y
$h = [Clk]::WindowFromPoint($p); $root = [Clk]::GetAncestor($h, 2)
$wpid = 0; [void][Clk]::GetWindowThreadProcessId($root, [ref]$wpid)
if ($wpid -ne $OurPid) { "NOT CLICKED: the window at $X,$Y belongs to process $wpid, not $OurPid"; exit 2 }
$before = New-Object Clk+POINT; [void][Clk]::GetCursorPos([ref]$before)
$fgBefore = [Clk]::GetForegroundWindow()
[void][Clk]::SetCursorPos($X, $Y); Start-Sleep -Milliseconds 120
$now = New-Object Clk+POINT; [void][Clk]::GetCursorPos([ref]$now)
if ($now.X -ne $X -or $now.Y -ne $Y) { [void][Clk]::SetCursorPos($before.X, $before.Y); "NOT CLICKED: the pointer went to $($now.X),$($now.Y), not $X,$Y"; exit 3 }
for ($i = 0; $i -lt $Clicks; $i++) { [Clk]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [Clk]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 90 }
Start-Sleep -Milliseconds 300
$fgAfter = [Clk]::GetForegroundWindow()
[void][Clk]::SetCursorPos($before.X, $before.Y)
"clicked $Clicks at $X,$Y on window $root of process $wpid; keyboard window before $fgBefore after $fgAfter (same: $($fgBefore -eq $fgAfter))"

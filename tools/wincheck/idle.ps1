Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Idle2 { [StructLayout(LayoutKind.Sequential)] struct LII { public uint cb; public uint t; }
[DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LII l);
public static double Seconds() { LII l = new LII(); l.cb = 8; GetLastInputInfo(ref l); return ((uint)Environment.TickCount - l.t) / 1000.0; } }
"@
"{0:N1}" -f [Idle2]::Seconds()

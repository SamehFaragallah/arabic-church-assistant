// Arabic Church Assistant: the program at the top of the app's folder. It starts bin\Arabic Church Assistant.exe from
// beside itself, wherever the folder was unzipped or moved to. (A Windows shortcut there kept the full path of the PC the
// download was made on, so on any other PC it did not open the app, 29 November 2026.)
// The release kit builds it with the .NET Framework's own compiler, which every Windows 10 and 11 has (C# 5):
//   csc /target:winexe /win32icon:electron\icon.ico /reference:System.Windows.Forms.dll electron\launcher.cs
using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Windows.Forms;

[assembly: AssemblyTitle("Arabic Church Assistant")]
[assembly: AssemblyProduct("Arabic Church Assistant")]
[assembly: AssemblyDescription("Starts Arabic Church Assistant (bin\\Arabic Church Assistant.exe)")]

static class Launcher {
  const string Name = "Arabic Church Assistant";

  [STAThread]
  static int Main(string[] args) {
    string dir = AppDomain.CurrentDomain.BaseDirectory;
    string exe = Path.Combine(dir, "bin", Name + ".exe");
    if (!File.Exists(exe)) {
      // (opened from inside the zip, before it was unzipped: Windows took this program out on its own)
      MessageBox.Show("This folder has no bin\\" + Name + ".exe.\n\nExtract the whole zip first (right-click it, Extract All), " +
        "then double-click " + Name + " in the folder it makes.", Name, MessageBoxButtons.OK, MessageBoxIcon.Information);
      return 1;
    }
    ProcessStartInfo p = new ProcessStartInfo(exe);
    p.UseShellExecute = false;
    p.WorkingDirectory = dir;
    string a = "";
    foreach (string s in args) a += (a.Length > 0 ? " " : "") + "\"" + s.Replace("\"", "\\\"") + "\"";
    p.Arguments = a;
    try {
      Process.Start(p);
    } catch (Exception e) {
      MessageBox.Show(Name + " could not be started: " + e.Message, Name, MessageBoxButtons.OK, MessageBoxIcon.Warning);
      return 1;
    }
    return 0;
  }
}

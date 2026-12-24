# Picture of one rectangle of the desktop (our test display's screen), saved smaller.
param([int]$X = 3840, [int]$Y = 535, [int]$W = 1920, [int]$H = 1080, [string]$Out = "shot.png", [double]$Scale = 0.5)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Dpi { [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v); }
"@
[void][Dpi]::SetProcessDpiAwarenessContext([IntPtr](-4))
$bmp = New-Object System.Drawing.Bitmap $W, $H
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($X, $Y, 0, 0, (New-Object System.Drawing.Size $W, $H))
$g.Dispose()
$sw = [int]($W * $Scale); $sh = [int]($H * $Scale)
$small = New-Object System.Drawing.Bitmap $sw, $sh
$g2 = [System.Drawing.Graphics]::FromImage($small)
$g2.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$g2.DrawImage($bmp, 0, 0, $sw, $sh)
$g2.Dispose(); $bmp.Dispose()
$small.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png); $small.Dispose()
"saved $Out ${sw}x${sh}"

# M6: captura DPI-aware con CAPTUREBLT (incluye ventanas en capas y popups), reducida. m6_shot.ps1 <out.png> [-Scale 0.5] [-X -Y -W -H region fisica]
param([string]$Out, [double]$Scale = 0.5, [int]$X = 0, [int]$Y = 0, [int]$W = 0, [int]$H = 0)
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Gdi6 {
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr h);
 [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr h, IntPtr dc);
 [DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, int rop);
}
"@
[Gdi6]::SetProcessDPIAware() | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
if ($W -eq 0) { $W = $b.Width - $X; $H = $b.Height - $Y }
$bmp = New-Object System.Drawing.Bitmap $W, $H
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc(); $sdc = [Gdi6]::GetDC([IntPtr]::Zero)
[Gdi6]::BitBlt($hdc, 0, 0, $W, $H, $sdc, $X, $Y, 0x40CC0020) | Out-Null
[Gdi6]::ReleaseDC([IntPtr]::Zero, $sdc) | Out-Null; $g.ReleaseHdc($hdc); $g.Dispose()
$o = New-Object System.Drawing.Bitmap ([int]($W * $Scale)), ([int]($H * $Scale))
$g2 = [System.Drawing.Graphics]::FromImage($o); $g2.InterpolationMode = 'HighQualityBicubic'; $g2.DrawImage($bmp, 0, 0, $o.Width, $o.Height)
$o.Save($Out); "saved $($o.Width)x$($o.Height) $Out"

# SendInput mouse for the running Power BI Desktop (reference captures only; stays inside the Desktop window).
#   powershell -NoProfile -File oracle/mouse.ps1 move X Y | click X Y [right] | drag X0 Y0 X1 Y1 | wheel X Y DELTA | key "^c"
param([string]$Cmd, [int]$X, [int]$Y, [string]$A = "", [int]$B = 0)
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Dpi { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }
"@
[Dpi]::SetProcessDPIAware() | Out-Null   # DPI-aware: coordenadas/capturas FISICAS (1920x1080), no las virtualizadas 1536x864
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices;
public class MI {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, int d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
}
"@
$p = Get-Process PBIDesktop -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -notmatch "Visuals" } | Select-Object -First 1
if (-not $p) { "Power BI Desktop (report) not running"; exit 1 }
[MI]::ShowWindow($p.MainWindowHandle, 3) | Out-Null; [MI]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; Start-Sleep -Milliseconds 500
function Pt($x, $y) { [MI]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 70 }
function Down($r) { if ($r) { [MI]::mouse_event(8,0,0,0,[UIntPtr]::Zero) } else { [MI]::mouse_event(2,0,0,0,[UIntPtr]::Zero) } }
function Up($r) { if ($r) { [MI]::mouse_event(16,0,0,0,[UIntPtr]::Zero) } else { [MI]::mouse_event(4,0,0,0,[UIntPtr]::Zero) } }
switch ($Cmd) {
  "move" { Pt $X $Y }
  "click" { Pt $X $Y; $r = ($A -eq "right"); Down $r; Up $r }
  "drag" { Pt $X $Y; Down $false; $x1 = [int]$A; $y1 = $B; for ($i = 1; $i -le 12; $i++) { Pt ([int]($X + ($x1 - $X) * $i / 12)) ([int]($Y + ($y1 - $Y) * $i / 12)) }; Up $false }
  "wheel" { Pt $X $Y; [MI]::mouse_event(0x800,0,0,[int]$A,[UIntPtr]::Zero) }
  "key" { [System.Windows.Forms.SendKeys]::SendWait($A) }
}

# M3: ayudante. Se ejecuta con: . .\oracle\m4_run.ps1
# Define U (UIA por nombre/subcadena), C (clic fisico), K (teclas), S (captura) y L (lista).
$script:o = 'D:\obi-build\m4\tmp'
function S($n, $sc = 0.5) { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m2_shot.ps1"))) "$script:o\$n.png" -Scale $sc }
function U([string]$like) { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m1_uia.ps1"))) -Like $like }
function L() { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m1_uia.ps1"))) -List }
function C([int]$x, [int]$y, [string]$k) { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m1_click.ps1"))) -X $x -Y $y -Keys $k }
function UL([switch]$fg) { if ($fg) { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m2_uia.ps1"))) -List -Fg } else { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m2_uia.ps1"))) -List } }
function UI([string]$like, [int]$pick = 1, [switch]$fg) { if ($fg) { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m2_uia.ps1"))) -Like $like -Pick $pick -Fg } else { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m2_uia.ps1"))) -Like $like -Pick $pick } }
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class M2F { [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h); [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h,int c); }' -EA SilentlyContinue
# F: trae Desktop (ventana principal) al primer plano sin cambiar su tamano si ya esta maximizada
function F() { $p = Get-Process PBIDesktop -EA SilentlyContinue | ? { $_.MainWindowHandle -ne 0 } | select -First 1; if ($p) { if ([M2F]::IsIconic($p.MainWindowHandle)) { [M2F]::ShowWindow($p.MainWindowHandle, 9) | Out-Null }; [M2F]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; Start-Sleep -Milliseconds 400 } }
function C([int]$x, [int]$y, [string]$k) { F; & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m1_click.ps1"))) -X $x -Y $y -Keys $k }
# PD: lista los controles del panel derecho (x entre 1470 y 1710 fisicos) en orden vertical; PX expande secciones por nombre exacto.
function PD([int]$x0 = 1470, [int]$x1 = 1715) { UL | % { $p = $_ -split '\|'; if ($p.Count -ge 3 -and $p[2] -match '^(-?\d+),(\d+),(\d+)x(\d+)$') { [pscustomobject]@{T=$p[0];N=$p[1];X=[int]$matches[1];Y=[int]$matches[2]} } } | ? { $_.X -ge $x0 -and $_.X -le $x1 -and $_.Y -gt 160 -and $_.Y -lt 1050 -and $_.T -notin 'Group','Pane','Custom' } | sort Y,X | % { "$($_.Y)|$($_.T)|$($_.N)" } }
# PR: controles VISIBLES dentro de un rectangulo fisico (x0,y0,x1,y1); por defecto el panel derecho de formato.
function PR([int[]]$r = @(1465, 170, 1722, 1040)) { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m2_uia.ps1"))) -List -Rect $r }
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class M2W { [DllImport("user32.dll")] public static extern void mouse_event(uint f,uint x,uint y,uint d,UIntPtr e); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y); [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }' -EA SilentlyContinue
[M2W]::SetProcessDPIAware() | Out-Null
function W([int]$x, [int]$y, [int]$d) { F; [M2W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 200; [M2W]::mouse_event(0x800, 0, 0, [BitConverter]::ToUInt32([BitConverter]::GetBytes([int]$d),0), [UIntPtr]::Zero); Start-Sleep -Milliseconds 400 }
# SCAN: recorre el panel de formato desplazandolo y devuelve controles unicos Tipo|Nombre (filtra ruido de otras vistas)
function SCAN([int]$steps = 8, [int[]]$r = @(1465, 170, 1722, 1040)) {
  $seen = @{}; $out = @()
  for ($i = 0; $i -le $steps; $i++) {
    PR $r | % { $p = $_ -split '\|'; if ($p.Count -ge 3 -and $p[0] -in 'Text','Button','CheckBox','Spinner','Menu','ComboBox','Slider','Edit','RadioButton','ListItem','MenuItem','Hyperlink' -and $p[1] -notmatch '^(DataSourceConnection|Grande|Modelo sem|Culturas|Tablas|Toggle|\?)' -and -not $seen["$($p[0])|$($p[1])"]) { $seen["$($p[0])|$($p[1])"] = 1; $out += "$($p[0])|$($p[1])" } }
    W 1580 700 -360
  }
  $out
}
# SH: capturas del panel derecho desplazandolo. SH <prefijo> <n>  (guarda <prefijo>1..n en tmp)
function SH([string]$pre, [int]$n = 4, [int]$step = -600) {
  W 1580 700 3000
  for ($i = 1; $i -le $n; $i++) { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m2_shot.ps1"))) "$script:o\$pre$i.png" -Scale 0.75 -X 1465 -Y 300 -W 260 -H 750 | Out-Null; W 1580 700 $step }
}
Add-Type -AssemblyName System.Windows.Forms -EA SilentlyContinue
# T: escribe texto escapando los caracteres especiales de SendKeys
function T([string]$s) { $e = [regex]::Replace($s, '[\(\)\+\^%~\{\}]', { param($m) '{' + $m.Value + '}' }); [System.Windows.Forms.SendKeys]::SendWait($e) }
function K([string]$k) { [System.Windows.Forms.SendKeys]::SendWait($k) }


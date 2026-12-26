# M6: ayudante para medir el cuadro Opciones (sin arbol UIA: se lee por captura). Uso:
#   . .\oracle\m6_h.ps1
# P <nombre> <x> <y> [<rueda>] : (opcional clic seguro en x,y fisicos) + (opcional rueda sobre el contenido) + captura de la ventana Opciones en D:\obi-build\m6\<nombre>.png
$env:TEMP = 'D:\obi-build\m6\tmp'; $env:TMP = $env:TEMP
$rp = "$PSScriptRoot\"
. "$PSScriptRoot\m4_run.ps1" | Out-Null
. "$PSScriptRoot\m4_safe.ps1"
. "$PSScriptRoot\m4_fast.ps1"
$script:shot = Get-Content -Raw ($rp + 'm6_shot.ps1')
function SH6([string]$n, [double]$sc = 0.8, [int]$x = 334, [int]$y = 9, [int]$w = 1252, [int]$h = 1002) { & ([scriptblock]::Create($script:shot)) "D:\obi-build\m6\$n.png" -Scale $sc -X $x -Y $y -W $w -H $h | Out-Null }
function P([string]$n, [int]$x = -1, [int]$y = -1, [int]$wheel = 0, [double]$sc = 0.8) {
  if ($x -ge 0) { $r = Go $x $y ''; if ($r -ne 'ok') { "ABORTA clic $n"; return } }
  if ($wheel -ne 0) { Start-Sleep -Milliseconds 300; if (-not (FG)) { "ABORTA rueda $n"; return }; [M2W]::SetCursorPos(1000, 600) | Out-Null; Start-Sleep -Milliseconds 150; [M2W]::mouse_event(0x800, 0, 0, [BitConverter]::ToUInt32([BitConverter]::GetBytes([int]$wheel), 0), [UIntPtr]::Zero) }
  Start-Sleep -Milliseconds 500
  if (-not (FG)) { 'AVISO: Desktop perdio el primer plano antes de la captura' }
  SH6 $n $sc
  "ok $n"
}

# --- Ventana concreta (cuando PBIDesktop tiene varias: informe principal y Editor de Power Query) ---
Add-Type -AssemblyName UIAutomationClient -EA SilentlyContinue
function HW([string]$like) { $ids = @((Get-Process PBIDesktop -EA SilentlyContinue).Id); foreach ($w in [System.Windows.Automation.AutomationElement]::RootElement.FindAll('Children', [System.Windows.Automation.Condition]::TrueCondition)) { if (($ids -contains $w.Current.ProcessId) -and $w.Current.Name -like $like) { return [IntPtr]$w.Current.NativeWindowHandle } }; return [IntPtr]::Zero }
function FGW([IntPtr]$h) { if ($h -eq [IntPtr]::Zero) { return $false }; if ([M4F]::GetForegroundWindow() -eq $h) { return $true }; for ($i = 0; $i -lt 4; $i++) { [M4F]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [M2F]::SetForegroundWindow($h) | Out-Null; [M4F]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 400; if ([M4F]::GetForegroundWindow() -eq $h) { return $true } }; return $false }
# GoW: clic (x,y fisicos; x<0 = sin clic) y teclas, solo si la ventana h esta en primer plano.
function GoW([IntPtr]$h, [int]$x, [int]$y, [string]$keys) { for ($i = 0; $i -lt 6; $i++) { FGW $h | Out-Null; if ([M4F]::GetForegroundWindow() -eq $h) { if ($x -ge 0) { [M4C]::SetCursorPos($x, $y) | Out-Null; [M4C]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [M4C]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }; if ($keys -ne '') { if ([M4F]::GetForegroundWindow() -ne $h) { continue }; [System.Windows.Forms.SendKeys]::SendWait($keys) }; return 'ok' } }; 'ABORTA' }

# --- Editor de Power Query: ejecutar una consulta M escrita en el Editor avanzado (script de una sola linea) ---
function Esc6([string]$s) { [regex]::Replace($s, '[\(\)\+\^%~\{\}\[\]]', { param($m) '{' + $m.Value + '}' }) }
$script:uiaScript = Get-Content -Raw ($rp + 'm6_uia.ps1')
function UIX([string]$win, [string]$inv, [string]$type) { & ([scriptblock]::Create($script:uiaScript)) -Win $win -Invoke $inv -Type $type }
function UIL([string]$win) { & ([scriptblock]::Create($script:uiaScript)) -Win $win }
# RunQ: sustituye el contenido del Editor avanzado por $m (una linea) y acepta; devuelve la salida de la rejilla y el estado.
function RunQ([string]$m, [int]$wait = 6) {
  $pq = HW 'Editor de Power Query*'
  UIX 'Editor de Power Query' 'Editor avanzado' 'Button' | Out-Null; Start-Sleep -Milliseconds 1800
  GoW $pq 900 520 '' | Out-Null
  GoW $pq -1 -1 ('^a' + (Esc6 $m)) | Out-Null; Start-Sleep -Milliseconds 700
  UIX 'Editor de Power Query' 'Aceptar' 'Button' | Out-Null; Start-Sleep -Seconds $wait
  UIL 'Editor de Power Query' | ? { ($_ -match '^DataItem\|.*\|488,\d+,\d+x26') -or ($_ -match '^Text\|(La evaluaci|Error|Se ha|DataSource|DataFormat|Expression)') -or ($_ -match '^Text\|.*(rror|Traceback|ADO)') }
}


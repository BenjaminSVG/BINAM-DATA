# DQ T0: rellena el cuadro "Base de datos de SQL Server" de Obtener datos contra el servidor falso 127.0.0.1:14330 y pulsa Siguiente.
#   Requiere dq_env.ps1 cargado y el cuadro abierto sin rellenar. Uso: DQConnect 'dq'|'import' [-NoNext]
# Coordenadas fisicas medidas con el cuadro a 1920x1080 (ver notes/49-medicion-directquery.md).
function DQConnect([string]$mode = 'dq', [string]$Db = 'bd', [switch]$NoNext) {
  $t = 'Obtener datos'
  GoT $t 742 268 '127.0.0.1:14330' | Out-Null; GoT $t 742 330 $Db | Out-Null
  if ($mode -eq 'dq') { GoT $t 532 422 '' | Out-Null }
  GoT $t 742 643 '' | Out-Null; Start-Sleep -Milliseconds 700; GoT $t 742 708 '' | Out-Null; Start-Sleep -Milliseconds 700
  if ((GoT $t -1 -1 '') -eq 'ok') { [M2W]::SetCursorPos(1100, 700) | Out-Null; Start-Sleep -Milliseconds 200; [M2W]::mouse_event(0x800, 0, 0, [BitConverter]::ToUInt32([BitConverter]::GetBytes([int]-600), 0), [UIntPtr]::Zero) }
  Start-Sleep -Milliseconds 800
  GoT $t 742 650 'dq' | Out-Null; GoT $t 742 712 'dq' | Out-Null; GoT $t 533 835 '' | Out-Null; Start-Sleep -Milliseconds 400
  if (-not $NoNext) { GoT $t 1648 910 '' | Out-Null }
}

# M1: abre un archivo en una instancia propia de Desktop (PID en D:\obi-build\m1\mypid.txt) y captura la pantalla.
#   powershell -NoProfile -File oracle/m1_open.ps1 <archivo> <captura.png> [-Wait 45]
# Solo para COPIAS temporales (D:\obi-build\m1\tmp). Nunca guardar.
param([string]$File, [string]$Shot, [int]$Wait = 45)
$pf = 'D:\obi-build\m1\mypid.txt'
if (Test-Path $pf) { $old = [int](Get-Content $pf); $p = Get-Process -Id $old -EA SilentlyContinue; if ($p -and $p.Path -like '*pbidesktop.exe') { Stop-Process -Id $old -Force; Start-Sleep 2 } }
$b = @((Get-Process PBIDesktop -EA SilentlyContinue).Id)
Start-Process $File
Start-Sleep 5
$n = (Get-Process PBIDesktop -EA SilentlyContinue | ? { $b -notcontains $_.Id }).Id
"mine: $n"; $n | Out-File $pf
& "$PSScriptRoot\shot.ps1" $Shot -Wait $Wait

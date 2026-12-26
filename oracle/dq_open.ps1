# DQ T0: abre Desktop (instancia propia, PID en D:\obi-build\dqt0\mypid.txt) con un .pbip, TEMP en D:.
#   & ([scriptblock]::Create((Get-Content -Raw oracle\dq_open.ps1))) 'D:\obi-build\dqt0\proj\dq1\dq1.pbip'
# Solo proyectos en D:\obi-build\dqt0. Nunca sobre archivos del usuario.
param([string]$File = 'D:\obi-build\dqt0\proj\dq1\dq1.pbip')
$env:TEMP = 'D:\obi-build\dqt0\tmp'; $env:TMP = $env:TEMP
$exe = 'C:\Program Files\WindowsApps\Microsoft.MicrosoftPowerBIDesktop_2.160.1151.0_x64__8wekyb3d8bbwe\bin\pbidesktop.exe'
$b = @((Get-Process PBIDesktop -EA SilentlyContinue).Id)
if ($File -eq '') { Start-Process $exe } else { Start-Process $exe -ArgumentList ('"' + $File + '"') }
Start-Sleep 15
$n = (Get-Process PBIDesktop -EA SilentlyContinue | ? { $b -notcontains $_.Id }).Id
"mine: $n"; $n | Out-File 'D:\obi-build\dqt0\mypid.txt'

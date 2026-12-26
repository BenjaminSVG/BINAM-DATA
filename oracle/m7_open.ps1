# M7: abre Desktop (instancia propia, PID en D:\obi-build\m7\mypid.txt) con un .pbip, con PYTHONPATH al venv de D: (M6) y TEMP en D:.
#   & ([scriptblock]::Create((Get-Content -Raw oracle\m7_open.ps1))) 'D:\obi-build\m7\Base\base.pbip'
# Solo proyectos en D:\obi-build\m7. Nunca sobre archivos del usuario.
param([string]$File = 'D:\obi-build\m7\Base\base.pbip')
$env:TEMP = 'D:\obi-build\m7\tmp'; $env:TMP = $env:TEMP
$env:PYTHONPATH = 'D:\obi-build\m6\venv\Lib\site-packages'
$exe = 'C:\Program Files\WindowsApps\Microsoft.MicrosoftPowerBIDesktop_2.160.1151.0_x64__8wekyb3d8bbwe\bin\pbidesktop.exe'
$b = @((Get-Process PBIDesktop -EA SilentlyContinue).Id)
Start-Process $exe -ArgumentList ('"' + $File + '"')
Start-Sleep 15
$n = (Get-Process PBIDesktop -EA SilentlyContinue | ? { $b -notcontains $_.Id }).Id
"mine: $n"; $n | Out-File 'D:\obi-build\m7\mypid.txt'

# M3: abre Desktop (instancia propia, PID en D:\obi-build\m4\mypid.txt) con un .pbids/.pbix/.pbip COPIA temporal.
#   powershell -NoProfile -File oracle/m4_open.ps1 <archivo>
# Solo copias en D:\obi-build\m4\tmp. Nunca guardar.
param([string]$File)
$pf = 'D:\obi-build\m4\mypid.txt'
$exe = 'C:\Program Files\WindowsApps\Microsoft.MicrosoftPowerBIDesktop_2.160.1151.0_x64__8wekyb3d8bbwe\bin\pbidesktop.exe'
$b = @((Get-Process PBIDesktop -EA SilentlyContinue).Id)
Start-Process $exe -ArgumentList ('"' + $File + '"')
Start-Sleep 8
$n = (Get-Process PBIDesktop -EA SilentlyContinue | ? { $b -notcontains $_.Id }).Id
"mine: $n"; $n | Out-File $pf

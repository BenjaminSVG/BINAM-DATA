# M7: ayudante de medicion (carga m6_h con TEMP en D:\obi-build\m7\tmp). Uso: . .\oracle\m7_env.ps1
. "$PSScriptRoot\m6_h.ps1"
$env:TEMP = 'D:\obi-build\m7\tmp'; $env:TMP = $env:TEMP
function SH7([string]$n, [double]$sc = 0.6) { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m6_shot.ps1"))) "D:\obi-build\m7\$n.png" -Scale $sc -X 0 -Y 0 -W 1920 -H 1080 | Out-Null; "ok $n" }

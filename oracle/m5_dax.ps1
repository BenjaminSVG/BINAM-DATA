# M5: consultas DAX contra el AS local de Desktop (sin tocar la GUI). Uso (sin -File):
#   & .\oracle\m5_dax.ps1 <puerto> <catalogo> <consultas.txt> <salida.jsonl>
# consultas.txt: una consulta por linea (usa \n literal para saltos). Salida: una linea JSON por consulta (cols, types, rows, n | err).
param([string]$Port, [string]$Catalog, [string]$In, [string]$Out)
$env:TEMP = 'D:\obi-build\m5\tmp\env'; $env:TMP = $env:TEMP
$dll = "$PSScriptRoot\probecols\out\probecols.dll"
$q = @(Get-Content -Encoding UTF8 $In | ? { $_.Trim() -and -not $_.StartsWith('#') } | % { ($_ -replace '\n', "`n") -replace '"', '\"' })
$env:DOTNET_ROLL_FORWARD = "Major"; & dotnet $dll $Port $Catalog @q | Set-Content -Encoding UTF8 $Out
"{0} consultas" -f $q.Count

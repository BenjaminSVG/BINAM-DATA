# M6 (copia de m5_m.ps1 con TEMP en m6): evalua expresiones M con el motor real de Desktop (Microsoft.Data.Mashup, copia 2.160 en D:\obi-build\m5\pbi_bin).
#   & ([scriptblock]::Create((Get-Content -Raw oracle\m5_m.ps1))) <exprs.txt> <salida.txt>
# Una expresion por linea. Salida: "expr" TAB resultado (json | ERR reason|message|detail | NOJSON|mensaje). Solo expresiones sin efectos.
param([string]$In, [string]$Out, [string]$Bin = 'D:\obi-build\m5\pbi_bin')
$env:TEMP = 'D:\obi-build\m6\tmp\env'; $env:TMP = $env:TEMP
Add-Type -Path "$Bin\Microsoft.Data.Mashup.dll"
$exprs = @(Get-Content -Encoding UTF8 $In | ? { $_.Trim() -and -not $_.StartsWith('#') })
$res = @()
# D(v): descripcion textual recursiva de cualquier valor (records, listas, tablas, funciones, tipos) para valores no serializables a JSON
$dfn = 'shared D = (v) => if v is null then "null" else if v is record then "[" & Text.Combine(List.Transform(Record.FieldNames(v), (n) => n & "=" & (try @D(Record.Field(v, n)) otherwise "<error:" & (try Record.Field(v, n))[Error][Message] & ">")), ", ") & "]" else if v is list then "{" & Text.Combine(List.Transform(v, (x) => @D(x)), ", ") & "}" else if v is table then "#table(" & @D(Table.ColumnNames(v)) & ", " & @D(Table.ToRows(v)) & ")" else if v is text then """" & v & """" else if v is number or v is logical then Text.From(v) else if v is function then "<function>" else if v is type then "<type>" else if v is binary then "<binary>" else "<other:" & Text.From(Value.Type(v)) & ">";' + "`n"
foreach ($e in $exprs) {
  $sec = "section Section1;`n" + $dfn + "shared Q0 = let r = try ($e), dj = if r[HasError] then (try Json.FromValue(r[Error][Detail])) else null, j = if r[HasError] then [e = 1, reason = r[Error][Reason], message = r[Error][Message], detail = if dj[HasError] then ""<detail no serializable>"" else r[Error][Detail]] else [v = r[Value]], t = try Text.FromBinary(Json.FromValue(j), TextEncoding.Utf8) in if t[HasError] then (if r[HasError] then ""ERRNOJSON|"" & r[Error][Reason] & ""|"" & r[Error][Message] else ""VALUENOJSON|"" & t[Error][Message]) else t[Value];`n"
  $cs = New-Object Microsoft.Data.Mashup.MashupConnectionStringBuilder
  $cs.Mashup = $sec
  $dict = New-Object "System.Collections.Generic.Dictionary[Microsoft.Data.Mashup.DataSource,Microsoft.Data.Mashup.DataSourceSetting]"
  $cs.DataSourceSettings = [Microsoft.Data.Mashup.DataSourceSettings]::Create($dict)
  $c = New-Object Microsoft.Data.Mashup.MashupConnection($cs.ConnectionString)
  try { $c.Open() } catch { $res += "$e`tSYNTAX " + (($_.Exception.Message -split "`n")[0]); continue }
  try { $cmd = New-Object Microsoft.Data.Mashup.MashupCommand("select * from [Q0]", $c); $r = $cmd.ExecuteReader(); [void]$r.Read(); $res += "$e`t" + $r[0]; $r.Close() } catch { $res += "$e`tPROBE.ERR " + (($_.Exception.Message -split "`n")[0]) }
  try { $c.Close() } catch {}
}
$res | Set-Content -Encoding UTF8 $Out
"{0} expressions" -f $res.Count


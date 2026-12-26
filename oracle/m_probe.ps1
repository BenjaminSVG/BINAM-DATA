# Evaluate M expressions with the real engine of Power BI Desktop (public Microsoft.Data.Mashup API) and write typed JSON results.
#   powershell -ExecutionPolicy Bypass -File oracle/m_probe.ps1 <exprs.json: ["expr",...]> <out.json> [bin dir]
# Each result is {expr, json:'{"v":...}'} or {expr, error, message}. A syntax error anywhere breaks a whole section, so failing batches are bisected.
param([string]$In, [string]$Out, [string]$Bin = 'C:\Program Files\Microsoft Power BI Desktop\bin')
# Store build: the container cannot be launched from WindowsApps; copy bin\*.dll/exe/config (+Cdm, ContainerPrivate, cartridges, AnalysisServices) to C:\w\out\pbi_bin
if (-not (Test-Path "$Bin\Microsoft.Data.Mashup.dll") -and (Test-Path 'C:\w\out\pbi_bin\Microsoft.Data.Mashup.dll')) { $Bin = 'C:\w\out\pbi_bin' }
Add-Type -Path "$Bin\Microsoft.Data.Mashup.dll"
$exprs = @(ConvertFrom-Json (Get-Content -Raw -Encoding UTF8 $In) | ForEach-Object { $_ })

function Probe([string[]]$batch) {
  $sec = "section Section1;`n"
  for ($i = 0; $i -lt $batch.Count; $i++) {
    $sec += "shared Q$i = let r = try ($($batch[$i])) in Text.FromBinary(Json.FromValue(if r[HasError] then [e = 1, reason = r[Error][Reason], message = r[Error][Message]] else [v = r[Value]]), TextEncoding.Utf8);`n"
  }
  $cs = New-Object Microsoft.Data.Mashup.MashupConnectionStringBuilder
  $cs.Mashup = $sec
  # anonymous credentials for local File/Folder/Web sources (needed by the connector cases, harmless otherwise)
  $dict = New-Object "System.Collections.Generic.Dictionary[Microsoft.Data.Mashup.DataSource,Microsoft.Data.Mashup.DataSourceSetting]"
  foreach ($k in "File", "Folder", "Web") { $s = if ($k -eq "Web") { [Microsoft.Data.Mashup.DataSourceSetting]::CreateAnonymousCredential() } else { [Microsoft.Data.Mashup.DataSourceSetting]::CreateWindowsCredential() }; $dict.Add([Microsoft.Data.Mashup.DataSource]::DefaultForKind($k), $s) }
  # ODBC sources: PROBE_ODBC = connection-string paths separated by newlines (normalised as the engine reports them in "Source at ...") get an implicit credential
  foreach ($op in @(($env:PROBE_ODBC -split "`n") | Where-Object { $_.Trim() })) { $dict.Add((New-Object Microsoft.Data.Mashup.DataSource("Odbc", $op.Trim())), [Microsoft.Data.Mashup.DataSourceSetting]::CreateWindowsCredential()) }
  $cs.DataSourceSettings = [Microsoft.Data.Mashup.DataSourceSettings]::Create($dict)
  $c = New-Object Microsoft.Data.Mashup.MashupConnection($cs.ConnectionString)
  try { $c.Open() } catch {
    if ($batch.Count -eq 1) { return ,([pscustomobject][ordered]@{ expr = $batch[0]; error = 'Syntax.Error'; message = ($_.Exception.Message -split "`n")[0] }) }
    $h = [int]($batch.Count / 2)
    return @((Probe $batch[0..($h - 1)]) + (Probe $batch[$h..($batch.Count - 1)]))
  }
  $res = @()
  for ($i = 0; $i -lt $batch.Count; $i++) {
    $item = [ordered]@{ expr = $batch[$i] }
    try {
      $cmd = New-Object Microsoft.Data.Mashup.MashupCommand("select * from [Q$i]", $c)
      $r = $cmd.ExecuteReader(); [void]$r.Read(); $j = $r[0]; $r.Close()
      $o = $j | ConvertFrom-Json
      if ($o.PSObject.Properties.Name -contains 'e') { $item.error = $o.reason; $item.message = $o.message } else { $item.json = $j }
    } catch { $item.error = 'Probe.Error'; $item.message = ($_.Exception.Message -split "`n")[0] }
    $res += [pscustomobject]$item
  }
  try { $c.Close() } catch {}
  # a crashed container leaves "connection isn't open" on the rest of the batch: re-probe those in halves
  $dead = @($res | Where-Object { $_.error -eq 'Probe.Error' -and $_.message -like "*connection isn't open*" })
  if ($dead.Count -gt 0 -and $batch.Count -gt 1) {
    $ok = @($res | Where-Object { -not ($_.error -eq 'Probe.Error' -and $_.message -like "*connection isn't open*") })
    $redo = [string[]]@($dead | ForEach-Object { $_.expr })
    if ($redo.Count -eq 1) { $redo = $redo + @() }
    $h = [int]($redo.Count / 2); if ($h -lt 1) { $h = 1 }
    $more = @(Probe $redo[0..($h - 1)])
    if ($redo.Count -gt $h) { $more += @(Probe $redo[$h..($redo.Count - 1)]) }
    return @($ok + $more)
  }
  return $res
}

$all = @()
for ($s = 0; $s -lt $exprs.Count; $s += 60) {
  $e = [Math]::Min($s + 59, $exprs.Count - 1)
  $all += @(Probe ([string[]]$exprs[$s..$e]))
}
ConvertTo-Json -InputObject $all -Depth 10 | Set-Content -Encoding UTF8 $Out
"{0} expressions" -f $all.Count

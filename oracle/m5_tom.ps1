# M5: crea en el modelo EN MEMORIA de la copia abierta en Desktop los objetos que piden las INFO.* de notes/38 (nivel de compatibilidad,
# funcion definida por el usuario, calendario con grupos/referencias, artefactos excluidos). No guarda nada. Uso (sin -File):
#   & ([scriptblock]::Create((Get-Content -Raw oracle\m5_tom.ps1))) <puerto> <catalogo> [paso]
# paso: compat | udf | cal | excl | all
param([string]$Port, [string]$Catalog, [string]$Step = 'all', [string]$Level = '1702')
$env:TEMP = 'D:\obi-build\m5\tmp\env'; $env:TMP = $env:TEMP
$b = 'D:\obi-build\m5\pbi_bin'
[Reflection.Assembly]::LoadFrom("$b\Microsoft.PowerBI.Amo.Core.dll") | Out-Null
[Reflection.Assembly]::LoadFrom("$b\Microsoft.PowerBI.Tabular.Json.dll") | Out-Null
[Reflection.Assembly]::LoadFrom("$b\Microsoft.PowerBI.Tabular.dll") | Out-Null
$NS = 'Microsoft.AnalysisServices.Tabular.'
$srv = New-Object ($NS + 'Server'); $srv.Connect("Data Source=localhost:$Port")
$db = $srv.Databases.GetByName($Catalog); $m = $db.Model
function Try-Do([string]$n, [scriptblock]$s) { try { & $s; "OK  $n" } catch { "ERR $n :: " + (($_.Exception.Message -split "`n")[0]) + ' || ' + $(if ($_.Exception.InnerException) { $_.Exception.InnerException.Message.Split("`n")[0] }) } }
"compat actual: $($db.CompatibilityLevel)"
if ($Step -in 'compat', 'all') {
  
  Try-Do "compat $Level" { $db.CompatibilityLevel = [int]$Level; $db.Update([Microsoft.AnalysisServices.UpdateOptions]::ExpandFull) }
  $db.Refresh(); "compat tras: $($db.CompatibilityLevel)"
}
if ($Step -in 'udf', 'all') {
  Try-Do 'udf F3Constant' { $f = New-Object ($NS + 'Function'); $f.Name = 'F3Constant'; $f.Expression = '() => 7'; $m.Functions.Add($f); $db.Model.SaveChanges() | Out-Null }
}
if ($Step -in 'cal', 'all') {
  Try-Do 'calendar' {
    $t = $m.Tables.Find('Calendario')
    $c = New-Object ($NS + 'Calendar'); $c.Name = 'CalM5'
    $a = New-Object ($NS + 'TimeUnitColumnAssociation') -ArgumentList ([Microsoft.AnalysisServices.Tabular.TimeUnit]::Date); $a.PrimaryColumn = $t.Columns.Find('Fecha')
    $c.CalendarColumnGroups.Add($a)
    $a2 = New-Object ($NS + 'TimeUnitColumnAssociation') -ArgumentList ([Microsoft.AnalysisServices.Tabular.TimeUnit]::Year); $a2.PrimaryColumn = $t.Columns.Find('AÃ±o'); $a2.AssociatedColumns.Add($t.Columns.Find('AÃ±oMes'))
    $c.CalendarColumnGroups.Add($a2)
    $g = New-Object ($NS + 'TimeRelatedColumnGroup'); $g.Columns.Add($t.Columns.Find('MesNumero')); $c.CalendarColumnGroups.Add($g)
    $t.Calendars.Add($c); $m.SaveChanges() | Out-Null
  }
}
if ($Step -in 'excl', 'all') {
  Try-Do 'excluded Model/Table' { $e = New-Object ($NS + 'ExcludedArtifact'); $e.ArtifactType = [Microsoft.AnalysisServices.Tabular.ObjectType]::Table; $e.Reference = 'Clientes'; $m.ExcludedArtifacts.Add($e); $m.SaveChanges() | Out-Null }
  foreach ($ty in 'Column', 'Measure', 'Hierarchy', 'Expression') {
    $db.Model.UndoLocalChanges(); 
    Try-Do "excluded Model/$ty" { $e = New-Object ($NS + 'ExcludedArtifact'); $e.ArtifactType = [Microsoft.AnalysisServices.Tabular.ObjectType]::$ty; $e.Reference = 'x'; $m.ExcludedArtifacts.Add($e); $m.SaveChanges() | Out-Null }
  }
}
$srv.Disconnect()


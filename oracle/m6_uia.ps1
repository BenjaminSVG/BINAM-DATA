# M6: UIA de UNA ventana de PBIDesktop (por titulo) con estado (Toggle/Value/Seleccion/Enabled). Solo lectura.
#   & ([scriptblock]::Create((Get-Content -Raw oracle\m6_uia.ps1))) -Win Opciones [-Invoke <nombre> -Type Button|TabItem|ListItem|...] [-Pick n]
param([string]$Win = 'Opciones', [string]$Invoke, [string]$Type, [int]$Pick = 1, [switch]$Raw)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$ae = [System.Windows.Automation.AutomationElement]
$ids = @((Get-Process PBIDesktop -EA SilentlyContinue).Id)
$root = $null
foreach ($w in $ae::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)) { if (($ids -contains $w.Current.ProcessId) -and $w.Current.Name -eq $Win) { $root = $w; break } }
if (-not $root) { foreach ($w in $ae::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)) { if ($ids -contains $w.Current.ProcessId) { $c = New-Object System.Windows.Automation.PropertyCondition($ae::NameProperty, $Win); $f = $w.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $c); if ($f -and $f.Current.ControlType.ProgrammaticName -eq 'ControlType.Window') { $root = $f; break } } } }
if (-not $root) { "ventana no encontrada: $Win"; return }
$all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
$rows = @()
foreach ($e in $all) {
  $n = ($e.Current.Name -replace [char]0xA0, ' ')
  $t = $e.Current.ControlType.ProgrammaticName.Replace('ControlType.', '')
  $st = ''
  try { $p = $e.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern); $st += ' toggle=' + $p.Current.ToggleState } catch {}
  try { $p = $e.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern); $st += ' value=[' + $p.Current.Value + ']' } catch {}
  try { $p = $e.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern); $st += ' sel=' + $p.Current.IsSelected } catch {}
  try { $p = $e.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern); $st += ' exp=' + $p.Current.ExpandCollapseState } catch {}
  if (-not $e.Current.IsEnabled) { $st += ' DISABLED' }
  $b = $e.Current.BoundingRectangle
  $rc = if ([double]::IsInfinity($b.X)) { '-' } else { "$([int]$b.X),$([int]$b.Y),$([int]$b.Width)x$([int]$b.Height)" }
  if ($n -or $st) { $rows += [pscustomobject]@{ T = $t; N = $n; S = $st; R = $rc; E = $e; Off = $e.Current.IsOffscreen } }
}
if ($Invoke) {
  $m = @($rows | ? { $_.N -like "*$Invoke*" -and (-not $Type -or $_.T -eq $Type) })
  if ($m.Count -lt $Pick) { "not found: $Invoke"; return }
  $el = $m[$Pick - 1].E
  try { $el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); "invoked: " + $m[$Pick - 1].N } catch { try { $el.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); "selected: " + $m[$Pick - 1].N } catch { try { $el.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle(); "TOGGLED: " + $m[$Pick - 1].N } catch { "no pattern: " + $m[$Pick - 1].N } } }
  return
}
$rows | % { "$($_.T)|$($_.N)|$($_.R)$($_.S)" } | Select-Object -Unique

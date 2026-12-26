# M1: lista/acciona controles de MI instancia de Desktop (PID de D:\obi-build\m1\mypid.txt, o el primer PBIDesktop).
#   m1_uia.ps1 -List | -Name "<texto exacto>" | -Like "<subcadena>"   (Like: primer control cuyo nombre contiene el texto; espacios duros = espacios)
param([string]$Name, [string]$Like, [switch]$List)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$p = Get-Process PBIDesktop -ErrorAction SilentlyContinue | ? { $_.MainWindowHandle -ne 0 } | select -First 1
if (-not $p) { "Desktop no esta abierto"; return }
$root = [System.Windows.Automation.AutomationElement]::FromHandle($p.MainWindowHandle)
"title: " + $p.MainWindowTitle + " responding=" + $p.Responding
$all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
if ($List) { $o = foreach ($e in $all) { $n = $e.Current.Name; if ($n) { "$($e.Current.ControlType.ProgrammaticName.Replace('ControlType.',''))|$n" } }; $o | Select-Object -Unique | Select-Object -First 400; return }
$el = $null
foreach ($e in $all) { $n = ($e.Current.Name -replace [char]0xA0, ' '); if (($Name -and $n -eq $Name) -or ($Like -and $n -like "*$Like*")) { $el = $e; break } }
if (-not $el) { "not found: $Name$Like"; return }
try { $el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); "invoked: " + $el.Current.Name } catch { try { $el.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); "selected: " + $el.Current.Name } catch { "no pattern" } }

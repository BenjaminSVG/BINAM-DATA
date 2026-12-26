# Click a control of the running Power BI Desktop by its UI Automation name (reference captures only).
#   powershell -NoProfile -File oracle/uia_click.ps1 "<control name>" [-List]
param([string]$Name, [switch]$List)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$p = Get-Process PBIDesktop -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $p) { "Power BI Desktop is not running"; exit 1 }
$root = [System.Windows.Automation.AutomationElement]::FromHandle($p.MainWindowHandle)
if ($List) {
  $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
  $names = foreach ($e in $all) { $n = $e.Current.Name; if ($n) { "$($e.Current.ControlType.ProgrammaticName.Replace('ControlType.',''))|$n" } }
  $names | Select-Object -Unique | Select-Object -First 200
  exit 0
}
$cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty, $Name)
$el = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
if (-not $el) { "not found: $Name"; exit 2 }
try { $el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); "invoked $Name" }
catch { try { $el.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); "selected $Name" } catch { try { $el.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand(); "expanded $Name" } catch { "no pattern for $Name" } } }

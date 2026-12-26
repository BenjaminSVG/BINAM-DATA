# M2: UIA sobre TODAS las ventanas de nivel superior de PBIDesktop (cuadros de dialogo incluidos) y, si se pide, de la ventana en primer plano.
#   m2_uia.ps1 -List [-Fg] | -Like "<subcadena>" [-Fg] [-Pick n]
param([string]$Like, [switch]$List, [switch]$Fg, [int]$Pick = 1, [string]$Type, [int[]]$Rect)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @"
using System; using System.Runtime.InteropServices;
public class FgW { [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); }
"@
$ae = [System.Windows.Automation.AutomationElement]
if ($Fg) { $roots = @($ae::FromHandle([FgW]::GetForegroundWindow())) }
else {
  $ids = @((Get-Process PBIDesktop -EA SilentlyContinue).Id)
  $cond = New-Object System.Windows.Automation.PropertyCondition($ae::ControlTypeProperty, [System.Windows.Automation.ControlType]::Window)
  $roots = @(); foreach ($w in $ae::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)) { if ($ids -contains $w.Current.ProcessId) { $roots += $w } }
}
$res = @()
function Rc($r) { if ([double]::IsInfinity($r.X) -or [double]::IsInfinity($r.Width)) { "-" } else { "$([int]$r.X),$([int]$r.Y),$([int]$r.Width)x$([int]$r.Height)" } }
foreach ($r in $roots) {
  $all = $r.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
  foreach ($e in $all) { $n = ($e.Current.Name -replace [char]0xA0, ' '); if ($n) { if ($Rect) { $b = $e.Current.BoundingRectangle; if ($e.Current.IsOffscreen -or [double]::IsInfinity($b.X) -or $b.X -lt $Rect[0] -or $b.Y -lt $Rect[1] -or ($b.X + $b.Width) -gt $Rect[2] -or ($b.Y + $b.Height) -gt $Rect[3]) { continue } }; $res += [pscustomobject]@{T = $e.Current.ControlType.ProgrammaticName.Replace('ControlType.', ''); N = $n; E = $e; R = $e.Current.BoundingRectangle } } }
}
if ($List) { if ($Rect) { $res = $res | sort { $_.R.Y }, { $_.R.X } }; $res | % { "$($_.T)|$($_.N)|$(Rc $_.R)" } | Select-Object -Unique | Select-Object -First 500; return }
$m = @($res | ? { $_.N -like "*$Like*" -and (-not $Type -or $_.T -eq $Type) })
if ($m.Count -lt $Pick) { "not found: $Like"; return }
$el = $m[$Pick - 1].E
try { $el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); "invoked: " + $m[$Pick-1].N } catch { try { $el.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); "selected: " + $m[$Pick-1].N } catch { try { $el.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand(); "expanded" } catch { "no pattern: " + $m[$Pick-1].N } } }

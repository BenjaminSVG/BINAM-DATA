Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class M4F { [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n); [DllImport("user32.dll")] public static extern void keybd_event(byte a, byte b, uint f, UIntPtr e);}' -EA SilentlyContinue
function FG() { $p = Get-Process PBIDesktop -EA SilentlyContinue | ? { $_.MainWindowHandle -ne 0 } | select -First 1; if (-not $p) { return $false }
  if ([M4F]::GetForegroundWindow() -eq $p.MainWindowHandle) { return $true }; for ($i=0; $i -lt 4; $i++) { [M4F]::keybd_event(0x12,0,0,[UIntPtr]::Zero); [M2F]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; [M4F]::keybd_event(0x12,0,2,[UIntPtr]::Zero); Start-Sleep -Milliseconds 400
    if ([M4F]::GetForegroundWindow() -eq $p.MainWindowHandle) { return $true } }
  return $false }
# CS: clic seguro: solo si Desktop es la ventana en primer plano; si no, no hace nada.
function CS([int]$x, [int]$y, [string]$k) { if (-not (FG)) { 'ABORTA: Desktop no esta en primer plano'; return }; & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m1_click.ps1"))) -X $x -Y $y -Keys $k }
# KS: teclas seguras
function KS([string]$k) { if (-not (FG)) { 'ABORTA: Desktop no esta en primer plano'; return }; [System.Windows.Forms.SendKeys]::SendWait($k) }
function TS([string]$s) { if (-not (FG)) { 'ABORTA: Desktop no esta en primer plano'; return }; T $s }


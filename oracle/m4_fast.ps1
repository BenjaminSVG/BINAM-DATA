Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class M4C { [DllImport("user32.dll")] public static extern void mouse_event(uint f,uint x,uint y,uint d,UIntPtr e); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y); }' -EA SilentlyContinue
function IsFg() { $p = Get-Process PBIDesktop | ? { $_.MainWindowHandle -ne 0 } | select -First 1; [M4F]::GetForegroundWindow() -eq $p.MainWindowHandle }
function Go([int]$x,[int]$y,[string]$keys) { # Reintenta hasta que Desktop sea la ventana activa y actua de inmediato.
  for ($i=0;$i -lt 6;$i++) { FG | Out-Null; if (IsFg) { if ($x -ge 0) { [M4C]::SetCursorPos($x,$y)|Out-Null; [M4C]::mouse_event(2,0,0,0,[UIntPtr]::Zero); [M4C]::mouse_event(4,0,0,0,[UIntPtr]::Zero) }; if ($keys -ne '') { if (-not (IsFg)) { continue }; [System.Windows.Forms.SendKeys]::SendWait($keys) }; return 'ok' } }
  'ABORTA' }

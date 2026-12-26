# DQ T0: ayudante de medicion (carga m6_h con TEMP en D:\obi-build\dqt0\tmp). Uso: . .\oracle\dq_env.ps1
. "$PSScriptRoot\m6_h.ps1"
$env:TEMP = 'D:\obi-build\dqt0\tmp'; $env:TMP = $env:TEMP
function SHQ([string]$n, [double]$sc = 0.6) { & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\m6_shot.ps1"))) "D:\obi-build\dqt0\shots\$n.png" -Scale $sc -X 0 -Y 0 -W 1920 -H 1080 | Out-Null; "ok $n" }
# --- Ventanas propias por titulo (los dialogos de Desktop como "Obtener datos (Power Query)" son ventanas de primer nivel de otro proceso) ---
Add-Type -TypeDefinition @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public class DQW {
  public delegate bool EP(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EP p, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  public static IntPtr Find(string prefix) { IntPtr r = IntPtr.Zero; EnumWindows((h, l) => { if (!IsWindowVisible(h)) return true; var sb = new StringBuilder(256); GetWindowText(h, sb, 256); if (sb.ToString().StartsWith(prefix)) { r = h; return false; } return true; }, IntPtr.Zero); return r; }
  public static string[] All() { var o = new List<string>(); EnumWindows((h, l) => { if (!IsWindowVisible(h)) return true; var sb = new StringBuilder(256); GetWindowText(h, sb, 256); if (sb.Length > 0) o.Add(h.ToInt64() + "|" + sb.ToString()); return true; }, IntPtr.Zero); return o.ToArray(); }
}
'@ -EA SilentlyContinue
function FindT([string]$prefix) { [DQW]::Find($prefix) }
# GoT: clic (x,y fisicos; x<0 = sin clic) y teclas, solo si la ventana cuyo titulo empieza por $title esta (o se logra poner) en primer plano. Reintenta; si no, aborta.
function GoT([string]$title, [int]$x, [int]$y, [string]$keys) { $h = FindT $title; if (-not $h -or $h -eq [IntPtr]::Zero) { return 'NOWIN' }; for ($i = 0; $i -lt 10; $i++) { FGW $h | Out-Null; if ([M4F]::GetForegroundWindow() -eq $h) { if ($x -ge 0) { [M4C]::SetCursorPos($x, $y) | Out-Null; [M4C]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [M4C]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }; if ($keys -ne '') { Start-Sleep -Milliseconds 150; if ([M4F]::GetForegroundWindow() -ne $h) { continue }; [System.Windows.Forms.SendKeys]::SendWait($keys) }; return 'ok' } }; 'ABORTA' }

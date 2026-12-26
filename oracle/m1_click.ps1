# M1: clic en coordenadas FISICAS (DPI-aware) y teclas opcionales (SendKeys). m1_click.ps1 <x> <y> [-Keys "^a^v{F5}"]
param([int]$X, [int]$Y, [string]$Keys)
Add-Type @"
using System; using System.Runtime.InteropServices;
public class M1 { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f,uint x,uint y,uint d,UIntPtr e); }
"@
[M1]::SetProcessDPIAware() | Out-Null
Add-Type -AssemblyName System.Windows.Forms
[M1]::SetCursorPos($X,$Y) | Out-Null; Start-Sleep -Milliseconds 200
[M1]::mouse_event(2,0,0,0,[UIntPtr]::Zero); [M1]::mouse_event(4,0,0,0,[UIntPtr]::Zero); Start-Sleep -Milliseconds 300
if ($Keys) { [System.Windows.Forms.SendKeys]::SendWait($Keys) }

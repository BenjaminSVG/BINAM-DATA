<# Test: the portable launcher must leave no folder in %TEMP% after running.
   Builds portable.nsi with a dummy exe (whoami) and compares %TEMP% before/after. Needs NSIS. From the repo root: & ([scriptblock]::Create((Get-Content installer\test_portable.ps1 -Raw))) #>
$ErrorActionPreference = "Stop"
$Root = if ($PSScriptRoot) { Split-Path $PSScriptRoot -Parent } else { (Get-Location).Path }
$mk = Join-Path ${env:ProgramFiles(x86)} "NSIS\makensis.exe"
if (-not (Test-Path $mk)) { Write-Host "SKIP: NSIS not found"; exit 0 }
$d = Join-Path ([IO.Path]::GetTempPath()) ("pt_" + [guid]::NewGuid().ToString("N").Substring(0,8))
New-Item -ItemType Directory $d | Out-Null
try {
    Copy-Item "$env:WINDIR\System32\whoami.exe" "$d\fake.exe"; "x" | Set-Content "$d\a.dll"; "x" | Set-Content "$d\n.txt"
    & $mk -V1 /DVERSION=0.0.1 "/DEXE=$d\fake.exe" "/DDLL=$d\a.dll" "/DCONVERT=$d\fake.exe" "/DNOTICES=$d\n.txt" "/DICON=$Root\crates\binam-desktop\assets\icon.ico" "/DOUT=$d\p.exe" "$Root\installer\portable.nsi"
    if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
    $before = (Get-ChildItem $env:TEMP -Directory).Name
    & "$d\p.exe" | Out-Null
    $left = @(Get-ChildItem $env:TEMP -Directory | Where-Object { $before -notcontains $_.Name -and $_.Name -notlike "pt_*" })
    if ($left.Count -gt 0) { Write-Host "FAIL: leftover $($left.FullName)"; exit 1 }
    Write-Host "OK portable leaves no temp folder"
} finally { Remove-Item $d -Recurse -Force -ErrorAction SilentlyContinue }


<#
Native Windows build (MSVC) + packaging: BinamData-Setup.exe, BinamData-portable.exe, SHA256SUMS.txt.
Requires: Rust (MSVC toolchain), NSIS 3.x (makensis) and Python+Pillow (installer graphics).
No code signing unless SIGN_CMD is set (known gap).

Usage (from the repo root):
  .\installer\build-win.ps1 [-OutDir dist] [-Build <label>] [-Makensis <path>] [-SkipGraphics] [-PruebaLocalSinClaves]
Honors CARGO_TARGET_DIR if set. SIGN_CMD (optional): a command run once per output
file, e.g. SIGN_CMD="signtool sign /fd sha256 /tr http://timestamp.digicert.com /td sha256 /a".

If script execution is disabled (and you do not want -ExecutionPolicy Bypass), run it as a scriptblock:
  & ([scriptblock]::Create((Get-Content .\installer\build-win.ps1 -Raw))) -OutDir C:\out
From a scriptblock $PSScriptRoot is empty, so run it with the repo root as current directory.
Windows PowerShell 5.1 compatible. The Docker/mingw alternative is installer/build-win.sh.
#>
param(
    [string]$OutDir = "dist",
    [string]$Build = "",
    [string]$Makensis = "",
    [switch]$InstalacionAutomatica,
    [switch]$PruebaLocalSinClaves,
    [switch]$SkipGraphics
)
$ErrorActionPreference = "Stop"
if ($PruebaLocalSinClaves -and ($env:CI -or $env:SIGN_CMD)) {
    throw "PruebaLocalSinClaves solo se permite en pruebas locales sin firma."
}
$Root = if ($PSScriptRoot) { Split-Path $PSScriptRoot -Parent } else { (Get-Location).Path }
if (-not (Test-Path (Join-Path $Root "installer\binam.nsi"))) { throw "Run from the repo root (installer\binam.nsi not found in $Root)" }
Set-Location $Root

function Run($exe, [string[]]$a) {
    # PS 5.1 turns native stderr (cargo progress) into errors under "Stop"; judge by exit code only
    $ErrorActionPreference = "Continue"
    & $exe @a 2>&1 | ForEach-Object { "$_" }
    $ErrorActionPreference = "Stop"
    if ($LASTEXITCODE -ne 0) { throw "$exe failed with exit code $LASTEXITCODE" }
}

# --- NSIS -------------------------------------------------------------------
if (-not $Makensis) {
    $cmd = Get-Command makensis -ErrorAction SilentlyContinue
    if ($cmd) { $Makensis = $cmd.Source } else { $Makensis = Join-Path ${env:ProgramFiles(x86)} "NSIS\makensis.exe" }
}
if (-not (Test-Path $Makensis)) { throw "makensis not found ($Makensis). Install NSIS." }

# --- Version (manifest of the app crate in this workspace) -------------------
$Version = (Select-String -Path "crates\binam-desktop\Cargo.toml" -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not $Build) { $Build = (Get-Date -Format "yyyyMMdd") + "-msvc" }
$env:BINAM_BUILD = $Build
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root "target" }

# --- Installer graphics (Open Orbit identity, notes/63) ----------------------
$ArtDir = Join-Path $Root "installer\assets"
if (-not $SkipGraphics) {
    $py = Get-Command python -ErrorAction SilentlyContinue
    if (-not $py) { $py = Get-Command py -ErrorAction SilentlyContinue }
    if (-not $py) { throw "python no encontrado: hace falta para regenerar installer\assets (o usa -SkipGraphics con assets ya generados)" }
    & $py.Source "installer\generate-installer-art.py" --version $Version
    if ($LASTEXITCODE -ne 0) { throw "generate-installer-art.py failed with exit code $LASTEXITCODE" }
}
$Art = @{}
foreach ($n in "header", "welcome", "unwelcome") {
    $Art[$n] = Join-Path $ArtDir "$n.bmp"
    if (-not (Test-Path $Art[$n])) { throw "Falta $($Art[$n]) (ejecuta generate-installer-art.py o quita -SkipGraphics)" }
}
# --- Rust builds --------------------------------------------------------------
# Los binarios no deben llevar rutas de quien compila: se sustituyen los prefijos y abajo se comprueba.
$CargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = @(
    "--remap-path-prefix=$CargoHome=cargo",
    "--remap-path-prefix=$Root=binam",
    "-Clink-arg=/PDBALTPATH:%_PDB%"
) -join [string][char]0x1f
# -p on purpose: the whole workspace would also build binam.exe next to BinamData.exe
$OpcionesEscritorio = @("build", "--profile", "dist", "-p", "binam-desktop")
$FuncionesEscritorio = @()
if (-not $PruebaLocalSinClaves) { $FuncionesEscritorio += "distribucion" }
if ($InstalacionAutomatica) { $FuncionesEscritorio += "instalacion-automatica" }
if ($FuncionesEscritorio.Count) { $OpcionesEscritorio += @("--features", ($FuncionesEscritorio -join ",")) }
Run cargo $OpcionesEscritorio
# conector MCP (docs/PLAN-MCP.md): --bin para no generar tambien binam.exe
Run cargo @("build", "--profile", "dist", "-p", "binam", "--bin", "binam-data-mcp")
$Mcp = Join-Path $Target "dist\binam-data-mcp.exe"

# binam-data-convert (open PBIP/TMDL projects) lives in its OWN Cargo workspace, ext/dashcraft: its crates need serde_json features that must never be
# enabled in this workspace. It ships next to BinamData.exe, which finds it there and runs it as a separate process.
$ConvTarget = Join-Path $Target "ext-dashcraft"
$SavedTarget = $env:CARGO_TARGET_DIR
$env:CARGO_TARGET_DIR = $ConvTarget
Push-Location (Join-Path $Root "ext\dashcraft")
try { Run cargo @("build", "--release", "-p", "binam-convert") } finally { Pop-Location; $env:CARGO_TARGET_DIR = $SavedTarget }
$Conv = Join-Path $ConvTarget "release\binam-data-convert.exe"

Remove-Item Env:CARGO_ENCODED_RUSTFLAGS
$Exe = Join-Path $Target "dist\BinamData.exe"
$Dll = Get-ChildItem (Join-Path $Target "dist\build") -Recurse -Filter WebView2Loader.dll |
    Where-Object { $_.FullName -match "webview2-com-sys" -and $_.FullName -match "out\\x64\\" } | Select-Object -First 1
if (-not (Test-Path $Exe)) { throw "BinamData.exe not found in $Target\dist" }
$MarcaPrueba = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Exe))
if ($MarcaPrueba.Contains("ACTUALIZADOR-DE-PRUEBA")) { throw "El ejecutable contiene el actualizador de prueba." }
Remove-Variable MarcaPrueba
if (-not $Dll) { throw "WebView2Loader.dll (x64) not found under $Target\dist\build" }
if (-not (Test-Path $Conv)) { throw "binam-data-convert.exe not found in $ConvTarget\release" }

$Personal = "Users[\\/]+" + [regex]::Escape($env:USERNAME) + "\b"
foreach ($f in $Exe, $Mcp, $Conv, $Dll.FullName) {
    $texto = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($f))
    if ([regex]::IsMatch($texto, $Personal, "IgnoreCase")) { throw "$(Split-Path $f -Leaf) contiene rutas del usuario que compila." }
}
Remove-Variable texto

# --- Payload staging + input check (the installer must contain all of this) ---
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
$Tmp = Join-Path $OutDir "_tmp"
New-Item -ItemType Directory -Force $Tmp | Out-Null
$Lic = Join-Path $Tmp "LICENSE.txt"
# MIT + trademark notice for the installer license page
(Get-Content LICENSE) + @("", "", "----", "") + (Get-Content TRADEMARKS.md) | Set-Content $Lic -Encoding UTF8

# Third-party notices shipped with the program: ours (fonts, icons, crates) plus the DashCraft attribution that its MIT/Apache licence requires with every copy
$Notices = Join-Path $Tmp "THIRD_PARTY_NOTICES.txt"
(Get-Content THIRD_PARTY_NOTICES.md -Encoding UTF8) + @("", "", "----", "DashCraft (binam-data-convert) - NOTICE", "") + (Get-Content "ext\dashcraft\NOTICE" -Encoding UTF8) + @("", "----", "DashCraft - MIT License", "") + (Get-Content "ext\dashcraft\LICENSE-MIT" -Encoding UTF8) | Set-Content $Notices -Encoding UTF8

# portable.nsi does not ship the notices/license texts; it still needs the payload + icon
$Banner = Join-Path $ArtDir "banner.bmp"
$Inputs = [ordered]@{
    EXE      = $Exe
    DLL      = $Dll.FullName
    CONVERT  = $Conv
    MCP      = $Mcp
    NOTICES  = $Notices
    LICENSE  = $Lic
    ICON     = Join-Path $ArtDir "binam.ico"
    UNICON   = Join-Path $ArtDir "uninstall.ico"
    ART_HEADER    = $Art["header"]
    ART_WELCOME  = $Art["welcome"]
    ART_UNWELCOME = $Art["unwelcome"]
    ART_BANNER   = $(if (Test-Path $Banner) { $Banner } else { $null })
}
foreach ($k in $Inputs.Keys) {
    if ($Inputs[$k] -and -not (Test-Path $Inputs[$k])) { throw "Falta entrada del instalador: $k = $($Inputs[$k])" }
}

# --- Compile ------------------------------------------------------------------
$Setup = Join-Path $OutDir "BinamData-Setup.exe"
$Portable = Join-Path $OutDir "BinamData-portable.exe"
if ($PruebaLocalSinClaves) {
    $Setup = Join-Path $OutDir "BinamData-Setup-prueba-local.exe"
    $Portable = Join-Path $OutDir "BinamData-portable-prueba-local.exe"
}
$Defines = @("/V2", "/DVERSION=$Version", "/DBUILD=$Build") +
    ($Inputs.GetEnumerator() | Where-Object { $_.Value } | ForEach-Object { "/D$($_.Key)=$($_.Value)" })
# Los .nsi firman el setup y el desinstalador con !finalize/!uninstfinalize si se define SIGN_CMD
if ($env:SIGN_CMD) { $Defines += "/DSIGN_CMD=$env:SIGN_CMD" }
Run $Makensis ($Defines + @("/DOUT=$Setup", "installer\binam.nsi"))
Run $Makensis ($Defines + @("/DOUT=$Portable", "installer\portable.nsi"))
Remove-Item $Tmp -Recurse -Force

# --- SHA-256 ------------------------------------------------------------------
$sums = foreach ($f in $Setup, $Portable) {
    "{0}  {1}" -f (Get-FileHash $f -Algorithm SHA256).Hash.ToLower(), (Split-Path $f -Leaf)
}
# no BOM, LF: compatible con sha256sum -c
$Sumas = if ($PruebaLocalSinClaves) { "SHA256SUMS-prueba-local.txt" } else { "SHA256SUMS.txt" }
[IO.File]::WriteAllText((Join-Path $OutDir $Sumas), (($sums -join "`n") + "`n"), (New-Object Text.UTF8Encoding $false))
Get-ChildItem $Setup, $Portable | ForEach-Object { "{0}  {1:N2} MB" -f $_.Name, ($_.Length / 1MB) }
$sums

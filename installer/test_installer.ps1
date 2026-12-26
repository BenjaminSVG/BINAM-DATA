<#
Banco de pruebas del instalador Binam Data (NSIS, por usuario).

ADVERTENCIA: el instalador escribe en HKCU\Software\Classes\.binam, BinamData.Project,
la clave de "Agregar o quitar programas" y accesos directos del Escritorio y del Menu
Inicio del USUARIO ACTUAL. Este script guarda un respaldo (reg export + copias) ANTES de
instalar y restaura/limpia AL FINAL: debe dejar el equipo exactamente como estaba.

Todo el trabajo ocurre en D:\obi-build\instdevin\test_install (instalaciones de prueba)
y se borra al terminar. NUNCA toca el APPDATA real del usuario: la unica escritura fuera
del banco es la que hace el propio instalador/desinstalador (clases, ARP, accesos) y la
verificacion de datos de usuario se limita a un marcador borrado por nosotros.

Uso (desde cualquier carpeta):
  powershell -File installer\test_installer.ps1 [-Setup <ruta>] [-Portable <ruta>] [-WorkRoot <ruta>]
Si la ejecucion de scripts esta bloqueada:
  & ([scriptblock]::Create((Get-Content installer\test_installer.ps1 -Raw)))
Salida: D:\obi-build\instdevin\test_installer_result.txt y exit code 0/1.
#>
param(
    [string]$Setup = "D:\obi-build\instdevin\dist\BinamData-Setup.exe",
    [string]$SetupNuevo,
    [string]$Portable = "D:\obi-build\instdevin\dist\BinamData-portable.exe",
    [string]$WorkRoot = "D:\obi-build\instdevin\test_install",
    [string]$ResultFile = "D:\obi-build\instdevin\test_installer_result.txt"
)
$ErrorActionPreference = "Continue"
$Results = New-Object System.Collections.Generic.List[string]
$script:Failures = 0

function Log($msg) {
    $line = "{0}  {1}" -f (Get-Date -Format "HH:mm:ss"), $msg
    $Results.Add($line)
    Write-Host $line
}
function Check([string]$name, [bool]$ok, [string]$detail = "") {
    if ($ok) { Log ("PASS  " + $name + $(if ($detail) { "  -- " + $detail } else { "" })) }
    else { $script:Failures++; Log ("FAIL  " + $name + $(if ($detail) { "  -- " + $detail } else { "" })) }
}
function Skip([string]$name, [string]$why) { Log ("SKIP  " + $name + "  -- " + $why) }

$Desktop = [Environment]::GetFolderPath('Desktop')
$StartMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Binam Data'
$AppDataBI = Join-Path $env:APPDATA 'Binam Data'
$LocalBI = Join-Path $env:LOCALAPPDATA 'Binam Data'
$UninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Binam Data'

# ---------- pre-limpieza: restos de ejecuciones anteriores del banco -----------
# (mata Binam Data de prueba, desinstala restos y borra WorkRoot para que los respaldos
#  de registro sean siempre los de ESTA ejecucion)
Get-Process -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and $_.Path -cmatch 'BinamData\.exe$' -and ($_.Path -like "*instdevin*" -or $_.Path -like '*nsi*.tmp*') } |
    ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
Get-ChildItem $WorkRoot -Recurse -Filter Uninstall.exe -ErrorAction SilentlyContinue | ForEach-Object {
    $d = $_.DirectoryName
    [void](Start-Process -FilePath $_.FullName -ArgumentList '/S' -Wait -PassThru)
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.Elapsed.TotalSeconds -lt 120) {
        $tmp = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Name -like '_?=*' })
        $gone = -not (Test-Path $d) -or -not (Get-ChildItem $d -Force -ErrorAction SilentlyContinue)
        if ($tmp.Count -eq 0 -and $gone) { break }
        Start-Sleep -Milliseconds 500
    }
}
Remove-Item $WorkRoot -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $WorkRoot | Out-Null
Log "pre-limpieza: WorkRoot reiniciado en $WorkRoot"

# ---------- estado previo (para restaurar EXACTAMENTE) -------------------------
$Bak = Join-Path $WorkRoot '_backup'
New-Item -ItemType Directory -Force $Bak | Out-Null
$Pre = @{
    DotOpenbi   = (Get-ItemProperty 'HKCU:\Software\Classes\.binam' -ErrorAction SilentlyContinue).'(default)'
    DotOpenbiKey = Test-Path 'HKCU:\Software\Classes\.binam'
    ProgId      = (Get-ItemProperty 'HKCU:\Software\Classes\BinamData.Project' -ErrorAction SilentlyContinue).'(default)'
    Arp         = Test-Path $UninstallKey
    DesktopLnk  = Test-Path (Join-Path $Desktop 'Binam Data.lnk')
    StartMenu   = Test-Path $StartMenu
    AppDataBI   = Test-Path $AppDataBI
    LocalBI     = Test-Path $LocalBI
}
Log "Estado previo: .binam='$($Pre.DotOpenbi)' (key=$($Pre.DotOpenbiKey)) ProgId='$($Pre.ProgId)' ARP=$($Pre.Arp) DesktopLnk=$($Pre.DesktopLnk) StartMenu=$($Pre.StartMenu) AppData\Binam Data=$($Pre.AppDataBI) LocalAppData\Binam Data=$($Pre.LocalBI)"

foreach ($k in @('HKCU\Software\Classes\.binam', 'HKCU\Software\Classes\BinamData.Project', 'HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Binam Data')) {
    $leaf = ($k -split '\\')[-1]
    if (Test-Path ("Registry::" + ($k -replace '^HKCU', 'HKEY_CURRENT_USER'))) {
        & reg.exe export ($k -replace '^HKCU', 'HKEY_CURRENT_USER') (Join-Path $Bak "$leaf.reg") /y | Out-Null
        Log "Respaldo exportado: $k"
    } else { Log "Sin clave previa (no hay respaldo): $k" }
}
if ($Pre.DesktopLnk) { Copy-Item (Join-Path $Desktop 'Binam Data.lnk') (Join-Path $Bak 'Binam Data.lnk.bak') -Force }
if ($Pre.StartMenu) { Copy-Item $StartMenu (Join-Path $Bak 'StartMenu.BinamData.bak') -Recurse -Force }

function Invoke-Native([string]$Exe, [string]$ArgLine) {
    # los instaladores NSIS son de subsistema GUI: & no espera y $LASTEXITCODE miente
    $p = Start-Process -FilePath $Exe -ArgumentList $ArgLine -Wait -PassThru
    return $p.ExitCode
}

function Test-Actualizacion([string]$Instalacion) {
    if (!$SetupNuevo) { Skip "actualización transaccional" "Indica -SetupNuevo"; return }
    $perfil = $env:LOCALAPPDATA
    $appdata = $env:APPDATA
    $id = '0123456789abcdef0123456789abcdef'
    $env:LOCALAPPDATA = Join-Path $WorkRoot 'perfil-actualizador-local'
    $env:APPDATA = Join-Path $WorkRoot 'perfil-actualizador'
    $copia = Join-Path $env:LOCALAPPDATA "Binam Data\recuperacion\$id"
    New-Item -ItemType Directory -Force $copia | Out-Null
    Set-Content -LiteralPath (Join-Path $copia 'estado.json') -Value '{}'
    $mcp = $null
    $bloqueo = $null
    $inactivo = 2147483644
    $hashes = {
        Get-ChildItem -LiteralPath $Instalacion -File |
            Where-Object { $_.Name -notlike '*.anterior' } |
            Sort-Object Name | Get-FileHash | ForEach-Object { $_.Hash }
    }
    try {
        $anteriores = & $hashes
        $bloqueo = [IO.File]::Open((Join-Path $Instalacion 'LICENSE.txt'), 'Open', 'Read', 'Read')
        $fallo = Start-Process $SetupNuevo -ArgumentList "/S /ACTUALIZAR=$inactivo /RECUPERAR=$id" -PassThru
        $fallo.WaitForExit()
        Check "fallo a mitad del cambio" ($fallo.ExitCode -eq 7)
        Check "hashes restaurados" (($anteriores -join ',') -eq ((& $hashes) -join ','))
        $bloqueo.Dispose()
        $bloqueo = $null
        Stop-TestBinamData
        $codigo = Invoke-Native $SetupNuevo "/S /ACTUALIZAR=$PID /RECUPERAR=$id"
        Check "PID que no termina" ($codigo -eq 4)
        Check "PID activo conserva los archivos" (($anteriores -join ',') -eq ((& $hashes) -join ','))

        $si = New-Object Diagnostics.ProcessStartInfo
        $si.FileName = Join-Path $Instalacion 'binam-data-mcp.exe'
        $si.UseShellExecute = $false
        $si.RedirectStandardInput = $true
        $si.CreateNoWindow = $true
        $mcp = [Diagnostics.Process]::Start($si)
        $nuevo = Start-Process $SetupNuevo -ArgumentList "/S /ACTUALIZAR=$inactivo /RECUPERAR=$id" -PassThru
        $nuevo.WaitForExit()
        Check "actualiza con MCP abierto" ($nuevo.ExitCode -eq 0 -and !$mcp.HasExited)
        Check "conserva la copia" (Test-Path -LiteralPath (Join-Path $copia 'estado.json'))
        Check-Registration $Instalacion 'actualizado'
    } finally {
        if ($bloqueo) { $bloqueo.Dispose() }
        if ($mcp -and !$mcp.HasExited) { $mcp.Kill(); $mcp.WaitForExit() }
        Stop-TestBinamData
        $env:LOCALAPPDATA = $perfil
        $env:APPDATA = $appdata
    }
}

function Stop-TestBinamData {
    # solo BinamData.exe de ESCRITORIO (el CLI binam.exe es otro binario) que este banco lanzo
    Get-Process -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path -cmatch 'BinamData\.exe$' -and ($_.Path -like "*instdevin*" -or $_.Path -like '*nsi*.tmp*') } |
        ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
}
function Foreign-BinamData {
    # un BinamData.exe de escritorio del usuario fuera del banco (su instancia unica haria salir al nuestro)
    Get-Process -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path -cmatch 'BinamData\.exe$' -and $_.Path -notlike "*instdevin*" -and $_.Path -notlike '*nsi*.tmp*' }
}

function Wait-UninstallDone([string]$InstDir, [int]$TimeoutSec = 120) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    do {
        $tmp = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Name -like '_?=*' }
        $gone = -not (Test-Path $InstDir) -or -not (Get-ChildItem $InstDir -Force -ErrorAction SilentlyContinue)
        if (-not $tmp -and $gone) { return $true }
        Start-Sleep -Milliseconds 500
    } while ($sw.Elapsed.TotalSeconds -lt $TimeoutSec)
    return $false
}

function Install-CheckCore([string]$SetupExe, [string]$InstDir, [string]$Tag) {
    $ok = $true
    foreach ($f in 'BinamData.exe','WebView2Loader.dll','binam-data-convert.exe','binam-data-mcp.exe','THIRD_PARTY_NOTICES.txt','LICENSE.txt','BinamData.Project.ico','BinamData-ReleaseNotes.txt','BinamData-Help.md','Uninstall.exe') {
        if (-not (Test-Path (Join-Path $InstDir $f))) { Log "FAIL  [$Tag] falta $f"; $ok = $false }
    }
    Check "[$Tag] archivos instalados" $ok
    if (Test-Path (Join-Path $InstDir 'BinamData.exe')) {
        $vi = (Get-Item (Join-Path $InstDir 'BinamData.exe')).VersionInfo
        Check "[$Tag] VersionInfo BinamData.exe" ($vi.FileVersion -match '\d+\.\d+' -and $vi.ProductVersion -match '\d+\.\d+') "FileVersion=$($vi.FileVersion) ProductVersion=$($vi.ProductVersion)"
    } else { Check "[$Tag] VersionInfo BinamData.exe" $false "BinamData.exe ausente" }
    if (Test-Path (Join-Path $InstDir 'Uninstall.exe')) {
        $un = (Get-Item (Join-Path $InstDir 'Uninstall.exe')).VersionInfo
        Check "[$Tag] VersionInfo Uninstall.exe" ($un.FileVersion -match '\d+\.\d+') "FileVersion=$($un.FileVersion)"
    } else { Check "[$Tag] VersionInfo Uninstall.exe" $false "Uninstall.exe ausente" }
}

function Check-Registration([string]$InstDir, [string]$Tag) {
    $ok = $true
    $dot = (Get-ItemProperty 'HKCU:\Software\Classes\.binam' -ErrorAction SilentlyContinue).'(default)'
    if ($dot -ne 'BinamData.Project') { Log "FAIL  [$Tag] .binam default = '$dot'"; $ok = $false }
    $prog = Get-ItemProperty 'HKCU:\Software\Classes\BinamData.Project' -ErrorAction SilentlyContinue
    if (-not $prog) { Log "FAIL  [$Tag] falta ProgId BinamData.Project"; $ok = $false }
    $icon = (Get-ItemProperty 'HKCU:\Software\Classes\BinamData.Project\DefaultIcon' -ErrorAction SilentlyContinue).'(default)'
    $iconPath = ($icon -replace '^"|",0$|"$', '')
    if ($iconPath -and (Test-Path ($iconPath -replace '"', ''))) { } else { Log "FAIL  [$Tag] DefaultIcon no apunta a archivo existente: '$icon'"; $ok = $false }
    $cmd = (Get-ItemProperty 'HKCU:\Software\Classes\BinamData.Project\shell\open\command' -ErrorAction SilentlyContinue).'(default)'
    if ($cmd -notlike "*BinamData.exe*%1*") { Log "FAIL  [$Tag] Open command = '$cmd'"; $ok = $false }
    Check "[$Tag] asociacion .binam / ProgId" $ok "command='$cmd' icon='$icon'"

    $arp = Get-ItemProperty $UninstallKey -ErrorAction SilentlyContinue
    $ok = $true
    if (-not $arp) { Log "FAIL  [$Tag] falta clave ARP Uninstall\Binam Data"; $ok = $false }
    else {
        if ($arp.DisplayName -ne 'Binam Data') { Log "FAIL  [$Tag] ARP DisplayName='$($arp.DisplayName)'"; $ok = $false }
        if ($arp.UninstallString -notlike '*Uninstall.exe*') { Log "FAIL  [$Tag] ARP UninstallString='$($arp.UninstallString)'"; $ok = $false }
        if (-not $arp.EstimatedSize -or $arp.EstimatedSize -le 0) { Log "FAIL  [$Tag] ARP EstimatedSize=$($arp.EstimatedSize)"; $ok = $false }
        if ($arp.InstallLocation -ne $InstDir) { Log "FAIL  [$Tag] ARP InstallLocation='$($arp.InstallLocation)'"; $ok = $false }
        Log ("INFO  [$Tag] ARP DisplayVersion={0} EstimatedSize={1}KB InstallDate={2}" -f $arp.DisplayVersion, $arp.EstimatedSize, $arp.InstallDate)
    }
    Check "[$Tag] Add/Remove Programs" $ok

    $sh = New-Object -ComObject WScript.Shell
    $lnk = Join-Path $Desktop 'Binam Data.lnk'
    $ok = Test-Path $lnk
    if ($ok) {
        $t = $sh.CreateShortcut($lnk).TargetPath
        if ($t -ne (Join-Path $InstDir 'BinamData.exe')) { Log "FAIL  [$Tag] Desktop.lnk -> '$t'"; $ok = $false }
    } else { Log "FAIL  [$Tag] falta $lnk" }
    $sm = Join-Path $StartMenu 'Binam Data.lnk'
    if (-not (Test-Path $sm)) { Log "FAIL  [$Tag] falta Menu Inicio Binam Data.lnk"; $ok = $false }
    Check "[$Tag] accesos directos" $ok
}

function Check-Unregistered([string]$Tag) {
    $ok = $true
    $dot = (Get-ItemProperty 'HKCU:\Software\Classes\.binam' -ErrorAction SilentlyContinue).'(default)'
    if ($dot -eq 'BinamData.Project') { Log "FAIL  [$Tag] .binam sigue = BinamData.Project"; $ok = $false }
    if (Test-Path 'HKCU:\Software\Classes\BinamData.Project') { Log "FAIL  [$Tag] ProgId BinamData.Project sigue"; $ok = $false }
    if (Test-Path $UninstallKey) { Log "FAIL  [$Tag] clave ARP sigue"; $ok = $false }
    if (Test-Path (Join-Path $Desktop 'Binam Data.lnk')) { Log "FAIL  [$Tag] Desktop Binam Data.lnk sigue"; $ok = $false }
    if (Test-Path $StartMenu) { Log "FAIL  [$Tag] Menu Inicio Binam Data sigue"; $ok = $false }
    Check "[$Tag] registro y accesos eliminados" $ok
}

# ============================ BANCO DE PRUEBAS ================================
try {
    # ---------- 1. instalacion silenciosa ----------
    $Inst1 = Join-Path $WorkRoot ('instalaci' + [char]0xf3 + 'n de prueba')
    New-Item -ItemType Directory -Force $Inst1 | Out-Null
    Log "--- 1. instalacion silenciosa /S /D=$Inst1"
    $code = Invoke-Native $Setup "/S /LOG /D=$Inst1"
    Check "install /S exit code" ($code -eq 0) "exit=$code"
    Install-CheckCore $Setup $Inst1 'inst1'
    Check-Registration $Inst1 'inst1'

    # ---------- 2. arranque del ejecutable instalado ----------
    Log "--- 2. arranque de BinamData.exe instalado"
    $foreign = @(Foreign-BinamData)
    if ($foreign.Count -gt 0) {
        Skip "BinamData.exe arranca" "hay BinamData.exe del usuario en ejecucion (PID $($foreign.Id -join ',')); la instancia unica haria salir al de prueba"
    } else {
        Stop-TestBinamData
        $p = Start-Process -FilePath (Join-Path $Inst1 'BinamData.exe') -PassThru
        Start-Sleep -Seconds 6
        $alive = -not $p.HasExited
        if ($alive) {
            try { Stop-Process -Id $p.Id -Force -ErrorAction Stop; $p.WaitForExit(5000) | Out-Null } catch {}
        }
        Check "BinamData.exe arranca y se cierra por PID" $alive "PID=$($p.Id) exited=$($p.HasExited)"
    }

    # ---------- 3. actualizacion sobre instalacion previa ----------
    Log "--- 3. actualizacion (reinstalacion silenciosa sobre la misma carpeta)"
    $code = Invoke-Native $Setup "/S /LOG /D=$Inst1"
    Check "update /S exit code" ($code -eq 0) "exit=$code"
    Install-CheckCore $Setup $Inst1 'update'
    Check-Registration $Inst1 'update'

    # ---------- 4. reparacion (reinstalacion tras borrar un archivo) ----------
    Log "--- 4. reparacion: borrar BinamData-Help.md y reinstalar"
    Remove-Item (Join-Path $Inst1 'BinamData-Help.md') -Force
    $code = Invoke-Native $Setup "/S /LOG /D=$Inst1"
    Check "repair /S exit code" ($code -eq 0) "exit=$code"
    Check "repair restaura BinamData-Help.md" (Test-Path (Join-Path $Inst1 'BinamData-Help.md'))

    # ---------- 5. carpeta de proyectos del usuario junto a la instalacion ----------
    Log "--- 5. carpeta de proyectos de prueba"
    Test-Actualizacion $Inst1
    $ProjDir = Join-Path $WorkRoot 'Proyectos-Usuario'
    New-Item -ItemType Directory -Force $ProjDir | Out-Null
    Set-Content (Join-Path $ProjDir 'informe.binam') 'datos de prueba del usuario'

    # ---------- 6. datos de usuario: se conservan sin la opcion ----------
    Log "--- 6. datos de usuario en la desinstalacion silenciosa"
    $marker = Join-Path $AppDataBI 'banco-pruebas.marker'
    New-Item -ItemType Directory -Force $AppDataBI | Out-Null
    Set-Content $marker 'no borrar'
    $appDataCreated = -not $Pre.AppDataBI

    # ---------- 7. desinstalacion silenciosa ----------
    Log "--- 7. desinstalacion silenciosa Uninstall.exe /S"
    Stop-TestBinamData
    $un = Join-Path $Inst1 'Uninstall.exe'
    $code = Invoke-Native $un "/S"
    Check "uninstall stub exit code" ($code -eq 0) "exit=$code"
    $done = Wait-UninstallDone $Inst1 120
    Check "uninstall completa (_?= terminado, carpeta vacia)" $done
    $leftovers = Get-ChildItem $Inst1 -Force -ErrorAction SilentlyContinue
    Check "sin archivos en $Inst1" (-not $leftovers) "restan: $($leftovers.Name -join ',')"
    Check-Unregistered 'uninstall'
    Check "datos de usuario conservados (sin opcion)" (Test-Path $marker) "marcador en $AppDataBI"
    Check "carpeta de proyectos del usuario intacta" (Test-Path (Join-Path $ProjDir 'informe.binam'))
    Remove-Item $marker -Force -ErrorAction SilentlyContinue
    if ($appDataCreated) { Remove-Item $AppDataBI -Force -ErrorAction SilentlyContinue } # solo si la creamos nosotros y quedo vacia

    # ---------- 8. instalacion en ruta con espacios y tildes ----------
    Log "--- 8. instalacion silenciosa con espacios y tildes"
    $Inst2 = Join-Path $WorkRoot 'Instalación áéí con espacios'
    New-Item -ItemType Directory -Force $Inst2 | Out-Null
    $code = Invoke-Native $Setup "/S /LOG /D=$Inst2"
    Check "install espacios/tildes /S exit code" ($code -eq 0) "exit=$code dir=$Inst2"
    Install-CheckCore $Setup $Inst2 'espacios'
    $dot = (Get-ItemProperty 'HKCU:\Software\Classes\.binam' -ErrorAction SilentlyContinue).'(default)'
    $arp = Get-ItemProperty $UninstallKey -ErrorAction SilentlyContinue
    $cmd = (Get-ItemProperty 'HKCU:\Software\Classes\BinamData.Project\shell\open\command' -ErrorAction SilentlyContinue).'(default)'
    Check "registro apunta a la ruta con espacios/tildes" ($arp.InstallLocation -eq $Inst2 -and $cmd -like "*$Inst2*") "InstallLocation='$($arp.InstallLocation)' cmd='$cmd'"
    Stop-TestBinamData
    $code = Invoke-Native (Join-Path $Inst2 'Uninstall.exe') "/S"
    Check "uninstall espacios/tildes exit code" ($code -eq 0) "exit=$code"
    $done = Wait-UninstallDone $Inst2 120
    Check "desinstalacion en ruta con espacios/tildes" $done
    Check-Unregistered 'espacios'

    # ---------- 9. portable: no deja nada en el registro ----------
    Log "--- 9. portable"
    if (Test-Path $Portable) {
        $code = Invoke-Native $Portable "--forget-credentials"
        Check "portable exit code" ($code -eq 0) "exit=$code"
        Start-Sleep -Seconds 2
        $regOk = $true
        if ((Get-ItemProperty 'HKCU:\Software\Classes\.binam' -ErrorAction SilentlyContinue).'(default)' -eq 'BinamData.Project') { $regOk = $false }
        if (Test-Path 'HKCU:\Software\Classes\BinamData.Project') { $regOk = $false }
        if (Test-Path $UninstallKey) { $regOk = $false }
        if (Test-Path (Join-Path $Desktop 'Binam Data.lnk')) { $regOk = $false }
        Check "portable no escribe registro ni accesos" $regOk
        $tmpLeft = Get-ChildItem $env:TEMP -Directory -Filter 'nsi*.tmp' -ErrorAction SilentlyContinue |
            Where-Object { $_.LastWriteTime -gt (Get-Date).AddMinutes(-10) }
        Check "portable no deja nsi*.tmp reciente en TEMP" (-not $tmpLeft) "encontrados: $($tmpLeft.Name -join ',')"
    } else { Skip "portable" "no existe $Portable" }

    # ---------- 10. codigos de salida ya recogidos en cada paso ----------
    Log "--- resumen: cada Check de 'exit code' registra el codigo literal del instalador/desinstalador"
} finally {
    # ---------- restauracion: el equipo EXACTAMENTE como estaba ----------------
    Log "--- restauracion del estado previo"
    Stop-TestBinamData
    # por si algo quedo instalado: desinstalar en silencio lo que exista
    foreach ($d in @($Inst1, $Inst2)) {
        if (-not $d) { continue }
        $u = Join-Path $d 'Uninstall.exe'
        if (Test-Path $u) {
            Log "restauracion: desinstalando resto en $d"
            [void](Invoke-Native $u "/S")
            [void](Wait-UninstallDone $d 120)
        }
    }
    # claves de registro: importar respaldos si existian; si no, asegurar borrado de las de Binam Data
    foreach ($f in Get-ChildItem $Bak -Filter '*.reg' -ErrorAction SilentlyContinue) {
        & reg.exe import $f.FullName | Out-Null
        Log "reg import restaurado: $($f.Name)"
    }
    # estado final de registro vs previo
    $dotNow = (Get-ItemProperty 'HKCU:\Software\Classes\.binam' -ErrorAction SilentlyContinue).'(default)'
    $dotKeyNow = Test-Path 'HKCU:\Software\Classes\.binam'
    $progNow = (Get-ItemProperty 'HKCU:\Software\Classes\BinamData.Project' -ErrorAction SilentlyContinue).'(default)'
    $arpNow = Test-Path $UninstallKey
    $desNow = Test-Path (Join-Path $Desktop 'Binam Data.lnk')
    $smNow = Test-Path $StartMenu
    $ok = ($dotNow -eq $Pre.DotOpenbi) -and ($dotKeyNow -eq $Pre.DotOpenbiKey) -and ($progNow -eq $Pre.ProgId) -and ($arpNow -eq $Pre.Arp) -and ($desNow -eq $Pre.DesktopLnk) -and ($smNow -eq $Pre.StartMenu)
    if ($ok) { Log "PASS  estado final identico al previo (.binam='$dotNow' key=$dotKeyNow ProgId='$progNow' ARP=$arpNow Desktop=$desNow StartMenu=$smNow)" }
    else {
        $script:Failures++
        Log "FAIL  estado final difiere: .binam='$dotNow' key=$dotKeyNow (pre '$($Pre.DotOpenbi)'/$($Pre.DotOpenbiKey)) ProgId='$progNow' (pre '$($Pre.ProgId)') ARP=$arpNow (pre $($Pre.Arp)) Desktop=$desNow (pre $($Pre.DesktopLnk)) StartMenu=$smNow (pre $($Pre.StartMenu))"
        # ultimo recurso: borrar lo que el banco haya creado y no existia antes
        if (-not $Pre.DesktopLnk -and $desNow) { Remove-Item (Join-Path $Desktop 'Binam Data.lnk') -Force -ErrorAction SilentlyContinue }
        if (-not $Pre.StartMenu -and $smNow) { Remove-Item $StartMenu -Recurse -Force -ErrorAction SilentlyContinue }
        if (-not $Pre.Arp -and $arpNow) { Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Binam Data' -Recurse -Force -ErrorAction SilentlyContinue }
        if (-not $Pre.ProgId -and $progNow) { Remove-Item 'HKCU:\Software\Classes\BinamData.Project' -Recurse -Force -ErrorAction SilentlyContinue }
        if (-not $Pre.DotOpenbiKey -and $dotKeyNow) { Remove-Item 'HKCU:\Software\Classes\.binam' -Recurse -Force -ErrorAction SilentlyContinue }
    }
    # APPDATA/LOCALAPPDATA: siempre limpiar lo que no existia antes (todo su contenido lo creo esta prueba)
    if (-not $Pre.AppDataBI -and (Test-Path $AppDataBI)) { Remove-Item $AppDataBI -Recurse -Force -ErrorAction SilentlyContinue; Log "limpiado $AppDataBI (no existia antes)" }
    if (-not $Pre.LocalBI -and (Test-Path $LocalBI)) { Remove-Item $LocalBI -Recurse -Force -ErrorAction SilentlyContinue; Log "limpiado $LocalBI (no existia antes)" }
}

$Results | Set-Content $ResultFile -Encoding UTF8
$fails = @($Results | Where-Object { $_ -match 'FAIL' }).Count
Log "=== FIN: $fails fallos, resultado en $ResultFile ==="

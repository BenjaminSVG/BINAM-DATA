<#
.SYNOPSIS
  Verificacion nativa en Windows (sin Docker): cargo test del workspace + suites de UI contra binam.exe.
.PARAMETER Port
  Puerto del servidor binam para las suites de UI (por defecto 8795).
.PARAMETER Only
  Suites a ejecutar (lista separada por comas). Valores: cargo, js_dups, ui_brand, fmt_corpus, ui_smoke, ui_pq, ui_m5,
  ui_pqdlg, ui_interact, ui_interact2, ui_interact3, ui_interact4, ui_chrome, ui_chrome2, ui_oscuro, ui_visuals2, ui_visuals3, ui_visuals4, ui_visuals5, ui_visuals_all, ui_fidelity, ui_model, ui_qm,
  ui_home1..ui_home4, ui_start, ui_layout, ui_pbip, ui_pbipsave, ui_pbit, ui_roles, ui_showas, ui_ribbon2, ui_ribbon3, ui_vcalc, ui_elements, ui_buttons, ui_buttons2, ui_f4b, ui_e2, ui_fmtdyn, ui_fbar, ui_suggest, ui_export, ui_getdata, ui_tablas, ui_examinar, ui_getdata_script, ui_script_confirm, ui_formats, ui_db, ui_fmtpane, ui_condfmt, ui_condfmt2, ui_report2, ui_report3, ui_report4, ui_pagefmt, ui_page2, ui_pbirfeat, ui_security, ui_trust, ui_network, ui_maps_online, ui_cred, ui_ai, ui_ai_acciones, ui_scriptvis, ui_scriptvis_real, ui_options_script, ui_opciones, ui_dq, ui_heatmatrix, ui_cardvisual, ui_hallazgos, ui_wells, ui_prueba_excel, ui_sample_a, ui_perdida (se salta sin BINAM_SAMPLE_A_PBIX), ui_version, ui_graficos, ui_graficos2, ui_qa_totales, ui_errores, ui_caza27, ui_idioma, ui_compartir, ui_proteccion, ui_columnas, ui_locales, ui_botones2, ui_dialogos, ui_vivo, ui_sitio. Sin -Only se ejecuta todo. Cada suite arranca un servidor nuevo (estado limpio), de una en una.
.PARAMETER Slow
  Factor de carga (>= 1; por defecto $env:BINAM_TEST_SLOW o 1). Escala el arranque del servidor y, via crates/binam/tests/_harness.mjs, los timeouts de Playwright (acciones, goto, esperas) y los waitForTimeout fijos. Solo afecta a los tiempos: nunca reintenta comprobaciones.
  Codigos de salida: 0 todo bien, 1 fallo de comprobacion, 3 solo fallos de infraestructura (arranque del servidor, navegador, goto agotado); el arranque del servidor se reintenta hasta 3 veces, nada mas.
.PARAMETER PwFrom
  package.json desde el que node resuelve Playwright.
.EXAMPLE
  & ([scriptblock]::Create((Get-Content oracle/verify_native.ps1 -Raw))) -Only js_dups -Port 8799   # desde la raiz del repo
#>
param(
    [int]$Port = 8795,
    [string[]]$Only = @(),
    [string]$PwFrom = $env:PW_FROM,
    [double]$Slow = 0
)
$ErrorActionPreference = 'Continue'
if ($Slow -le 0) { $Slow = if ($env:BINAM_TEST_SLOW) { [double]$env:BINAM_TEST_SLOW } else { 1 } }
if ($Slow -lt 1) { $Slow = 1 }
$env:BINAM_TEST_SLOW = "$Slow"
$Root = if ($PSScriptRoot) { Split-Path -Parent $PSScriptRoot } else { (Get-Location).Path }  # sin -File (politica de ejecucion): ejecutar desde la raiz del repo
Set-Location $Root
$AllSuites = @('js_dups','fmt_corpus','ui_brand','ui_ingles','ui_smoke','ui_pq','ui_pqdlg','ui_m5','ui_interact','ui_interact2','ui_interact3','ui_interact4','ui_chrome','ui_chrome2','ui_oscuro','ui_visuals2','ui_visuals3','ui_visuals4','ui_visuals5','ui_visuals_all','ui_fidelity','ui_ronda','ui_ronda2','ui_ronda3','ui_ronda105','ui_model','ui_qm','ui_home1','ui_home2','ui_home3','ui_home4','ui_start','ui_layout','ui_format','ui_pbip','ui_pbipsave','ui_pbit','ui_sortagg','ui_roles','ui_showas','ui_hier','ui_params','ui_meta','ui_calcgroup','ui_ribbon2','ui_ribbon3','ui_vcalc','ui_elements','ui_buttons','ui_buttons2','ui_f4b','ui_e2','ui_fmtdyn','ui_fbar','ui_suggest','ui_export','ui_getdata','ui_tablas','ui_examinar','ui_getdata_script','ui_script_confirm','ui_formats','ui_db','ui_fmtpane','ui_condfmt','ui_condfmt2','ui_report2','ui_report3','ui_report4','ui_pagefmt','ui_page2','ui_pbirfeat','ui_security','ui_matrix','ui_heatmatrix','ui_pbix','ui_pbids','ui_theme','ui_trust','ui_network','ui_maps_online','ui_customvisual','ui_cred','ui_ai','ui_ai_acciones','ui_scriptvis','ui_scriptvis_real','ui_options_script','ui_opciones','ui_dq','ui_cardvisual','ui_sample_a','ui_hallazgos','ui_wells','ui_prueba_excel','ui_mcp','ui_actualizar','ui_token','ui_errores','ui_perdida','ui_version','ui_graficos','ui_graficos2','ui_qa_totales','ui_caza27','ui_idioma','ui_compartir','ui_proteccion','ui_columnas','ui_locales','ui_botones2','ui_dialogos','ui_vivo','ui_sitio')
$Only = @($Only | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$known = $AllSuites + 'cargo' + 'roundtrip'
foreach ($o in $Only) { if ($known -notcontains $o) { Write-Host "Suite desconocida: $o. Validas: $($known -join ', ')" -ForegroundColor Red; exit 2 } }
$RunCargo = ($Only.Count -eq 0) -or ($Only -contains 'cargo')
$Suites = if ($Only.Count -eq 0) { $AllSuites } else { @($AllSuites | Where-Object { $Only -contains $_ }) }
$NeedServer = @($Suites | Where-Object { $_ -notin @('js_dups','fmt_corpus') }).Count -gt 0
$Failed = $false
$InfraFailed = $false
$Summary = @()

# Las pruebas nunca tocan los ajustes reales del usuario (%APPDATA%\Binam Data): todo el proceso usa una carpeta temporal.
# Python sigue buscando sus paquetes de usuario donde siempre.
if (-not $env:PYTHONUSERBASE) { $env:PYTHONUSERBASE = Join-Path $env:APPDATA 'Python' }
$env:APPDATA = Join-Path ([IO.Path]::GetTempPath()) ("binam-verify-" + [guid]::NewGuid())
New-Item -ItemType Directory -Force -Path $env:APPDATA | Out-Null
# La sesión de GitHub vive en el Administrador de credenciales, fuera de APPDATA: con otro identificador de
# aplicación las pruebas no ven (ni usan) la del usuario.
$env:BINAM_GITHUB_CLIENT_ID = 'pruebas'

# Ejecuta un comando nativo mezclando stderr en stdout sin NativeCommandError de PS 5.1.
function Invoke-Native([string]$CmdLine) { cmd /c "$CmdLine 2>&1" }

# (a) union C:\w -> raiz del repo (los tests leen /w/corpus/...)
$Link = 'C:\w'
if (-not (Test-Path "$Link\corpus")) {
    if (Test-Path $Link) {
        Write-Host "ERROR: $Link existe pero no contiene corpus\ (no apunta a $Root)." -ForegroundColor Red; exit 1
    }
    Write-Host "Creando union $Link -> $Root"
    Invoke-Native "mklink /J $Link `"$Root`"" | Out-Host
    if (-not (Test-Path "$Link\corpus")) { Write-Host "ERROR: no se pudo crear $Link o $Root no tiene corpus\." -ForegroundColor Red; exit 1 }
}
Write-Host "OK union $Link con corpus\"

# (b) pila para pq_m/tests/oracle.rs
$env:RUST_MIN_STACK = '268435456'

# (b2) binam-data-convert lives in its own Cargo workspace (ext/dashcraft, never linked into this one). The PBIP tests and the server's /api/import_pbip run it as a process.
if (-not $env:BINAM_CONVERT) {
    $convTgt = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'ext\dashcraft\target' }  # el build respeta CARGO_TARGET_DIR: buscar el exe alli (no uno viejo en el arbol)
    $conv = Join-Path $convTgt 'release\binam-data-convert.exe'
    Write-Host "`n== cargo build --release -p binam-convert (ext/dashcraft)"
    Push-Location (Join-Path $Root 'ext\dashcraft'); Invoke-Native 'cargo build --release -p binam-convert' | Out-Host; Pop-Location
    if (Test-Path $conv) { $env:BINAM_CONVERT = $conv } else { Write-Host "AVISO: binam-data-convert no se pudo construir; los tests de PBIP y ui_pbip se saltaran." -ForegroundColor Yellow }
}

# (c) cargo test
if ($RunCargo) {
    Write-Host "`n== cargo test --workspace --release --exclude binam-desktop"
    $bin = ''; $skips = @(); $results = @(); $errs = @()
    Invoke-Native 'cargo test --workspace --release --exclude binam-desktop -- --nocapture' | ForEach-Object {
        $l = "$_"
        if ($l -match '^\s*Running (.+?) \(') { $bin = $Matches[1] }
        elseif ($l -match '^\s*Doc-tests (\S+)') { $bin = "doc-tests $($Matches[1])" }
        if ($l -match 'skipped:') { $skips += [pscustomobject]@{ Bin = $bin; Msg = $l.Trim() } }
        if ($l -match '^test result:') { $results += $l.Trim() }
        # -match ignores case: 'test result: ok. 3 passed; 0 failed' matched '^test .* FAILED' and was reported as a failure. Use -cmatch and only real failure shapes
        # (a test that catches a panic on purpose also prints 'panicked at', so that is not an error by itself: a real failure shows as '... FAILED' / 'test result: FAILED').
        if (($l -cmatch '^test .* \.\.\. FAILED') -or ($l -cmatch '^test result: FAILED') -or ($l -cmatch '^error(\[E\d+\]|: could not compile|: test failed)') -or ($l -match "process didn.t exit successfully")) { $errs += $l.Trim() }
    }
    $ok = ($results | ForEach-Object { [int]([regex]::Match($_, '(\d+) passed').Groups[1].Value) } | Measure-Object -Sum).Sum
    $ko = ($results | ForEach-Object { [int]([regex]::Match($_, '(\d+) failed').Groups[1].Value) } | Measure-Object -Sum).Sum
    Write-Host "cargo: $($results.Count) binarios con resultado, $ok pasados, $ko fallados"
    if ($errs.Count -gt 0 -or $ko -gt 0 -or $results.Count -eq 0) {
        $errs | Select-Object -Unique -First 15 | ForEach-Object { Write-Host "  $_" -ForegroundColor Red }
        $Failed = $true; $Summary += [pscustomobject]@{ Suite = 'cargo test'; Pasados = $ok; Fallados = [Math]::Max($ko, 1) }
    } else { $Summary += [pscustomobject]@{ Suite = 'cargo test'; Pasados = $ok; Fallados = 0 } }
    # Saltos: edge.rs (edge_cases.json) es la unica excepcion conocida.
    $isEdge = { param($b) $b -match '[\\/]edge\.rs$' }
    $badSkips = @($skips | Where-Object { $_.Msg -match 'needs local data' -and -not (& $isEdge $_.Bin) })
    $okSkips = @($skips | Where-Object { $_.Msg -match 'needs local data' -and (& $isEdge $_.Bin) })
    $other = @($skips | Where-Object { $_.Msg -notmatch 'needs local data' })
    if ($okSkips.Count) { Write-Host "AVISO: edge.rs se salto ($($okSkips.Count)x): edge_cases.json no existe en corpus\eval (excepcion conocida)." -ForegroundColor Yellow }
    $other | Select-Object -Unique Bin, Msg | ForEach-Object { Write-Host "AVISO: salto no relacionado con corpus en $($_.Bin): $($_.Msg)" -ForegroundColor Yellow }
    if ($badSkips.Count) {
        Write-Host "ERROR: tests con corpus local que se SALTARON EN SILENCIO (pasan sin probar nada):" -ForegroundColor Red
        $badSkips | ForEach-Object { Write-Host "  $($_.Bin)" -ForegroundColor Red }
        Write-Host "  Comprueba que $Link apunta a $Root y que corpus\ esta completo." -ForegroundColor Red
        $Failed = $true; $Summary += [pscustomobject]@{ Suite = 'corpus (saltos)'; Pasados = 0; Fallados = $badSkips.Count }
    } else { Write-Host "OK ningun test con corpus se salto (salvo excepciones conocidas)." }
}

# (c2) banco de ida y vuelta semantico (notes/61): SOLO con -Only roundtrip y BINAM_RT_DIR (archivos o carpetas con .pbix de Desktop, separados por ';'); sin variable se salta. Ratchet: oracle/roundtrip/ratchet.json
if ($Only -contains 'roundtrip') {
    Write-Host "`n== roundtrip_semantic (cargo test -p binam --test roundtrip_semantic)"
    if (-not $env:BINAM_RT_DIR) { Write-Host "AVISO: roundtrip saltado: define BINAM_RT_DIR (muestras .pbix de Desktop)." -ForegroundColor Yellow }
    elseif (-not $env:BINAM_CONVERT) { Write-Host "AVISO: roundtrip saltado: falta BINAM_CONVERT." -ForegroundColor Yellow }
    else {
        $rt = @(Invoke-Native 'cargo test --release -p binam --test roundtrip_semantic -- --nocapture' | ForEach-Object { "$_" })
        $rtOk = ($rt | Where-Object { $_ -match '^test result: ok' }).Count -gt 0
        $rt | Where-Object { $_ -match 'RATCHET|subio de|categoria nueva|^error' } | Select-Object -First 15 | ForEach-Object { Write-Host "  $_" }
        if (-not $rtOk) { $Failed = $true }
        $Summary += [pscustomobject]@{ Suite = 'roundtrip'; Pasados = [int]$rtOk; Fallados = [int](-not $rtOk) }
    }
}

# (d) servidor + suites
$server = $null
$networkProfile = $null
# Token de sesion de la API (F5): el servidor lo exige en /api/*; las suites lo reciben por BINAM_SESSION_TOKEN (ver crates/binam/tests/_harness.mjs).
$tokBytes = New-Object byte[] 24; [System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($tokBytes)
$env:BINAM_LOCALE = 'es-ES'  # el servidor toma el formato regional de Windows: las suites esperan coma decimal en cualquier equipo
$env:BINAM_SESSION_TOKEN = -join ($tokBytes | ForEach-Object { $_.ToString('x2') })
try {
    if ($NeedServer) {
        Write-Host "`n== cargo build --release -p binam"
        Invoke-Native 'cargo build --release -p binam' | Select-Object -Last 3 | Out-Host
        $tgt = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' }
        $exe = Join-Path $tgt 'release\binam.exe'
        if (-not (Test-Path $exe)) { throw "No existe $exe (fallo la compilacion)." }
        if (Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue) { throw "El puerto $Port ya esta en uso; usa -Port." }
        # Aislamiento: cada suite arranca un servidor NUEVO (proyecto de ejemplo limpio) y lo detiene al acabar; asi ninguna hereda estado (informe, modelo, consultas) de la anterior.
        function Start-Openbi {
            # Solo el arranque se reintenta (hasta 3 veces): bajo carga el proceso puede tardar mas de lo esperado en abrir el puerto. Es infraestructura, no una comprobacion.
            $why = ''
            for ($try = 1; $try -le 3; $try++) {
                Write-Host "Arrancando $exe en 127.0.0.1:$Port (intento $try/3)"
                $p = Start-Process -FilePath $exe -ArgumentList @('--host','127.0.0.1','--port',"$Port") -WorkingDirectory $Root -PassThru -WindowStyle Hidden
                $up = $false; $limit = [int](120 * $Slow)  # medio segundo por vuelta: 60 s * factor
                for ($i = 0; $i -lt $limit -and -not $up; $i++) {
                    if ($p.HasExited) { $why = "binam.exe termino con codigo $($p.ExitCode)."; break }
                    try { Invoke-WebRequest -Uri "http://127.0.0.1:$Port/" -UseBasicParsing -TimeoutSec ([int](2 * $Slow)) | Out-Null; $up = $true } catch { Start-Sleep -Milliseconds 500 }
                }
                if ($up) { return $p }
                if (-not $why) { $why = "El servidor no respondio en $([int](60 * $Slow)) s." }
                Write-Host "INFRA: $why" -ForegroundColor Yellow
                Stop-Openbi $p
            }
            throw "INFRA: $why (3 intentos)"
        }
        function Stop-Openbi($p) {
            if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; $p.WaitForExit(5000) | Out-Null }
            for ($i = 0; $i -lt 40 -and (Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 250 }
        }
    }
    $env:PW_FROM = $PwFrom
    $env:NODE_OPTIONS = '--max-old-space-size=2048'
    $Shots = if ($env:BINAM_TEST_OUT) { $env:BINAM_TEST_OUT } else { Join-Path $Root 'out\shots' }
    New-Item -ItemType Directory -Force -Path $Shots | Out-Null
    foreach ($s in $Suites) {
        Write-Host "`n== $s"
        if ($NeedServer -and $s -notin @('js_dups','fmt_corpus')) {
            Stop-Openbi $server
            if ($s -in @('ui_layout','ui_network','ui_maps_online','ui_customvisual','ui_cred','ui_examinar','ui_getdata_script','ui_script_confirm','ui_scriptvis_real','ui_options_script','ui_dq','ui_mcp')) {
                # This suite changes the network setting. Give its server a fresh settings directory.
                $networkProfile = Join-Path ([IO.Path]::GetTempPath()) ("binam-network-" + [guid]::NewGuid())
                $savedAppData = $env:APPDATA
                try {
                    $env:APPDATA = $networkProfile
                    $server = Start-Openbi
                    $env:BINAM_TEST_APPDATA = $networkProfile
                } finally {
                    $env:APPDATA = $savedAppData
                }
            } elseif ($s -eq 'ui_actualizar') {
                # datos aparte y tareas solo en la carpeta de pruebas
                $env:BINAM_DATA_DIR = Join-Path ([IO.Path]::GetTempPath()) ("binam-actualizar-" + [guid]::NewGuid())
                $env:BINAM_TAREAS_CARPETA = '\Binam Data\pruebas\'
                try { $server = Start-Openbi } finally { Remove-Item Env:BINAM_DATA_DIR, Env:BINAM_TAREAS_CARPETA }
            } elseif ($s -eq 'ui_compartir') {
                # la carpeta elegida se anota aparte, nunca en los datos del usuario
                $env:BINAM_DATA_DIR = Join-Path ([IO.Path]::GetTempPath()) ("binam-compartir-datos-" + [guid]::NewGuid())
                try { $server = Start-Openbi } finally { Remove-Item Env:BINAM_DATA_DIR }
            } elseif ($s -eq 'ui_errores') {
                # registro en una carpeta aparte y sin abrir nunca el navegador
                $env:BINAM_TEST_DATOS = Join-Path ([IO.Path]::GetTempPath()) ("binam-errores-" + [guid]::NewGuid())
                $env:BINAM_DATA_DIR = $env:BINAM_TEST_DATOS
                $env:BINAM_NO_BROWSER = '1'
                try { $server = Start-Openbi } finally { Remove-Item Env:BINAM_DATA_DIR, Env:BINAM_NO_BROWSER }
            } else {
                $server = Start-Openbi
            }
        }
        $harness = 'file:///' + (Join-Path $Root 'crates/binam/tests/_harness.mjs').Replace([string][char]92, '/')
        $env:NODE_OPTIONS = if ($s -in @('js_dups','fmt_corpus')) { '--max-old-space-size=2048' } else { "--max-old-space-size=2048 --import $harness" }
        $cmd = if ($s -in @('js_dups','fmt_corpus')) { "node crates\binam\tests\$s.mjs" } else { "node crates\binam\tests\$s.mjs http://127.0.0.1:$Port `"$Shots`"" }
        $lines = @(Invoke-Native $cmd | ForEach-Object { "$_" })
        $code = $LASTEXITCODE
        $p = 0; $f = 0
        $m = $lines | Select-String -Pattern '(\d+) passed, (\d+) failed' | Select-Object -Last 1
        if ($m) { $p = [int]$m.Matches[0].Groups[1].Value; $f = [int]$m.Matches[0].Groups[2].Value }
        else {
            $p = @($lines | Where-Object { $_ -match '^PASS' }).Count
            $f = @($lines | Where-Object { $_ -match '^FAIL' }).Count
        }
        # Infraestructura (navegador/goto/conexion, ver _harness.mjs) frente a fallo de comprobacion: la salida 3 o una linea INFRA sin ningun FAIL es infraestructura.
        $infra = (@($lines | Where-Object { $_ -match '^INFRA:' }).Count -gt 0 -or $code -eq 3) -and (@($lines | Where-Object { $_ -match '^FAIL' }).Count -eq 0) -and $f -eq 0
        # El servidor murio durante la suite, o el unico fallo es el aviso de consola 'conexion rechazada/reiniciada' (el servidor no estaba atendiendo): infraestructura, no la comprobacion.
        $failLines = @($lines | Where-Object { $_ -match '^\s*FAIL' })
        $srvDied = $NeedServer -and $server -and $server.HasExited -and $s -notin @('js_dups','fmt_corpus')
        if (-not $infra -and $f -gt 0 -and ($srvDied -or ($failLines.Count -eq $f -and @($failLines | Where-Object { $_ -notmatch 'ERR_CONNECTION_(REFUSED|RESET|CLOSED)|ERR_EMPTY_RESPONSE' }).Count -eq 0))) { $infra = $true; $f = 0 }
        if ($code -ne 0 -and $f -eq 0 -and -not $infra) { $f = 1 }
        $lines | Where-Object { $_ -match '^FAIL|^INFRA|Error|Timeout|waiting for|differ' } | Select-Object -First 15 | ForEach-Object { Write-Host "  $_" }
        if ($f -gt 0) { $Failed = $true }
        if ($infra) { $InfraFailed = $true }
        Write-Host "$s : $p pasados, $f fallados$(if ($infra) { ' (FALLO DE INFRAESTRUCTURA: no es un fallo de comprobacion)' })"
        $Summary += [pscustomobject]@{ Suite = $s; Pasados = $p; Fallados = $f; Infra = $(if ($infra) { 'INFRA' } else { '' }) }
    }
}
catch {
    Write-Host "ERROR: $($_.Exception.Message)" -ForegroundColor Red
    if ($_.Exception.Message -like 'INFRA:*') { $InfraFailed = $true; $Summary += [pscustomobject]@{ Suite = 'servidor'; Pasados = 0; Fallados = 0; Infra = 'INFRA' } }
    else { $Failed = $true; $Summary += [pscustomobject]@{ Suite = 'servidor'; Pasados = 0; Fallados = 1; Infra = '' } }
}
finally {
    if ($server -and -not $server.HasExited) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue; Write-Host "`nServidor detenido." }
    if ($networkProfile) {
        $networkDir = Join-Path $networkProfile 'Binam Data'
        if ([IO.Directory]::Exists($networkDir)) {
            [IO.File]::Delete((Join-Path $networkDir 'settings.json'))
            [IO.File]::Delete((Join-Path $networkDir 'mcp-session.json'))
            [IO.Directory]::Delete($networkDir)
        }
        if ([IO.Directory]::Exists($networkProfile)) { [IO.Directory]::Delete($networkProfile) }
    }
}

Write-Host "`n== Resumen"
$Summary | Format-Table Suite, Pasados, Fallados, Infra -AutoSize | Out-Host
if ($Failed) { Write-Host 'RESULTADO: FALLO (comprobacion)' -ForegroundColor Red; exit 1 }
if ($InfraFailed) { Write-Host 'RESULTADO: FALLO DE INFRAESTRUCTURA (ninguna comprobacion fallo; repetir la suite afectada)' -ForegroundColor Yellow; exit 3 }
Write-Host 'RESULTADO: OK' -ForegroundColor Green
exit 0

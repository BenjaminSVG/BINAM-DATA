[CmdletBinding()]
param([string]$Destino = 'D:\BINAM-publico')

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = Split-Path $PSScriptRoot -Parent
$destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destino)
$excluded = '^(?:docs/(?:HANDOFF\.md$|GUIAS-PENDIENTE\.md$|notes/|PLAN-)|(?:CLAUDE\.md|AGENTS\.md|err\.txt|dbg_load\.mjs|nul)$|(?:replica|notes|\.claude)/)'
if (Test-Path -LiteralPath $destination) {
    throw 'El destino ya existe. Indica una carpeta nueva.'
}
$archive = Join-Path (Split-Path $destination -Parent) ("binam-" + [guid]::NewGuid() + '.zip')
$null = New-Item -ItemType Directory -Path $destination
try {
    & git -C $root archive --format=zip -o $archive HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Falló git archive HEAD.' }
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        foreach ($entry in $zip.Entries) {
            if (!$entry.Name -or $entry.FullName -match $excluded) { continue }
            $target = Join-Path $destination $entry.FullName
            $null = [IO.Directory]::CreateDirectory((Split-Path $target -Parent))
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $target)
        }
    } finally {
        $zip.Dispose()
    }
} finally {
    if (Test-Path -LiteralPath $archive) { Remove-Item -LiteralPath $archive }
}

# Los nombres se dividen para que el detector pueda auditarse a sí mismo.
$names = @(
    ('hos' + 'pify'), ('retail[_ ]' + 'global'), ('retail[_ ]' + '(?:proyecto|desktop)'),
    ('retail-analysis-' + 'sample'), ('ej' + '1datos'), ('\bej' + '1\b'),
    ('medidas' + '_dax(?=[.\s:])'), ('COVID-19 US ' + 'Tracking Sample'),
    ('Power BI For ' + 'Everyone'), ('Yara ' + 'Martinez'), ('(?-i:\bRESUEL' + 'TO\b)')
) -join '|'
$rules = [ordered]@{
    'ruta de perfil' = '(?:[a-z]:[/\\]+users[/\\]+(?!(?:ana|nombre)\b)[\w.-]+|/(?:home|Users)/(?!(?:ana|nombre)/)[\w.-]+/)'
    'correo' = '(?<![a-z0-9.!#$%&*+/=?^_~-])[a-z0-9.!#$%&*+/=?^_~-]{1,64}@(?!(?:example\.(?:com|org|net|test)|contoso\.com|[\w.-]+\.(?:invalid|example)|[1-9]x\d*\.(?:png|jpg|webp))\b)[a-z0-9.-]{1,253}\.[a-z]{2,24}'
    'clave o token' = '-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----|\b(?:gh[pousr]_[a-z0-9]{30,}|github_pat_[a-z0-9_]{30,}|AKIA[A-Z0-9]{16}|AIza[a-z0-9_-]{35}|sk-(?:proj-)?[a-z0-9_-]{24,}|xox[baprs]-[a-z0-9-]{16,}|eyJ[a-z0-9_-]{8,}\.eyJ[a-z0-9_-]{8,}\.[a-z0-9_-]{10,})\b'
    'credencial literal' = '\b(?:password|passwd|pwd|api[_-]?key|client[_-]?secret)\s*[:=]\s*["'']?(?=[a-z0-9_!@#$%^&*-]{12,}["'';\s]|[a-z0-9_!@#$%^&*-]{12,}$)[a-z0-9_!@#$%^&*-]*[0-9!@#$%^&*][a-z0-9_!@#$%^&*-]*'
    'nombre de informe' = $names
}
# Los píxeles comprimidos (IDAT) son bytes al azar que a veces "coinciden" con una regla: se revisa todo lo demás,
# incluidos los bloques de texto y metadatos.
function Read-PngSinPixeles([byte[]]$b) {
    $texto = New-Object Text.StringBuilder
    $i = 8
    while ($i + 8 -le $b.Length) {
        $n = ([int64]$b[$i] -shl 24) -bor ([int64]$b[$i + 1] -shl 16) -bor ([int64]$b[$i + 2] -shl 8) -bor [int64]$b[$i + 3]
        $tipo = [Text.Encoding]::ASCII.GetString($b, $i + 4, 4)
        if ($tipo -ne 'IDAT') {
            $largo = [int][Math]::Min($n, $b.Length - $i - 8)
            $null = $texto.Append($tipo).Append(' ').AppendLine([Text.Encoding]::UTF8.GetString($b, $i + 8, $largo))
        }
        $i += 12 + $n
    }
    # datos añadidos tras el final de la imagen
    if ($i -lt $b.Length) { $null = $texto.Append([Text.Encoding]::UTF8.GetString($b, $i, $b.Length - $i)) }
    $texto.ToString()
}

function Test-Reglas([string]$Nombre, [string]$Texto) {
    $search = $Texto.Replace([string][char]0, '')
    foreach ($rule in $rules.GetEnumerator()) {
        # los textos de licencias de terceros incluyen los correos de sus autores: atribucion que no se puede quitar
        if ($rule.Key -eq 'correo' -and $Nombre -eq 'THIRD_PARTY_NOTICES.md') { continue }
        if ($Nombre -match $rule.Value -or $search -match $rule.Value) {
            Write-Warning "$Nombre | $($rule.Key)"
            $findings.n++
        }
    }
}

# Revisa las entradas de cualquier ZIP (xlsx, pbix, .binam...), tambien anidados. Lo que no se puede abrir se rechaza.
function Test-Comprimido([string]$Nombre, [byte[]]$b) {
    if ($b.Length -lt 4) { return }
    $magic = [BitConverter]::ToString($b, 0, 4)
    if ($magic -match '^(?:1F-8B|37-7A-BC-AF|52-61-72-21|FD-37-7A-58)') {
        Write-Warning "$Nombre | comprimido no revisable"
        $findings.n++
        return
    }
    # DataMashup de un .pbix: cabecera de 8 bytes y despues el ZIP
    $start = 0
    if ($b.Length -gt 12 -and [BitConverter]::ToString($b, 8, 4) -eq '50-4B-03-04') { $start = 8 }
    elseif ($magic -notmatch '^50-4B-(?:03-04|05-06)') {
        if ($Nombre -match '\.(?:zip|xlsx|xlsm|docx|pptx|pbix|pbit|nupkg|jar)$') {
            Write-Warning "$Nombre | ZIP no legible"
            $findings.n++
        }
        return
    }
    try {
        $memory = New-Object IO.MemoryStream($b, $start, ($b.Length - $start))
        $zip = New-Object IO.Compression.ZipArchive($memory, [IO.Compression.ZipArchiveMode]::Read)
        foreach ($entry in $zip.Entries) {
            $inner = "$Nombre!$($entry.FullName)"
            $out = New-Object IO.MemoryStream
            $stream = $entry.Open()
            try { $stream.CopyTo($out) } finally { $stream.Dispose() }
            $bytes = $out.ToArray()
            $text = if ($entry.Name -like '*.png') { Read-PngSinPixeles $bytes } else { [Text.Encoding]::UTF8.GetString($bytes) }
            Test-Reglas $inner $text
            Test-Comprimido $inner $bytes
        }
    } catch {
        Write-Warning "$Nombre | ZIP no legible"
        $findings.n++
    }
}

$linkPattern = [regex]'\]\(\s*(?:<(?<path>[^>]+)>|(?<path>[^)\s]+))'
$findings = @{ n = 0 }
foreach ($file in Get-ChildItem -LiteralPath $destination -File -Recurse -Force) {
    $relative = $file.FullName.Substring($destination.TrimEnd('\', '/').Length + 1).Replace('\', '/')
    $bytes = [IO.File]::ReadAllBytes($file.FullName)
    $content = if ($file.Extension -eq '.png') { Read-PngSinPixeles $bytes } else { [IO.File]::ReadAllText($file.FullName) }
    Test-Reglas $relative $content
    Test-Comprimido $relative $bytes
    if ($file.Extension -eq '.md') {
        foreach ($link in $linkPattern.Matches($content)) {
            $path = $link.Groups['path'].Value
            if ($path -match '^(?:#|[a-z][a-z0-9+.-]*:|//)') { continue }
            $path = [Uri]::UnescapeDataString(($path -split '[#?]', 2)[0])
            $target = if ($path.StartsWith('/')) {
                Join-Path $destination $path.TrimStart('/')
            } else {
                Join-Path $file.DirectoryName $path
            }
            if (-not (Test-Path -LiteralPath $target -ErrorAction SilentlyContinue)) {
                Write-Warning "$relative | enlace local roto: $path"
                $findings.n++
            }
        }
    }
    if ($relative -match '(?:^|/)tests?/|^oracle/verify_|^\.github/workflows/') {
        $dependency = '(?:^|["''\s./\\])(?:docs[/\\]+(?:HANDOFF\.md|notes[/\\]|PLAN-)|notes[/\\]|replica[/\\]|\.claude[/\\]|(?:AGENTS|CLAUDE)\.md|dbg_load\.mjs|err\.txt)'
        if ($content -match $dependency) {
            Write-Warning "$relative | referencia de prueba a material excluido. Revisa si se usa durante la ejecución."
        }
    }
}
if ($findings.n) {
    throw "La auditoría encontró $($findings.n) coincidencias. Revisa la copia en $destination."
}
Write-Output "Copia verificada en $destination"

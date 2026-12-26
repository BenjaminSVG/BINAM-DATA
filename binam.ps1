# Starts Binam Data in Docker and opens it in the browser.   Usage:  .\binam.ps1 [-Port 8787] [-Rebuild]
param([int]$Port = 8787, [switch]$Rebuild)
Set-Location $PSScriptRoot

docker info *> $null
if ($LASTEXITCODE -ne 0) { Write-Host "Docker no esta en marcha. Abre Docker Desktop y vuelve a intentarlo." -ForegroundColor Red; exit 1 }

$image = docker images -q binam
if ($Rebuild -or -not $image) {
    docker build -t binam .
    if ($LASTEXITCODE -ne 0) { Write-Host "Fallo la compilacion." -ForegroundColor Red; exit 1 }
}
if (docker ps -aq --filter "name=^binam$") { docker rm -f binam *> $null }
docker run -d --name binam -p "${Port}:8787" binam *> $null
if ($LASTEXITCODE -ne 0) { Write-Host "No se pudo arrancar Binam Data (puerto $Port ocupado?)." -ForegroundColor Red; exit 1 }

Start-Sleep -Seconds 2
Start-Process "http://localhost:$Port"
Write-Host "Binam Data en http://localhost:$Port   (detener: docker rm -f binam)"

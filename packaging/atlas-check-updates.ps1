$ErrorActionPreference = 'Stop'
$updater = Join-Path $PSScriptRoot 'atlas-update.exe'
$base = 'https://github.com/yexg08/Atlas/releases/latest/download'
$directory = Join-Path $env:LOCALAPPDATA ('Atlas\Updates\' + [guid]::NewGuid().ToString('N'))

try {
    New-Item -ItemType Directory -Path $directory | Out-Null
    $manifest = Join-Path $directory 'manifest.json'
    $signature = Join-Path $directory 'manifest.sig'
    Write-Host 'Buscando una version firmada de Atlas...'
    Invoke-WebRequest -UseBasicParsing -Uri "$base/manifest.json" -OutFile $manifest -TimeoutSec 30
    Invoke-WebRequest -UseBasicParsing -Uri "$base/manifest.sig" -OutFile $signature -TimeoutSec 30
    $result = & $updater inspect-installed $manifest $signature
    if ($LASTEXITCODE -ne 0) { throw 'No hay una version superior verificable.' }
    $release = $result | ConvertFrom-Json
    if ($release.file -notmatch '^Atlas-[a-zA-Z0-9._-]+\.exe$' -or $release.size -gt 1GB) { throw 'Paquete de actualizacion inesperado.' }
    Write-Host "Actualizacion disponible: Atlas $($release.version)"
    if ((Read-Host 'Descargar e instalar? (s/N)') -notmatch '^[sS]$') { return }
    $package = Join-Path $directory $release.file
    Invoke-WebRequest -UseBasicParsing -Uri "$base/$($release.file)" -OutFile $package -TimeoutSec 600
    & $updater verify-installed $manifest $signature $directory
    if ($LASTEXITCODE -ne 0) { throw 'La integridad del instalador no coincide.' }
    Write-Host 'Cierre Atlas, el Dock, Archivos y Sistema antes de continuar.'
    if ((Read-Host 'Iniciar el instalador verificado? (s/N)') -notmatch '^[sS]$') { return }
    & $updater apply-installed $manifest $signature $directory
    if ($LASTEXITCODE -ne 0) { throw 'La actualizacion no ha finalizado.' }
    Write-Host 'Actualizacion completada.'
} catch {
    Write-Host "No se pudo actualizar Atlas. $($_.Exception.Message)"
} finally {
    if (Test-Path -LiteralPath $directory) {
        foreach ($name in @('manifest.json','manifest.sig')) {
            $file = Join-Path $directory $name
            if (Test-Path -LiteralPath $file -PathType Leaf) { Remove-Item -LiteralPath $file -ErrorAction SilentlyContinue }
        }
        if ($package -and (Test-Path -LiteralPath $package -PathType Leaf)) { Remove-Item -LiteralPath $package -ErrorAction SilentlyContinue }
        try { [IO.Directory]::Delete($directory, $false) } catch { }
    }
    Read-Host 'Pulsa Entrar para cerrar' | Out-Null
}

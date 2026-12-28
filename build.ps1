param(
    [ValidateSet('check', 'build')][string]$Action = 'check',
    [switch]$Release,
    [hashtable]$TargetDirectories = @{},
    [switch]$StageOnly
)

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$profile = if ($Release) { 'release' } else { 'debug' }
$flags = if ($Release) { @('--release') } else { @() }
$buildRoot = Join-Path $root 'build'

function Get-AtlasTarget([string]$Component) {
    if ($TargetDirectories.ContainsKey($Component)) {
        $target = $TargetDirectories[$Component]
        if (-not [IO.Path]::IsPathRooted($target)) { $target = Join-Path $root $target }
        return [IO.Path]::GetFullPath($target)
    }
    return Join-Path $buildRoot $Component
}

function Invoke-AtlasCargo([string]$Component, [string[]]$Arguments, [string]$Operation = $Action) {
    $manifest = Join-Path $root "$Component\Cargo.toml"
    $target = Get-AtlasTarget $Component
    Push-Location (Join-Path $root $Component)
    try {
        & cargo $Operation --manifest-path $manifest --target-dir $target --locked @flags @Arguments
        if ($LASTEXITCODE -ne 0) { throw "Cargo failed in $Component ($LASTEXITCODE)" }
    } finally { Pop-Location }
}

if ($StageOnly -and $Action -ne 'build') { throw 'StageOnly requires Action build' }
if (-not $StageOnly) {
    Invoke-AtlasCargo 'atlas-runtime' @()
    Invoke-AtlasCargo 'rustyfiles' @('-p', 'rf-app', '-p', 'rf-elevate', '-p', 'rf-dialog', '-p', 'rf-shellguard', '-p', 'rf-launcher')
    if ($Release) { Invoke-AtlasCargo 'argus' @('-p', 'argus-service', '--bins') 'build' }
    Invoke-AtlasCargo 'argus' @('-p', 'argus', '--bin', 'argus')
    Invoke-AtlasCargo 'clips' @('-p', 'clips-recorder')
    Invoke-AtlasCargo 'updater' @()
}

if ($Action -eq 'check') { return }

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss-fff'
$destination = Join-Path $root "dist\Atlas-$profile-$stamp"
New-Item -ItemType Directory -Path $destination -ErrorAction Stop | Out-Null

$bins = @{
    rustyfiles = @('atlas.exe','atlas-clips.exe','rustyfiles.exe','directlook.exe','rustyfiles-elevated.exe','rustyfiles-shellguard.exe','rustyfiles-launcher.exe','rustyfiles-open.exe','rustyfiles_dialog.dll')
    argus = @('argus.exe')
    clips = @('atlas-clips-recorder.exe')
    updater = @('atlas-update.exe','atlas-updater.exe')
}
foreach ($component in $bins.Keys) {
    foreach ($name in $bins[$component]) {
        $file = Join-Path (Get-AtlasTarget $component) "$profile\$name"
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing required binary $name" }
        Copy-Item -LiteralPath $file -Destination $destination
    }
}
Copy-Item -LiteralPath (Join-Path $root 'argus\LICENSE') -Destination (Join-Path $destination 'LICENSE-Argus.txt')
Copy-Item -LiteralPath (Join-Path $root 'rustyfiles\LICENSE') -Destination (Join-Path $destination 'LICENSE-RustyFiles.txt')
Copy-Item -LiteralPath (Join-Path $root 'packaging\licenses\spotifast-MIT.txt') -Destination (Join-Path $destination 'LICENSE-Spotifast.txt')
Copy-Item -LiteralPath (Join-Path $root 'README.md') -Destination $destination
Copy-Item -LiteralPath (Join-Path $root 'argus\THIRD-PARTY-NOTICES.txt') -Destination $destination
# los iconos del centro de control son Heroicons (MIT exige acompanar la licencia)
Add-Content -LiteralPath (Join-Path $destination 'THIRD-PARTY-NOTICES.txt') -Encoding utf8 -Value (@('', 'Heroicons (centro de control de Atlas)', '') + (Get-Content -LiteralPath (Join-Path $root 'branding\heroicons\LICENSE.txt')))
# lo que usa Atlas Clips y no esta en la lista de arriba
Add-Content -LiteralPath (Join-Path $destination 'THIRD-PARTY-NOTICES.txt') -Encoding utf8 -Value @('', 'Atlas Clips', '', '  toml_parser 1.1.7 (MIT OR Apache-2.0) https://github.com/toml-rs/toml', '  toml_writer 1.2.0 (MIT OR Apache-2.0) https://github.com/toml-rs/toml')
Get-ChildItem -LiteralPath $destination -File | Sort-Object Name | ForEach-Object {
    [pscustomobject]@{ file = $_.Name; size = $_.Length; sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant() }
} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $destination 'SHA256.json') -Encoding utf8
Write-Host "Atlas bundle: $destination"

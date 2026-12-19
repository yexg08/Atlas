param(
    [Parameter(Mandatory)][string]$Bundle,
    [Parameter(Mandatory)][string]$MakeNsis,
    [string]$Version = '0.1.0',
    [switch]$Unsigned,
    [string]$SignTool,
    [string]$CodeSigningCertificateThumbprint
)

$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Expected a numeric Atlas version' }
if (($SignTool -and -not $CodeSigningCertificateThumbprint) -or ($CodeSigningCertificateThumbprint -and -not $SignTool)) { throw 'Supply both SignTool and certificate thumbprint' }
$Bundle = (Resolve-Path -LiteralPath $Bundle).Path
$MakeNsis = (Resolve-Path -LiteralPath $MakeNsis).Path
$root = Split-Path -Parent $PSScriptRoot
$output = Join-Path $root ('dist\Atlas-' + $Version + '-installer-' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
New-Item -ItemType Directory -Path $output | Out-Null

$manifest = Get-Content -LiteralPath (Join-Path $Bundle 'SHA256.json') -Raw | ConvertFrom-Json
foreach ($entry in $manifest) {
    if ($entry.file -ne [IO.Path]::GetFileName($entry.file)) { throw 'Invalid bundle file name' }
    $file = Join-Path $Bundle $entry.file
    $item = Get-Item -LiteralPath $file
    if ($item.Length -ne $entry.size -or (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant() -ne $entry.sha256) { throw "Bundle integrity mismatch: $($entry.file)" }
}

if ($SignTool) {
    $signedBundle = Join-Path $output 'signed-bundle'
    New-Item -ItemType Directory -Path $signedBundle | Out-Null
    foreach ($entry in $manifest) {
        $source = Join-Path $Bundle $entry.file
        $destination = Join-Path $signedBundle $entry.file
        Copy-Item -LiteralPath $source -Destination $destination
        if ([IO.Path]::GetExtension($destination) -in @('.exe','.dll')) {
            & $SignTool sign /sha1 $CodeSigningCertificateThumbprint /fd SHA256 /tr 'http://timestamp.digicert.com' /td SHA256 $destination
            if ($LASTEXITCODE -ne 0 -or (Get-AuthenticodeSignature -LiteralPath $destination).Status -ne 'Valid') { throw "Authenticode validation failed: $($entry.file)" }
        }
        $entry.size = (Get-Item -LiteralPath $destination).Length
        $entry.sha256 = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    [IO.File]::WriteAllText((Join-Path $signedBundle 'SHA256.json'), (ConvertTo-Json -InputObject @($manifest) -Depth 5), [Text.UTF8Encoding]::new($false))
    $Bundle = $signedBundle
}
$updater = Join-Path $Bundle 'atlas-update.exe'
$publicKey = Join-Path $output 'release-public.key'
$versionFile = Join-Path $output 'atlas-version.txt'
[IO.File]::WriteAllText($versionFile, $Version, [Text.UTF8Encoding]::new($false))
if ($Unsigned) {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'release-public.key') -Destination $publicKey
} else {
    & (Join-Path $PSScriptRoot 'sign-release.ps1') -Action Public -Updater $updater -OutputDirectory $output
}
if ((Get-FileHash -LiteralPath $publicKey).Hash -ne (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot 'release-public.key')).Hash) { throw 'The signing key does not match the key embedded in Atlas' }
$installer = Join-Path $output "Atlas-$Version-x64-setup.exe"
& $MakeNsis "/DATLAS_VERSION=$Version" "/DATLAS_BUNDLE=$Bundle" "/DATLAS_OUTPUT=$installer" "/DATLAS_PUBLIC_KEY=$publicKey" "/DATLAS_VERSION_FILE=$versionFile" (Join-Path $PSScriptRoot 'Atlas.nsi')
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $installer -PathType Leaf)) { throw 'Atlas installer compilation failed' }

if ($SignTool) {
    & $SignTool sign /sha1 $CodeSigningCertificateThumbprint /fd SHA256 /tr 'http://timestamp.digicert.com' /td SHA256 $installer
    if ($LASTEXITCODE -ne 0) { throw 'Authenticode signing failed' }
    if ((Get-AuthenticodeSignature -LiteralPath $installer).Status -ne 'Valid') { throw 'Authenticode validation failed' }
}

if (-not $Unsigned) {
    & (Join-Path $PSScriptRoot 'sign-release.ps1') -Action Sign -Updater $updater -OutputDirectory $output -Installer $installer -Version $Version
    & $updater verify $publicKey '0.0.0' 'windows-x64' (Join-Path $output 'manifest.json') (Join-Path $output 'manifest.sig') $output
    if ($LASTEXITCODE -ne 0) { throw 'Signed installer verification failed' }
}
Write-Host "Installer: $installer"

param(
    [Parameter(Mandatory)][ValidateSet('Public','Sign')][string]$Action,
    [Parameter(Mandatory)][string]$Updater,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [string]$Installer,
    [string]$Version,
    [string]$KeyDirectory = (Join-Path $env:LOCALAPPDATA 'AtlasSigning')
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Security
$keyPath = Join-Path $KeyDirectory 'release.dpapi'
if (-not (Test-Path -LiteralPath $KeyDirectory)) {
    New-Item -ItemType Directory -Path $KeyDirectory | Out-Null
}
$keyFolder = Get-Item -LiteralPath $KeyDirectory
if (-not $keyFolder.PSIsContainer -or ($keyFolder.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Invalid key directory' }

$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
& "$env:SystemRoot\System32\icacls.exe" $KeyDirectory /inheritance:r /grant:r "*${sid}:(OI)(CI)F" '*S-1-5-18:(OI)(CI)F' | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'Could not protect the signing directory' }
& "$env:SystemRoot\System32\icacls.exe" $KeyDirectory /remove:g '*S-1-5-32-544' | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'Could not restrict the signing directory' }
$acl = Get-Acl -LiteralPath $KeyDirectory
foreach ($rule in $acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])) {
    if ($rule.AccessControlType -eq 'Allow' -and $rule.IdentityReference.Value -notin @($sid, 'S-1-5-18')) { throw 'Unexpected signing directory access' }
}

if (-not (Test-Path -LiteralPath $keyPath)) {
    $seed = New-Object byte[] 32
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try {
        $rng.GetBytes($seed)
        $sealed = [Security.Cryptography.ProtectedData]::Protect($seed, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
        $file = [IO.File]::Open($keyPath, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        try { $file.Write($sealed, 0, $sealed.Length); $file.Flush() } finally { $file.Dispose() }
    } finally {
        $rng.Dispose()
        [Array]::Clear($seed, 0, $seed.Length)
    }
}
$keyItem = Get-Item -LiteralPath $keyPath
if ($keyItem.PSIsContainer -or ($keyItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Invalid key file' }
$encrypted = [IO.File]::ReadAllBytes($keyPath)
$seed = [Security.Cryptography.ProtectedData]::Unprotect($encrypted, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
if ($seed.Length -ne 32) { throw 'Invalid protected signing key' }

try {
    $secretHex = [BitConverter]::ToString($seed).Replace('-', '').ToLowerInvariant()
    if ($Action -eq 'Public') {
        $secretHex | & $Updater public - (Join-Path $OutputDirectory 'release-public.key')
    } else {
        if (-not $Installer -or $Version -notmatch '^\d+\.\d+\.\d+$') { throw 'An installer and version are required' }
        $secretHex | & $Updater sign - $Version 'windows-x64' $Installer (Join-Path $OutputDirectory 'manifest.json') (Join-Path $OutputDirectory 'manifest.sig')
    }
    if ($LASTEXITCODE -ne 0) { throw 'Atlas signing failed' }
} finally {
    [Array]::Clear($seed, 0, $seed.Length)
    $secretHex = $null
}

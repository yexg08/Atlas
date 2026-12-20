$ErrorActionPreference = 'Stop'
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
if (([Security.Principal.WindowsPrincipal]$identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) -or $identity.IsSystem) { exit 1 }
$programFiles = [Environment]::GetFolderPath([Environment+SpecialFolder]::ProgramFiles)
$root = Join-Path $programFiles 'Atlas'
if ($PSScriptRoot -ine $root) { exit 1 }
$hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', 'Registry64')
try {
    $key = $hive.OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Atlas')
    if (-not $key) { exit 0 }
    try {
        $version = [string]$key.GetValue('DisplayVersion')
        $directory = [string]$key.GetValue('InstallLocation')
    } finally { $key.Dispose() }
} finally { $hive.Dispose() }
if ($version -notmatch '^\d+\.\d+\.\d+$' -or $directory -ine (Join-Path $root "app-$version")) { exit 1 }
$script = Join-Path $directory 'atlas-check-updates.ps1'
foreach ($path in @($root,$directory,$PSCommandPath,$script)) {
    if ((Get-Item -LiteralPath $path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { exit 1 }
}
& $script -Automatic -SingleCheck

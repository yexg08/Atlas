param([switch]$Apply)
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:ProgramFiles 'Atlas'
$keyPath = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Atlas'
$hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine','Registry64')
if ($Apply -and -not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $registered = $hive.OpenSubKey($keyPath)
    if (-not $registered) { throw 'Atlas installation not found' }
    try {
        $version = [string]$registered.GetValue('DisplayVersion')
        $location = [string]$registered.GetValue('InstallLocation')
    } finally { $registered.Dispose(); $hive.Dispose() }
    if ($version -notmatch '^\d+\.\d+\.\d+$' -or $location -ine (Join-Path $root "app-$version") -or $location -ine $PSScriptRoot) { throw 'Invalid Atlas recovery location' }
    $powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $result = Start-Process -FilePath $powershell -Verb RunAs -ArgumentList ('-NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "' + $PSCommandPath + '" -Apply') -Wait -PassThru
    exit $result.ExitCode
}
$key = $hive.OpenSubKey($keyPath, $Apply.IsPresent)
if (-not $key) { throw 'Atlas installation not found' }

function Get-Installation([string]$VersionName, [string]$PathName) {
    $version = [string]$key.GetValue($VersionName)
    $path = [string]$key.GetValue($PathName)
    if ($version -notmatch '^\d+\.\d+\.\d+$' -or $path -ine (Join-Path $root "app-$version")) { throw 'No valid recovery installation' }
    foreach ($entry in @($root,$path,(Join-Path $path 'atlas-maintenance.ps1'),(Join-Path $path 'atlas.exe'),(Join-Path $path 'uninstall.exe'))) {
        if ((Get-Item -LiteralPath $entry).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unsafe recovery path' }
    }
    [pscustomobject]@{ Version=$version; Directory=$path }
}

function Invoke-Maintenance($Installation, [string]$Mode, $Previous = $null) {
    $script = Join-Path $PSScriptRoot 'atlas-maintenance.ps1'
    $powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $arguments = '-NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "' + $script + '" -Mode ' + $Mode + ' -ApplicationDirectory "' + $Installation.Directory + '"'
    if ($Previous) { $arguments += ' -PreviousDirectory "' + $Previous.Directory + '"' }
    $result = Start-Process $powershell -ArgumentList $arguments -WindowStyle Hidden -PassThru -Wait
    if ($result.ExitCode -ne 0) { throw "Atlas recovery failed in $Mode" }
}

function Register-Installation($Installation) {
    $directory = $Installation.Directory
    $shell = New-Object -ComObject WScript.Shell
    $start = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Atlas'
    $desktop = [Environment]::GetFolderPath('CommonDesktopDirectory')
    $links = @(
        @((Join-Path $start 'Atlas.lnk'), (Join-Path $directory 'atlas.exe'), ''),
        @((Join-Path $start 'Atlas Files.lnk'), (Join-Path $directory 'rustyfiles.exe'), ''),
        @((Join-Path $start 'Atlas Task Manager.lnk'), (Join-Path $directory 'argus.exe'), ''),
        @((Join-Path $start 'Buscar actualizaciones.lnk'), (Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'), ('-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File "' + (Join-Path $directory 'atlas-check-updates.ps1') + '"')),
        @((Join-Path $desktop 'Atlas.lnk'), (Join-Path $directory 'atlas.exe'), '')
    )
    $clips = Join-Path $directory 'atlas-clips.exe'
    $clipsLink = Join-Path $start 'Atlas Clips.lnk'
    # la version recuperada puede no tener Atlas Clips
    if (Test-Path -LiteralPath $clips -PathType Leaf) { $links += ,@($clipsLink, $clips, '') }
    elseif (Test-Path -LiteralPath $clipsLink) { Remove-Item -LiteralPath $clipsLink }
    foreach ($entry in $links) {
        $link = $shell.CreateShortcut($entry[0]); $link.TargetPath = $entry[1]; $link.Arguments = $entry[2]; $link.Save()
    }
    $key.SetValue('UninstallString', ('"' + (Join-Path $directory 'uninstall.exe') + '"'))
    $key.SetValue('DisplayIcon', (Join-Path $directory 'atlas.exe'))
    $key.SetValue('InstallLocation', $directory)
    $key.SetValue('DisplayVersion', $Installation.Version)
    $key.Flush()
}

try {
    $current = Get-Installation 'DisplayVersion' 'InstallLocation'
    $previous = Get-Installation 'PreviousDisplayVersion' 'PreviousInstallLocation'
    if ($current.Directory -ine $PSScriptRoot -or [version]$previous.Version -ge [version]$current.Version) { throw 'Invalid recovery version' }
    if (-not $Apply) { $previous.Version; exit 0 }
    if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Administrator permissions required' }
    $mutex = New-Object Threading.Mutex($false, 'Global\AtlasInstallerMaintenance')
    $locked = $false
    try {
        try { $locked = $mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $locked = $true }
        if (-not $locked) { throw 'Atlas maintenance in progress' }
        Invoke-Maintenance $current 'Check'
        try {
            Invoke-Maintenance $previous 'Refresh'
            Invoke-Maintenance $previous 'Rebind' $current
            Register-Installation $previous
            $key.DeleteValue('PreviousDisplayVersion', $false)
            $key.DeleteValue('PreviousInstallLocation', $false)
            $key.SetValue('FailedInstallLocation', $current.Directory)
            $key.SetValue('FailedDisplayVersion', $current.Version)
            $link = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Atlas\Recuperar version anterior.lnk'
            if (Test-Path -LiteralPath $link) { Remove-Item -LiteralPath $link }
            $key.Flush()
        } catch {
            Invoke-Maintenance $current 'Refresh'
            Invoke-Maintenance $current 'Rebind' $previous
            Register-Installation $current
            throw
        }
        if (-not (Test-Path -LiteralPath (Join-Path $previous.Directory 'atlas-update-dispatch.ps1') -PathType Leaf)) {
            try {
                $integrations = Join-Path $current.Directory 'atlas-integrations.ps1'
                $powershell = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
                $result = Start-Process $powershell -ArgumentList ('-NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "' + $integrations + '" -Mode RestoreLegacyIntegration') -WindowStyle Hidden -Wait -PassThru
                if ($result.ExitCode -ne 0) { Write-Warning 'Could not restore the legacy Atlas integrations.' }
            } catch { Write-Warning 'Could not restore the legacy Atlas integrations.' }
        }
    } finally { if ($locked) { $mutex.ReleaseMutex() }; $mutex.Dispose() }
} finally { $key.Dispose(); $hive.Dispose() }

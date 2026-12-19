param(
    [Parameter(Mandatory)][ValidateSet('Check', 'Refresh', 'Remove')][string]$Mode,
    [Parameter(Mandatory)][string]$ApplicationDirectory
)

$ErrorActionPreference = 'Stop'
$programFiles = if ($env:ProgramW6432) { $env:ProgramW6432 } else { $env:ProgramFiles }
$root = Join-Path $programFiles 'Atlas'
$application = [IO.Path]::GetFullPath($ApplicationDirectory).TrimEnd('\')
$parent = Split-Path -Parent $application
if ($parent -ine $root -or (Split-Path -Leaf $application) -notmatch '^app-\d+\.\d+\.\d+$') { throw 'Invalid Atlas installation path' }
foreach ($path in @($root, $application)) {
    $item = Get-Item -LiteralPath $path
    if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unsafe Atlas installation directory' }
}

function Invoke-AtlasHelper([string]$Name, [string[]]$Arguments) {
    $file = Join-Path $application $Name
    $item = Get-Item -LiteralPath $file
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Invalid helper: $Name" }
    $child = Start-Process -FilePath $file -ArgumentList $Arguments -WindowStyle Hidden -Wait -PassThru
    if ($child.ExitCode -ne 0) { throw "$Name returned $($child.ExitCode)" }
}

function Get-AtlasTasks {
    $prefix = 'Atlas Files helper '
    $tasks = @(Get-ScheduledTask -TaskPath '\' | Where-Object { $_.TaskName.StartsWith($prefix, [StringComparison]::Ordinal) })
    foreach ($task in $tasks) {
        $sid = $task.TaskName.Substring($prefix.Length)
        if ($sid -notmatch '^S-1-(\d+-)+\d+$') { throw 'Unexpected Atlas helper task name' }
        $sid
    }
}

function Test-AtlasCommand([string]$Text) {
    if ([string]::IsNullOrWhiteSpace($Text)) { return $false }
    $unquoted = $Text.TrimStart('"')
    $unquoted.StartsWith($application + '\', [StringComparison]::OrdinalIgnoreCase)
}

function Assert-AtlasClosed {
    $expected = @('atlas.exe', 'argus.exe', 'rustyfiles.exe', 'directlook.exe', 'rustyfiles-shellguard.exe', 'rustyfiles-launcher.exe', 'rustyfiles-open.exe')
    $running = @(Get-CimInstance Win32_Process | Where-Object {
        $_.Name -in $expected -and $_.ExecutablePath -and (Split-Path -Parent $_.ExecutablePath) -ieq $application
    })
    if ($running.Count) { throw 'Close Atlas, Files, System, DirectLook and the Dock before continuing.' }
}

function Assert-WindowsIntegrationsDisabled {
    # only inspect loaded profiles and commands pointing to this installation
    $keys = @(
        'Software\Classes\Folder\shell\open\command',
        'Software\Classes\Folder\shell\explore\command',
        'Software\Classes\Directory\shell\open\command',
        'Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command',
        'Software\Classes\CLSID\{645FF040-5081-101B-9F08-00AA002F954E}\shell\open\command',
        'Software\Classes\CLSID\{20D04FE0-3AEA-1069-A2D8-08002B30309D}\shell\open\command',
        'Software\Classes\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}\InprocServer32',
        'Software\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}\InprocServer32'
    )
    foreach ($profile in [Microsoft.Win32.Registry]::Users.GetSubKeyNames() | Where-Object { $_ -match '^S-1-5-21-(\d+-){3}\d+$' }) {
        foreach ($key in $keys) {
            $reg = [Microsoft.Win32.Registry]::Users.OpenSubKey("$profile\$key")
            if ($null -eq $reg) { continue }
            try { $value = [string]$reg.GetValue('') } finally { $reg.Dispose() }
            if ((Test-AtlasCommand $value) -or ($value -and $value -match '(?i)\\Atlas\\Files\\.*rustyfiles_dialog\.dll$')) {
                throw 'Disable Atlas as the default file manager or Open/Save dialog from its settings before continuing.'
            }
        }
        $shell = [Microsoft.Win32.Registry]::Users.OpenSubKey("$profile\Software\Microsoft\Windows NT\CurrentVersion\Winlogon")
        if ($null -ne $shell) {
            try { $value = [string]$shell.GetValue('Shell') } finally { $shell.Dispose() }
            if (Test-AtlasCommand $value) { throw 'Restore Explorer as the Windows shell and sign in again before continuing.' }
        }
    }
}

function Remove-AtlasStartupEntries {
    foreach ($profile in [Microsoft.Win32.Registry]::Users.GetSubKeyNames() | Where-Object { $_ -match '^S-1-5-21-(\d+-){3}\d+$' }) {
        $key = [Microsoft.Win32.Registry]::Users.OpenSubKey("$profile\Software\Microsoft\Windows\CurrentVersion\Run", $true)
        if ($null -eq $key) { continue }
        try {
            foreach ($name in $key.GetValueNames()) {
                if (Test-AtlasCommand ([string]$key.GetValue($name))) { $key.DeleteValue($name, $false) }
            }
        } finally { $key.Dispose() }
    }
}

try {
    switch ($Mode) {
        'Check' {
            Assert-AtlasClosed
            Assert-WindowsIntegrationsDisabled
            foreach ($profile in [Microsoft.Win32.Registry]::Users.GetSubKeyNames() | Where-Object { $_ -match '^S-1-5-21-(\d+-){3}\d+$' }) {
                $key = [Microsoft.Win32.Registry]::Users.OpenSubKey("$profile\Software\Microsoft\Windows\CurrentVersion\Run")
                if ($null -eq $key) { continue }
                try {
                    foreach ($name in $key.GetValueNames()) {
                        if (Test-AtlasCommand ([string]$key.GetValue($name))) { throw 'Disable Atlas automatic startup before updating.' }
                    }
                } finally { $key.Dispose() }
            }
        }
        'Refresh' {
            Invoke-AtlasHelper 'argus.exe' @('--argus-admin-refresh')
            if (Get-Service -Name 'AtlasSystemPrivileged' -ErrorAction SilentlyContinue) {
                Invoke-AtlasHelper 'argus.exe' @('--argus-service-refresh')
            }
            foreach ($sid in @(Get-AtlasTasks)) {
                Invoke-AtlasHelper 'rustyfiles-elevated.exe' @('install', '--user', $sid)
            }
        }
        'Remove' {
            Assert-AtlasClosed
            Assert-WindowsIntegrationsDisabled
            Invoke-AtlasHelper 'argus.exe' @('--argus-close-copies')
            Invoke-AtlasHelper 'argus.exe' @('--argus-admin-remove')
            Invoke-AtlasHelper 'argus.exe' @('--argus-service-remove')
            Invoke-AtlasHelper 'argus.exe' @('--argus-taskmgr-uninstall')
            Invoke-AtlasHelper 'argus.exe' @('--argus-sensor-setup-remove')
            $accounts = @(Get-AtlasTasks)
            if (-not $accounts.Count) { $accounts = @([Security.Principal.WindowsIdentity]::GetCurrent().User.Value) }
            foreach ($sid in $accounts) {
                Invoke-AtlasHelper 'rustyfiles-elevated.exe' @('uninstall', '--user', $sid)
            }
            if (@(Get-AtlasTasks).Count) { throw 'Atlas helper tasks remain' }
            Remove-AtlasStartupEntries
        }
    }
    exit 0
} catch {
    Write-Error $_ -ErrorAction Continue
    exit 1
}

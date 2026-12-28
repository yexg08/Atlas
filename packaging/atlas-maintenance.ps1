param(
    [Parameter(Mandatory)][ValidateSet('Check', 'Refresh', 'Remove', 'Rebind', 'Verify')][string]$Mode,
    [Parameter(Mandatory)][string]$ApplicationDirectory,
    [string]$PreviousDirectory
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

function Test-CandidatePackage {
    $expected = @('atlas.exe','argus.exe','rustyfiles.exe','directlook.exe','rustyfiles-elevated.exe','rustyfiles-shellguard.exe','rustyfiles-launcher.exe','rustyfiles-open.exe','rustyfiles_dialog.dll','atlas-update.exe','atlas-updater.exe','atlas-clips.exe','atlas-clips-recorder.exe')
    $manifest = Get-Content -LiteralPath (Join-Path $application 'SHA256.json') -Raw | ConvertFrom-Json
    foreach ($name in $expected) {
        $entries = @($manifest | Where-Object file -eq $name)
        if ($entries.Count -ne 1) { throw "Missing or duplicate package entry: $name" }
        $item = Get-Item -LiteralPath (Join-Path $application $name)
        if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $item.Length -ne $entries[0].size) { throw "Invalid package entry: $name" }
        if ((Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash -ine $entries[0].sha256) { throw "Package hash mismatch: $name" }
    }
    Invoke-AtlasHelper 'atlas.exe' @('--atlas-health-check')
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

function Stop-AtlasRecorder {
    # el grabador vive en la bandeja (se cierra solo y termina lo que estuviera grabando)
    $recorder = Join-Path $application 'atlas-clips-recorder.exe'
    $open = { @(Get-CimInstance Win32_Process -Filter "Name='atlas-clips-recorder.exe'" | Where-Object { $_.ExecutablePath -ieq $recorder }).Count -gt 0 }
    if (-not (Test-Path -LiteralPath $recorder -PathType Leaf) -or -not (& $open)) { return }
    Start-Process -FilePath $recorder -ArgumentList '--orden','salir' -WindowStyle Hidden -Wait
    for ($i = 0; $i -lt 20 -and (& $open); $i++) { Start-Sleep -Milliseconds 500 }
}

function Assert-AtlasClosed {
    Stop-AtlasRecorder
    . (Join-Path $application 'atlas-check-updates.ps1') -Library
    $privileged = Join-Path $programFiles 'Atlas System Privileged'
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    $running = @(Get-CimInstance Win32_Process | Where-Object { Test-AtlasInteractiveProcess $_ $application $privileged $session })
    if ($running.Count) { throw 'Exit Atlas Task Manager completely from its menu or tray, and close Atlas, Files, DirectLook, the Dock and Atlas Clips before continuing.' }
}

function Assert-WindowsIntegrationsDisabled([switch]$Upgrade) {
    # only inspect loaded profiles and commands pointing to this installation
    $keys = @(
        'Software\Classes\Folder\shell\open\command',
        'Software\Classes\Folder\shell\explore\command',
        'Software\Classes\Directory\shell\open\command',
        'Software\Classes\Drive\shell\open\command',
        'Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command',
        'Software\Classes\CLSID\{645FF040-5081-101B-9F08-00AA002F954E}\shell\open\command',
        'Software\Classes\CLSID\{20D04FE0-3AEA-1069-A2D8-08002B30309D}\shell\open\command',
        'Software\Classes\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}\InprocServer32',
        'Software\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}\InprocServer32'
    )
    foreach ($profile in [Microsoft.Win32.Registry]::Users.GetSubKeyNames() | Where-Object { $_ -match '^S-1-5-21-(\d+-){3}\d+$' }) {
        foreach ($key in $keys) {
            if ($Upgrade -and $key -notlike '*InprocServer32') { continue }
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

function Get-VersionedCommand([string]$Value, [string]$From, [string]$To) {
    if ([string]::IsNullOrWhiteSpace($Value)) { return $null }
    $pattern = '^("?)' + [regex]::Escape($From + '\') + '(atlas\.exe|argus\.exe|rustyfiles\.exe|directlook\.exe|rustyfiles-launcher\.exe|rustyfiles-open\.exe|atlas-clips\.exe|atlas-clips-recorder\.exe)(?="|,|\s|$)'
    $match = [regex]::Match($Value, $pattern, [Text.RegularExpressions.RegexOptions]::IgnoreCase)
    if (-not $match.Success) { return $null }
    $match.Groups[1].Value + (Join-Path $To $match.Groups[2].Value) + $Value.Substring($match.Length)
}

function Get-AtlasStartupTasks([string]$Directory) {
    Get-ScheduledTask -TaskPath '\' | Where-Object {
        $_.TaskName -match '^(Atlas Files|rustyfiles) start \(.+\)$' -and
        @($_.Actions).Count -eq 1 -and $_.Actions[0].Execute -ieq (Join-Path $Directory 'rustyfiles.exe')
    }
}

function Move-AtlasStartupNames([string]$Profile) {
    $current = [version](Split-Path -Leaf $application).Substring(4)
    $forward = $current -ge [version]'1.0.0'
    $pairs = @(@('rustyfiles','Atlas Files'), @('DirectLook','Atlas DirectLook'), @('Atlas System','Atlas Task Manager'))
    $key = [Microsoft.Win32.Registry]::Users.OpenSubKey("$Profile\Software\Microsoft\Windows\CurrentVersion\Run", $true)
    if (-not $key) { return }
    $approved = [Microsoft.Win32.Registry]::Users.OpenSubKey("$Profile\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run", $true)
    try {
        foreach ($pair in $pairs) {
            $from = if ($forward) { $pair[0] } else { $pair[1] }
            $to = if ($forward) { $pair[1] } else { $pair[0] }
            $value = [string]$key.GetValue($from)
            if (-not $value) { continue }
            $stableManager = $pair[0] -eq 'Atlas System' -and $value.TrimStart('"').StartsWith((Join-Path $programFiles 'Atlas System Privileged\runtime\dev.atlas.system\'), [StringComparison]::OrdinalIgnoreCase)
            if (-not (Test-AtlasCommand $value) -and -not $stableManager) { continue }
            $existing = $key.GetValue($to)
            if ($null -ne $existing -and [string]$existing -cne $value) { throw 'Conflicting Atlas startup entry' }
            $key.SetValue($to, $value, $key.GetValueKind($from))
            if ($approved) {
                $approval = $approved.GetValue($from)
                if ($null -ne $approval) {
                    $approved.SetValue($to, $approval, $approved.GetValueKind($from))
                    $approved.DeleteValue($from, $false)
                }
            }
            $key.DeleteValue($from, $false)
        }
    } finally {
        if ($approved) { $approved.Dispose() }
        $key.Dispose()
    }
}

function Move-AtlasIntegrationCommands {
    $previous = [IO.Path]::GetFullPath($PreviousDirectory).TrimEnd('\')
    if ((Split-Path -Parent $previous) -ine $root -or (Split-Path -Leaf $previous) -notmatch '^app-\d+\.\d+\.\d+$' -or $previous -ieq $application) { throw 'Invalid previous Atlas installation' }
    $item = Get-Item -LiteralPath $previous
    if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unsafe previous Atlas installation' }
    $keys = @(
        'Software\Classes\Folder\shell\open\command',
        'Software\Classes\Folder\shell\explore\command',
        'Software\Classes\Directory\shell\open\command',
        'Software\Classes\Drive\shell\open\command',
        'Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command',
        'Software\Classes\CLSID\{645FF040-5081-101B-9F08-00AA002F954E}\shell\open\command',
        'Software\Classes\CLSID\{20D04FE0-3AEA-1069-A2D8-08002B30309D}\shell\open\command',
        'Software\Classes\Atlas.Files.Archive\shell\open\command',
        'Software\Classes\Atlas.Files.Archive\Application',
        'Software\Classes\rustyfiles.Archive\shell\open\command',
        'Software\Classes\rustyfiles.Archive\Application',
        'Software\Microsoft\Windows\CurrentVersion\Run'
    )
    foreach ($profile in [Microsoft.Win32.Registry]::Users.GetSubKeyNames() | Where-Object { $_ -match '^S-1-5-21-(\d+-){3}\d+$' }) {
        foreach ($path in $keys) {
            $key = [Microsoft.Win32.Registry]::Users.OpenSubKey("$profile\$path", $true)
            if ($null -eq $key) { continue }
            try {
                foreach ($name in $key.GetValueNames()) {
                    $type = $key.GetValueKind($name)
                    if ($type -notin @([Microsoft.Win32.RegistryValueKind]::String, [Microsoft.Win32.RegistryValueKind]::ExpandString)) { continue }
                    $value = [string]$key.GetValue($name, '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                    $replacement = Get-VersionedCommand $value $previous $application
                    if ($null -ne $replacement) { $key.SetValue($name, $replacement, $type) }
                }
            } finally { $key.Dispose() }
        }
        Move-AtlasStartupNames $profile
    }
    foreach ($task in @(Get-AtlasStartupTasks $previous)) {
        $action = $task.Actions[0]
        if ($task.Principal.RunLevel -ne 'Limited' -or $task.Principal.LogonType -ne 'Interactive' -or $action.Arguments -ne '--background') { throw 'Unexpected Atlas startup task configuration' }
        $newAction = New-ScheduledTaskAction -Execute (Join-Path $application 'rustyfiles.exe') -Argument '--background'
        Set-ScheduledTask -TaskName $task.TaskName -TaskPath $task.TaskPath -Action $newAction | Out-Null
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
        'Verify' { Test-CandidatePackage }
        'Check' {
            Assert-AtlasClosed
            Assert-WindowsIntegrationsDisabled -Upgrade
        }
        'Rebind' { Move-AtlasIntegrationCommands }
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
            Assert-WindowsIntegrationsDisabled -Upgrade
            $integrationScript = Join-Path $application 'atlas-integrations.ps1'
            if (Test-Path -LiteralPath $integrationScript) {
                $powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
                $result = Start-Process $powershell -ArgumentList ('-NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "' + $integrationScript + '" -Mode Restore') -WindowStyle Hidden -Wait -PassThru
                if ($result.ExitCode -ne 0) { throw 'Could not restore the previous Windows integrations.' }
            }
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
            foreach ($task in @(Get-AtlasStartupTasks $application)) {
                Unregister-ScheduledTask -TaskName $task.TaskName -TaskPath $task.TaskPath -Confirm:$false
            }
        }
    }
    exit 0
} catch {
    Write-Error $_ -ErrorAction Continue
    exit 1
}

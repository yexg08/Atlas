param(
    [ValidateSet('Plan','Prepare','DisableTasks','Apply','Restore','RestoreTasks')][string]$Mode = 'Plan',
    [string]$BackupPath
)

$ErrorActionPreference = 'Stop'
$runKey = 'Software\Microsoft\Windows\CurrentVersion\Run'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$programFiles = if ($env:ProgramW6432) { $env:ProgramW6432 } else { $env:ProgramFiles }
$legacyFiles = Join-Path $env:LOCALAPPDATA 'rustyfiles\current'
$legacyArgus = Join-Path $programFiles 'Argus Privileged'
$legacyHelper = Join-Path $programFiles 'rustyfiles-helper'
$hive = [Microsoft.Win32.Registry]::CurrentUser
$verbs = @(
    'Software\Classes\Folder\shell\open\command',
    'Software\Classes\Folder\shell\explore\command',
    'Software\Classes\Directory\shell\open\command',
    'Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command',
    'Software\Classes\CLSID\{645FF040-5081-101B-9F08-00AA002F954E}\shell\open\command',
    'Software\Classes\CLSID\{20D04FE0-3AEA-1069-A2D8-08002B30309D}\shell\open\command'
)

function Test-FromDirectory([string]$Command, [string]$Directory) {
    if (-not $Command) { return $false }
    $Command.TrimStart('"').StartsWith($Directory + '\', [StringComparison]::OrdinalIgnoreCase)
}

function Get-AtlasInstallation {
    $machine = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine','Registry64')
    try {
        $key = $machine.OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Atlas')
        if (-not $key) { throw 'Atlas no esta instalado.' }
        try {
            $version = [string]$key.GetValue('DisplayVersion')
            $directory = [string]$key.GetValue('InstallLocation')
        } finally { $key.Dispose() }
    } finally { $machine.Dispose() }
    if ($version -notmatch '^\d+\.\d+\.\d+$' -or $directory -ine (Join-Path $programFiles "Atlas\app-$version")) { throw 'Instalacion de Atlas inesperada.' }
    foreach ($item in @((Split-Path -Parent $directory),$directory,(Join-Path $directory 'rustyfiles.exe'))) {
        if ((Get-Item -LiteralPath $item).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Ruta de Atlas insegura.' }
    }
    [pscustomobject]@{ Version = $version; Directory = $directory }
}

function Get-LegacyTasks {
    $argusName = "Argus.dev.argus.taskmanager.$sid"
    $helperName = "rustyfiles helper $sid"
    $startName = "rustyfiles start ($env:USERNAME)"
    Get-ScheduledTask -TaskPath '\' | Where-Object {
        $action = @($_.Actions)
        if ($action.Count -ne 1) { return $false }
        ($_.TaskName -eq $argusName -and (Test-FromDirectory $action[0].Execute $legacyArgus)) -or
        ($_.TaskName -eq $helperName -and $action[0].Execute -ieq (Join-Path $legacyHelper 'rustyfiles-elevated.exe')) -or
        ($_.TaskName -eq $startName -and $action[0].Execute -ieq (Join-Path $legacyFiles 'rustyfiles.exe'))
    }
}

function Get-OriginalProcesses {
    Get-CimInstance Win32_Process | Where-Object {
        $_.ExecutablePath -and ((Test-FromDirectory $_.ExecutablePath $legacyFiles) -or (Test-FromDirectory $_.ExecutablePath $legacyArgus))
    }
}

function Get-Plan {
    $installation = Get-AtlasInstallation
    $entries = @()
    $key = $hive.OpenSubKey($runKey)
    if ($key) {
        try {
            foreach ($name in $key.GetValueNames()) {
                $value = [string]$key.GetValue($name)
                if ((Test-FromDirectory $value $legacyFiles) -or (Test-FromDirectory $value $legacyArgus)) {
                    $entries += [pscustomobject]@{ Name=$name; Value=$value; Kind=$key.GetValueKind($name).ToString() }
                }
            }
        } finally { $key.Dispose() }
    }
    $commands = @()
    foreach ($path in $verbs) {
        $key = $hive.OpenSubKey($path)
        if (-not $key) { continue }
        try {
            $value = [string]$key.GetValue('')
            if (Test-FromDirectory $value $legacyFiles) {
                $values = @($key.GetValueNames() | ForEach-Object {
                    [pscustomobject]@{ Name=$_; Value=$key.GetValue($_); Kind=$key.GetValueKind($_).ToString() }
                })
                $commands += [pscustomobject]@{ Path=$path; Default=$value; Values=$values }
            }
        } finally { $key.Dispose() }
    }
    $tasks = @(Get-LegacyTasks | ForEach-Object {
        [pscustomobject]@{ Name=$_.TaskName; Path=$_.TaskPath; Enabled=$_.Settings.Enabled; Execute=$_.Actions[0].Execute }
    })
    [pscustomobject]@{ UserSid=$sid; Atlas=$installation; Run=$entries; Verbs=$commands; Tasks=$tasks; OriginalProcesses=@(Get-OriginalProcesses | Select-Object Name,ProcessId,ExecutablePath) }
}

function Read-Backup {
    if (-not $BackupPath) { throw 'Indique la ruta de la copia de seguridad.' }
    $data = Get-Content -LiteralPath $BackupPath -Raw | ConvertFrom-Json
    if ($data.UserSid -ne $sid) { throw 'La copia corresponde a otra cuenta.' }
    foreach ($entry in $data.Run) {
        if (-not ((Test-FromDirectory $entry.Value $legacyFiles) -or (Test-FromDirectory $entry.Value $legacyArgus))) { throw 'Entrada de inicio inesperada.' }
    }
    foreach ($entry in $data.Verbs) {
        if ($entry.Path -notin $verbs -or -not (Test-FromDirectory $entry.Default $legacyFiles)) { throw 'Registro de explorador inesperado.' }
    }
    $data
}

function Set-OriginalTasks([bool]$Restore, $Backup) {
    $current = @(Get-LegacyTasks)
    foreach ($entry in $Backup.Tasks) {
        $task = $current | Where-Object { $_.TaskName -eq $entry.Name -and $_.TaskPath -eq $entry.Path -and $_.Actions[0].Execute -ieq $entry.Execute }
        if (-not $task) { throw "La tarea original cambio: $($entry.Name)" }
        if ($Restore -and $entry.Enabled) { Enable-ScheduledTask -InputObject $task | Out-Null }
        else { Disable-ScheduledTask -InputObject $task | Out-Null }
    }
}

function Restore-OriginalRegistry($Backup) {
    foreach ($entry in $Backup.Run) {
        $key = $hive.CreateSubKey($runKey)
        try { $key.SetValue($entry.Name,$entry.Value,[Microsoft.Win32.RegistryValueKind]$entry.Kind) } finally { $key.Dispose() }
    }
    foreach ($entry in $Backup.Verbs) {
        $key = $hive.CreateSubKey($entry.Path)
        try {
            foreach ($value in $entry.Values) {
                $key.SetValue($value.Name,$value.Value,[Microsoft.Win32.RegistryValueKind]$value.Kind)
            }
        } finally { $key.Dispose() }
    }
}

if ($Mode -eq 'Plan') { Get-Plan | ConvertTo-Json -Depth 8; exit 0 }
if ($Mode -eq 'Prepare') {
    $plan = Get-Plan
    if ([version]$plan.Atlas.Version -lt [version]'1.0.0') { throw 'Instale Atlas 1.0.0 antes de migrar.' }
    $taskmgr = Get-ItemPropertyValue -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe' -Name 'Debugger' -ErrorAction SilentlyContinue
    $expected = '"' + (Join-Path $programFiles 'Atlas System Privileged\argus-taskmgr-launcher.exe') + '" --task-manager'
    if ($taskmgr -ine $expected) { throw 'Active el reemplazo del Administrador de tareas desde Atlas Task Manager antes de migrar.' }
    $backupDir = Join-Path $env:LOCALAPPDATA ('Atlas\MigrationBackup\' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
    New-Item -ItemType Directory -Path $backupDir | Out-Null
    $backup = Join-Path $backupDir 'legacy.json'
    $plan | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $backup -Encoding UTF8
    Write-Output $backup
    exit 0
}
$backup = Read-Backup
if ($Mode -eq 'DisableTasks') {
    try { Set-OriginalTasks $false $backup } catch {
        try { Set-OriginalTasks $true $backup } catch { Write-Warning 'No se pudieron restaurar todas las tareas.' }
        throw
    }
    exit 0
}
if ($Mode -eq 'RestoreTasks') { Set-OriginalTasks $true $backup; exit 0 }
$install = Get-AtlasInstallation
if ($install.Directory -ine $backup.Atlas.Directory) { throw 'Atlas cambio desde que se preparo la migracion.' }
$exe = Join-Path $install.Directory 'rustyfiles.exe'
function Invoke-Files([string]$Argument, [string]$Value) {
    $args = @($Argument)
    if ($Value) { $args += $Value }
    $process = Start-Process -FilePath $exe -ArgumentList $args -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "Atlas Files termino con codigo $($process.ExitCode)." }
}
if ($Mode -eq 'Restore') {
    Invoke-Files '--atlas-configure-desktop' 'disable'
    Restore-OriginalRegistry $backup
    exit 0
}
if (@(Get-LegacyTasks | Where-Object { $_.Settings.Enabled }).Count) { throw 'Desactive primero las tareas originales incluidas en la copia.' }
if (@(Get-CimInstance Win32_Process | Where-Object {
    $_.Name -in @('rustyfiles.exe','directlook.exe','rustyfiles-shellguard.exe') -and $_.ExecutablePath -and (Test-FromDirectory $_.ExecutablePath $install.Directory)
}).Count) { throw 'Cierre Atlas Files antes de iniciar la migracion.' }
Invoke-Files '--atlas-close-legacy-files' ''
for ($i=0; $i -lt 20 -and @(Get-OriginalProcesses).Count; $i++) { Start-Sleep -Seconds 1 }
if (@(Get-OriginalProcesses).Count) { throw 'Cierre los procesos originales restantes antes de continuar.' }
try {
    $key = $hive.OpenSubKey($runKey,$true)
    if ($key) {
        try {
            foreach ($entry in $backup.Run) {
                if ([string]$key.GetValue($entry.Name) -cne $entry.Value) { throw 'Una entrada de inicio cambio durante la migracion.' }
                $key.DeleteValue($entry.Name,$false)
            }
        } finally { $key.Dispose() }
    }
    foreach ($entry in $backup.Verbs) {
        $key = $hive.OpenSubKey($entry.Path,$true)
        if ($key) {
            try {
                if ([string]$key.GetValue('') -cne $entry.Default) { throw 'El explorador predeterminado cambio durante la migracion.' }
                foreach ($value in $entry.Values) { $key.DeleteValue($value.Name,$false) }
            } finally { $key.Dispose() }
        }
    }
    Invoke-Files '--atlas-configure-desktop' 'enable'
    $folder = $hive.OpenSubKey('Software\Classes\Folder\shell\open\command')
    if (-not $folder) { throw 'No se registro el explorador.' }
    try {
        if ([string]$folder.GetValue('') -cne ('"' + $exe + '" "%1"')) { throw 'Atlas Files no es el explorador principal.' }
    } finally { $folder.Dispose() }
    $startup = $hive.OpenSubKey($runKey)
    if (-not $startup) { throw 'No se registro el inicio de Atlas Files.' }
    try {
        if ([string]$startup.GetValue('Atlas Files') -cne ('"' + $exe + '" --background')) { throw 'El inicio de Atlas Files no coincide.' }
    } finally { $startup.Dispose() }
    Start-Process -FilePath $exe -ArgumentList '--background' -WindowStyle Hidden
    Write-Host 'Atlas Files activado como explorador principal e inicio con Windows.'
} catch {
    try { Invoke-Files '--atlas-configure-desktop' 'disable'; Restore-OriginalRegistry $backup } catch { Write-Warning 'La restauracion completa requiere revisar la copia.' }
    throw
}

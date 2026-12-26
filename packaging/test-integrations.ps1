$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'atlas-integrations.ps1') -Mode Library

function Assert-True($Condition, [string]$Message) { if (-not $Condition) { throw $Message } }

$testPath = 'Software\AtlasIntegrationTest-' + [guid]::NewGuid().ToString('N')
$root = [Microsoft.Win32.Registry]::CurrentUser
$fixture = $root.CreateSubKey($testPath)
$machine.Dispose()
$machine = $fixture.CreateSubKey('Machine')
$user = $fixture.CreateSubKey('User')
$directory = 'C:\Program Files\Atlas\app-1.0.2'
$entries = @(Get-FileCommands $directory)
$folder = $entries[0]
$directoryEntry = $entries[2]
$foreign = [pscustomobject]@{ Kind='ExpandString'; Text='"%SystemRoot%\System32\cmd.exe" "%1"' }
$otherFolder = Join-Path ([IO.Path]::GetTempPath()) ('atlas-other-' + [guid]::NewGuid().ToString('N'))
$foreignManager = New-Text '"C:\Other\Manager.exe"'

function Get-DesktopUser { [pscustomobject]@{ Sid='S-1-5-21-1-2-3-1001'; Pid=7; Created=123 } }
function Get-Service { return 'fixture service' }
function Invoke-Manager([string[]]$Arguments) {
    if ($Arguments[0] -eq '--argus-taskmgr-uninstall') {
        Set-Value $machine $ifeoPath 'Debugger' $null
    } elseif ($Arguments[0] -eq '--argus-taskmgr-manage') {
        if ($script:failManager) { throw 'fixture enable failed' }
        Set-Value $machine $ifeoPath 'Debugger' (New-Text $managerCommand)
    } else { throw 'Unexpected helper invocation' }
}

function Restore-UserFiles($Hive, [string]$Directory) { Restore-Files $Hive $Directory }

function Invoke-ManagerSelection([bool]$Selected) {
    if ($Selected) { Enable-Manager } else { Restore-Manager }
}

try {
    Set-Value $user $folder.Path '' $foreign
    Set-Value $user $directoryEntry.Path '' $foreign
    Set-Value $user $directoryEntry.Path 'DelegateExecute' (New-Text '{previous-delegate}')
    Set-Value $user $directoryEntry.Shell '' (New-Text 'custom')
    Set-Value $machine $ifeoPath 'Debugger' $foreignManager
    for ($selection=0; $selection -lt 4; $selection++) {
        Set-Selection $user $directory $selection
        Assert-True (([bool](Test-FilesDefault $user $directory)) -eq ($selection -in @(0,2))) "Wrong Files state for $selection"
        Assert-True (([bool](Test-ManagerDefault)) -eq ($selection -in @(1,2))) "Wrong Manager state for $selection"
        Set-Selection $user $directory 3
        Assert-True (Test-Value (Get-Value $user $folder.Path '') $foreign) 'Folder command was not restored'
        Assert-True (Test-Value (Get-Value $user $directoryEntry.Path '') $foreign) 'Directory command was not restored'
        Assert-True (Test-Value (Get-Value $user $directoryEntry.Path 'DelegateExecute') (New-Text '{previous-delegate}')) 'Delegate was not restored'
        Assert-True (Test-Value (Get-Value $user $directoryEntry.Shell '') (New-Text 'custom')) 'Shell default was not restored'
        Assert-True (Test-Value (Get-Value $machine $ifeoPath 'Debugger') $foreignManager) 'Previous task manager was not restored'
        Assert-True (-not (Read-Record $user 'FilesPrevious')) 'Files recovery record survived completed restore'
        Assert-True (-not (Read-Record $machine 'TaskManagerPrevious')) 'Manager recovery record survived completed restore'
    }
    Enable-Files $user $directory
    Enable-Files $user $directory
    $updated = 'C:\Program Files\Atlas\app-1.0.3'
    foreach ($entry in @(Get-FileCommands $updated)) { Set-Value $user $entry.Path '' (New-Text $entry.Command) }
    Restore-Files $user $updated
    Assert-True (Test-Value (Get-Value $user $folder.Path '') $foreign) 'Upgrade lost original folder command'
    Enable-Files $user $directory
    $later = New-Text '"C:\Third\Files.exe" "%1"'
    Set-Value $user $directoryEntry.Path '' $later
    Restore-Files $user $directory
    Assert-True (Test-Value (Get-Value $user $directoryEntry.Path '') $later) 'Changed file handler was overwritten'
    # un explorador que se desinstala mientras Atlas ocupa su lugar (con comillas y sin ellas)
    [void][IO.Directory]::CreateDirectory($otherFolder)
    $other = Join-Path $otherFolder 'other files.exe'
    foreach ($command in @(('"' + $other + '" "%1"'), ($other + ' "%1"'))) {
        [IO.File]::WriteAllText($other, '')
        foreach ($entry in $entries) {
            Set-Value $user $entry.Path '' (New-Text $command)
            Set-Value $user $entry.Path 'DelegateExecute' (New-Text '')
            if ($entry.Shell) { Set-Value $user $entry.Shell '' (New-Text 'open') }
        }
        Enable-Files $user $directory
        Restore-Files $user $directory
        Assert-True (Test-Value (Get-Value $user $folder.Path '') (New-Text $command)) 'Installed file manager was not restored'
        Enable-Files $user $directory
        [IO.File]::Delete($other)
        Restore-Files $user $directory
        foreach ($entry in $entries) {
            Assert-True ($null -eq $user.OpenSubKey($entry.Path)) "Removed file manager came back in $($entry.Path)"
            if ($entry.Shell) { Assert-True ($null -eq (Get-Value $user $entry.Shell '')) "Shell default survived in $($entry.Shell)" }
        }
        Assert-True (-not (Read-Record $user 'FilesPrevious')) 'Files recovery record survived a removed file manager'
    }
    Enable-Manager
    Enable-Manager
    $laterManager = New-Text '"C:\Third\Manager.exe"'
    Set-Value $machine $ifeoPath 'Debugger' $laterManager
    Restore-Manager
    Assert-True (Test-Value (Get-Value $machine $ifeoPath 'Debugger') $laterManager) 'Changed manager was overwritten'
    $script:failManager = $true
    $failed = $false
    try { Enable-Manager } catch { $failed = $true }
    Assert-True $failed 'Expected simulated manager failure'
    Assert-True (Test-Value (Get-Value $machine $ifeoPath 'Debugger') $laterManager) 'Failed manager activation lost previous handler'
    $script:failManager = $false
    Set-Value $machine $ifeoPath 'UseFilter' (New-Text '1')
    $failed = $false
    try { Enable-Manager } catch { $failed = $true }
    Assert-True $failed 'Filtered IFEO should be refused'
    Assert-True (Test-Value (Get-Value $machine $ifeoPath 'Debugger') $laterManager) 'Filtered manager was overwritten'
    Set-Value $machine $ifeoPath 'UseFilter' $null
    $key = $machine.OpenSubKey($ifeoPath, $true)
    try { $key.SetValue('Debugger', 123, [Microsoft.Win32.RegistryValueKind]::DWord) } finally { $key.Dispose() }
    $failed = $false
    try { Enable-Manager } catch { $failed = $true }
    Assert-True $failed 'Non-text debugger should be preserved'
    Restore-Manager
    Assert-True ((Get-Value $machine $ifeoPath 'Debugger').Kind -eq 'DWord') 'Unsupported debugger type changed'
    $drive = 'Software\Classes\Drive\shell\open\command'
    $driveShell = 'Software\Classes\Drive\shell'
    $driveBackup = 'Software\AtlasFiles\FolderHandlerBackup'
    $atlasDrive = New-Text ('"' + (Join-Path $directory 'rustyfiles.exe') + '" "%1"')
    Set-Value $user $drive '' $atlasDrive
    Set-Value $user $drive 'DelegateExecute' (New-Text '')
    Set-Value $user $driveShell '' (New-Text 'open')
    Set-Value $user $driveBackup 'DriveSaved' (New-Text '1')
    Set-Value $user $driveBackup 'DriveOpenCommand' $foreignManager
    Set-Value $user $driveBackup 'DriveShellDefault' (New-Text 'custom')
    Set-Value $user $driveBackup 'DriveSavedDelegate' (New-Text '{old-delegate}')
    Set-Value $user $driveBackup 'Saved' (New-Text '1')
    Restore-DriveIntegration $user $directory
    Assert-True (Test-Value (Get-Value $user $drive '') $foreignManager) 'Legacy recovery lost the drive handler'
    Assert-True (Test-Value (Get-Value $user $drive 'DelegateExecute') (New-Text '{old-delegate}')) 'Legacy recovery lost the drive delegate'
    Assert-True (Test-Value (Get-Value $user $driveShell '') (New-Text 'custom')) 'Legacy recovery lost the drive shell default'
    Assert-True ((Get-Value $user $driveBackup 'Saved').Text -eq '1') 'Directory recovery record was removed'
    Set-Value $user $drive '' $laterManager
    Restore-DriveIntegration $user $directory
    Assert-True (Test-Value (Get-Value $user $drive '') $laterManager) 'Legacy recovery modified a foreign drive handler'
    Write-Host 'Atlas integration fixtures passed.'
} finally {
    $user.Dispose()
    $machine.Dispose()
    $fixture.Dispose()
    $root.DeleteSubKeyTree($testPath, $false)
    if (Test-Path -LiteralPath $otherFolder) { Remove-Item -LiteralPath $otherFolder -Recurse -Force }
}

param(
    [ValidateSet('Configure','LaunchSetup','TaskManager','ConfigureUpdates','RestoreLegacyIntegration','FilesRestore','FilesJournalRestore','Restore','Library')][string]$Mode = 'Configure',
    [switch]$Initial,
    [switch]$Enable
)

$ErrorActionPreference = 'Stop'
$integrationKey = 'Software\Atlas\Integrations'
$machineIntegrationKey = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Atlas\Integrations'
$ifeoPath = 'SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe'
$machine = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine','Registry64')
$programFiles = if ($env:ProgramW6432) { $env:ProgramW6432 } else { $env:ProgramFiles }
$managerCommand = '"' + (Join-Path $programFiles 'Atlas System Privileged\argus-taskmgr-launcher.exe') + '" --task-manager'
$application = $PSScriptRoot

function Get-Value($Hive, [string]$Path, [string]$Name) {
    $key = $Hive.OpenSubKey($Path)
    if ($key) {
        try {
            if ($key.GetValueNames() -contains $Name) {
                $kind = $key.GetValueKind($Name).ToString()
                if ($kind -notin @('String','ExpandString')) { return [pscustomobject]@{ Kind=$kind; Text=$null } }
                return [pscustomobject]@{ Kind=$kind; Text=[string]$key.GetValue($Name, '', 'DoNotExpandEnvironmentNames') }
            }
        } finally { $key.Dispose() }
    }
    return $null
}

function Set-Value($Hive, [string]$Path, [string]$Name, $Value) {
    if ($null -eq $Value) {
        $key = $Hive.OpenSubKey($Path, $true)
        if ($key) { try { $key.DeleteValue($Name, $false); $key.Flush() } finally { $key.Dispose() } }
        return
    }
    if ($Value.Kind -notin @('String','ExpandString') -or $Value.Text -isnot [string]) { throw 'Invalid saved registry value' }
    $key = $Hive.CreateSubKey($Path)
    try { $key.SetValue($Name, $Value.Text, [Microsoft.Win32.RegistryValueKind]$Value.Kind); $key.Flush() } finally { $key.Dispose() }
}

function Assert-RestorableValue($Value) {
    if ($Value -and ($Value.Kind -notin @('String','ExpandString') -or $Value.Text -isnot [string])) {
        throw 'La configuracion anterior contiene un valor de registro que Atlas no puede sustituir de forma segura.'
    }
}
function New-Text([string]$Text) { [pscustomobject]@{ Kind='String'; Text=$Text } }
function Test-Value($Left, $Right) {
    if ($null -eq $Left -or $null -eq $Right) { return ($null -eq $Left -and $null -eq $Right) }
    return ($Left.Kind -eq $Right.Kind -and $Left.Text -ceq $Right.Text)
}

function Read-Record($Hive, [string]$Name) {
    $keyPath = if ($Hive.Name -eq 'HKEY_LOCAL_MACHINE') { $machineIntegrationKey } else { $integrationKey }
    $value = Get-Value $Hive $keyPath $Name
    if ($value) { return ($value.Text | ConvertFrom-Json) }
    return $null
}

function Save-Record($Hive, [string]$Name, $Record) {
    $keyPath = if ($Hive.Name -eq 'HKEY_LOCAL_MACHINE') { $machineIntegrationKey } else { $integrationKey }
    if ($null -eq $Record) { Set-Value $Hive $keyPath $Name $null; return }
    Set-Value $Hive $keyPath $Name (New-Text (ConvertTo-Json -InputObject $Record -Depth 8 -Compress))
}

function Get-FileCommands([string]$Directory) {
    $exe = '"' + (Join-Path $Directory 'rustyfiles.exe') + '"'
    $classes = 'Software\Classes\'
    @(
        [pscustomobject]@{ Path=($classes+'Folder\shell\open\command'); Command=($exe+' "%1"'); Shell=($classes+'Folder\shell') }
        [pscustomobject]@{ Path=($classes+'Folder\shell\explore\command'); Command=($exe+' "%1"'); Shell=$null }
        [pscustomobject]@{ Path=($classes+'Directory\shell\open\command'); Command=($exe+' "%1"'); Shell=($classes+'Directory\shell') }
        [pscustomobject]@{ Path=($classes+'CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command'); Command=$exe; Shell=$null }
        [pscustomobject]@{ Path=($classes+'CLSID\{645FF040-5081-101B-9F08-00AA002F954E}\shell\open\command'); Command=($exe+' "shell:RecycleBinFolder"'); Shell=$null }
        [pscustomobject]@{ Path=($classes+'CLSID\{20D04FE0-3AEA-1069-A2D8-08002B30309D}\shell\open\command'); Command=($exe+' "shell:MyComputerFolder"'); Shell=$null }
    )
}

function Test-FilesDefault($Hive, [string]$Directory) {
    $entry = @(Get-FileCommands $Directory)[0]
    $current = Get-Value $Hive $entry.Path ''
    return ($current -and $current.Text -ieq $entry.Command -and (Get-FilesDescription $Hive) -ieq $entry.Command)
}

function Test-SavedProgram($Value) {
    # solo se da por perdido un programa con ruta completa que ya no esta en el disco
    if ($null -eq $Value -or -not $Value.Text) { return $true }
    $text = $Value.Text.Trim()
    if ($text -notmatch '^"([^"]+)"' -and $text -notmatch '^(.+?\.exe)(?=\s|$)') { return $true }
    $program = [Environment]::ExpandEnvironmentVariables($Matches[1])
    if ($program -notmatch '^[A-Za-z]:\\' -or $program.Contains('%')) { return $true }
    return [IO.File]::Exists($program)
}

function Remove-EmptyKey($Hive, [string]$Path) {
    $key = $Hive.OpenSubKey($Path)
    if (-not $key) { return }
    try { $empty = $key.ValueCount -eq 0 -and $key.SubKeyCount -eq 0 } finally { $key.Dispose() }
    if ($empty) { $Hive.DeleteSubKey($Path, $false) }
}

function Restore-Files($Hive, [string]$Directory) {
    $entries = @(Get-FileCommands $Directory)
    $record = Read-Record $Hive 'FilesPrevious'
    if ($record -and ($record.Version -ne 1 -or @($record.Entries).Count -ne $entries.Count)) { throw 'Invalid file manager recovery record' }
    if ($record) {
        for ($index = 0; $index -lt $entries.Count; $index++) {
            if ($record.Entries[$index].Path -cne $entries[$index].Path) { throw 'Invalid file manager recovery path' }
        }
    }
    for ($index = 0; $index -lt $entries.Count; $index++) {
        $entry = $entries[$index]
        $old = if ($record) { $record.Entries[$index] } else { $null }
        $current = Get-Value $Hive $entry.Path ''
        if ($current -and $current.Text -ieq $entry.Command) {
            $command = $old.Command
            $delegate = $old.Delegate
            $shell = $old.Shell
            # el programa anterior ya no existe (no se devuelve nada y queda el manejo de windows)
            if (-not (Test-SavedProgram $command)) { $command = $null; $delegate = $null; $shell = $null }
            if ($entry.Shell -and $old -and (Test-Value (Get-Value $Hive $entry.Shell '') (New-Text 'open'))) {
                Set-Value $Hive $entry.Shell '' $shell
            }
            if (Test-Value (Get-Value $Hive $entry.Path 'DelegateExecute') (New-Text '')) {
                Set-Value $Hive $entry.Path 'DelegateExecute' $delegate
            }
            Set-Value $Hive $entry.Path '' $command
            if ($null -eq $command) {
                # una clave vacia del usuario no debe quedar por encima de la de windows
                Remove-EmptyKey $Hive $entry.Path
                Remove-EmptyKey $Hive $entry.Path.Substring(0, $entry.Path.LastIndexOf('\'))
            }
        }
    }
    Save-Record $Hive 'FilesPrevious' $null
}

function Enable-Files($Hive, [string]$Directory) {
    if (Test-FilesDefault $Hive $Directory) { return }
    $entries = @(Get-FileCommands $Directory)
    if (Read-Record $Hive 'FilesPrevious') { Restore-Files $Hive $Directory }
    $previous = foreach ($entry in $entries) {
        [pscustomobject]@{
            Path=$entry.Path; Command=(Get-Value $Hive $entry.Path ''); Delegate=(Get-Value $Hive $entry.Path 'DelegateExecute')
            Shell=$(if ($entry.Shell) { Get-Value $Hive $entry.Shell '' })
        }
    }
    foreach ($entry in $previous) {
        Assert-RestorableValue $entry.Command
        Assert-RestorableValue $entry.Delegate
        Assert-RestorableValue $entry.Shell
    }
    Save-Record $Hive 'FilesPrevious' @{ Version=1; Entries=@($previous) }
    try {
        foreach ($entry in $entries) {
            Set-Value $Hive $entry.Path '' (New-Text $entry.Command)
            Set-Value $Hive $entry.Path 'DelegateExecute' (New-Text '')
            if ($entry.Shell) { Set-Value $Hive $entry.Shell '' (New-Text 'open') }
        }
    } catch { Restore-Files $Hive $Directory; throw }
}

function Restore-UserFiles($Hive, [string]$Directory) {
    $managed = [bool](Read-Record $Hive 'FilesPrevious')
    foreach ($entry in @(Get-FileCommands $Directory)) {
        $value = Get-Value $Hive $entry.Path ''
        if ($value -and $value.Text -ieq $entry.Command) { $managed = $true; break }
    }
    $drive = Get-Value $Hive 'Software\Classes\Drive\shell\open\command' ''
    if ($drive -and $drive.Text -ieq ('"' + (Join-Path $Directory 'rustyfiles.exe') + '" "%1"')) { $managed = $true }
    if (-not $managed) { return }
    if (Read-Record $Hive 'FilesPrevious') { Restore-Files $Hive $Directory }
    $result = Start-Process -FilePath (Join-Path $Directory 'rustyfiles.exe') -ArgumentList '--atlas-default-disable' -WindowStyle Hidden -Wait -PassThru
    if ($result.ExitCode -ne 0) { throw 'No se pudo retirar el explorador predeterminado de Atlas.' }
}
function Restore-DriveIntegration($Hive, [string]$Directory) {
    $path = 'Software\Classes\Drive\shell\open\command'
    $shell = 'Software\Classes\Drive\shell'
    $backup = 'Software\AtlasFiles\FolderHandlerBackup'
    $expected = '"' + (Join-Path $Directory 'rustyfiles.exe') + '" "%1"'
    $current = Get-Value $Hive $path ''
    if (-not $current -or $current.Text -ine $expected) { return }
    $saved = Get-Value $Hive $backup 'DriveSaved'
    $previous = if ($saved) { Get-Value $Hive $backup 'DriveOpenCommand' }
    $default = if ($saved) { Get-Value $Hive $backup 'DriveShellDefault' }
    $delegate = if ($saved) { Get-Value $Hive $backup 'DriveSavedDelegate' }
    foreach ($value in @($previous,$default,$delegate)) { Assert-RestorableValue $value }
    if (Test-Value (Get-Value $Hive $path 'DelegateExecute') (New-Text '')) {
        Set-Value $Hive $path 'DelegateExecute' $delegate
    }
    if ($saved -and (Test-Value (Get-Value $Hive $shell '') (New-Text 'open'))) {
        Set-Value $Hive $shell '' $(if ($default -and $default.Text) { $default })
    }
    Set-Value $Hive $path '' $(if ($previous -and $previous.Text) { $previous })
    foreach ($name in @('DriveSaved','DriveOpenCommand','DriveShellDefault','DriveSavedDelegate')) {
        Set-Value $Hive $backup $name $null
    }
}

function Get-FilesDescription($Hive) {
    foreach ($class in @('Directory','Folder')) {
        $root = "Software\Classes\$class\shell"
        $verb = Get-Value $Hive $root ''
        $name = if ($verb -and $verb.Text) { $verb.Text } else { 'open' }
        $value = Get-Value $Hive "$root\$name\command" ''
        if ($value -and $value.Text) { return $value.Text }
        $delegate = Get-Value $Hive "$root\$name\command" 'DelegateExecute'
        if ($delegate -and $delegate.Text) { return "Controlador registrado ($($delegate.Text))" }
    }
    foreach ($class in @('Directory','Folder')) {
        $root = "SOFTWARE\Classes\$class\shell"
        $verb = Get-Value $machine $root ''
        $name = if ($verb -and $verb.Text) { $verb.Text } else { 'open' }
        $value = Get-Value $machine "$root\$name\command" ''
        if ($value -and $value.Text -and $value.Text -notmatch '(?i)explorer\.exe') { return $value.Text }
    }
    return 'Explorador de archivos de Windows (explorer.exe)'
}

function Get-ManagerDescription {
    $value = Get-Value $machine $ifeoPath 'Debugger'
    if ($value -and $value.Text) { return $value.Text }
    if ($value -and $value.Kind -notin @('String','ExpandString')) { return 'Configuracion del administrador no compatible' }
    $key = $machine.OpenSubKey($ifeoPath)
    if ($key) {
        try { if ($key.SubKeyCount -gt 0 -or $key.GetValueNames() -contains 'UseFilter') { return 'Configuracion avanzada IFEO detectada' } } finally { $key.Dispose() }
    }
    return 'Administrador de tareas de Windows (taskmgr.exe)'
}

function Test-ManagerDefault {
    $value = Get-Value $machine $ifeoPath 'Debugger'
    return ($value -and $value.Text -ieq $managerCommand)
}

function Assert-UnfilteredManager {
    $key = $machine.OpenSubKey($ifeoPath)
    if ($key) {
        try {
            if ($key.SubKeyCount -gt 0 -or $key.GetValueNames() -contains 'UseFilter') {
                throw 'El Administrador de tareas tiene filtros IFEO. Atlas conserva esta configuracion.'
            }
        } finally { $key.Dispose() }
    }
}

function Get-DesktopUser {
    if (-not ('AtlasDesktop' -as [type])) {
        Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class AtlasDesktop {
    [DllImport("user32.dll")] public static extern IntPtr GetShellWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
}
"@
    }
    [uint32]$desktopPid = 0
    [void][AtlasDesktop]::GetWindowThreadProcessId([AtlasDesktop]::GetShellWindow(), [ref]$desktopPid)
    if (-not $desktopPid) { throw 'No hay una sesion de escritorio disponible.' }
    $process = Get-Process -Id $desktopPid
    if ($process.SessionId -ne [Diagnostics.Process]::GetCurrentProcess().SessionId) { throw 'Sesion de escritorio inesperada.' }
    $cim = Get-CimInstance Win32_Process -Filter "ProcessId=$desktopPid"
    $owner = Invoke-CimMethod -InputObject $cim -MethodName GetOwnerSid
    if ($owner.ReturnValue -ne 0 -or $owner.Sid -notmatch '^S-1-\d+(-\d+)+$') { throw 'No se pudo identificar la cuenta de escritorio.' }
    [pscustomobject]@{ Sid=$owner.Sid; Pid=$desktopPid; Created=$process.StartTime.ToUniversalTime().ToFileTimeUtc() }
}

function Invoke-Manager([string[]]$Arguments) {
    $exe = Join-Path $application 'argus.exe'
    $result = Start-Process -FilePath $exe -ArgumentList $Arguments -WindowStyle Hidden -Wait -PassThru
    if ($result.ExitCode -ne 0) { throw "Atlas Task Manager devolvio el codigo $($result.ExitCode)." }
}

function Restore-Manager {
    $record = Read-Record $machine 'TaskManagerPrevious'
    if ($record -and $record.Version -ne 1) { throw 'Invalid task manager recovery record' }
    if (Test-ManagerDefault) { Invoke-Manager @('--argus-taskmgr-uninstall') }
    if ($record) {
        $current = Get-Value $machine $ifeoPath 'Debugger'
        if ($null -eq $current -and $record.Previous) {
            Assert-UnfilteredManager
            Set-Value $machine $ifeoPath 'Debugger' $record.Previous
        }
        if (Test-ManagerDefault) { throw 'Atlas Task Manager sigue registrado.' }
        Save-Record $machine 'TaskManagerPrevious' $null
    }
}

function Enable-Manager {
    if (Test-ManagerDefault) { return }
    Assert-UnfilteredManager
    $desktop = Get-DesktopUser
    if (Read-Record $machine 'TaskManagerPrevious') { Restore-Manager }
    $previous = Get-Value $machine $ifeoPath 'Debugger'
    Assert-RestorableValue $previous
    if (-not (Get-Service -Name 'AtlasSystemPrivileged' -ErrorAction SilentlyContinue)) {
        Invoke-Manager @('--argus-service-manage','install',$desktop.Sid)
    }
    if ($previous -and ($previous.Text.Contains([char]0) -or [Text.Encoding]::Unicode.GetByteCount((ConvertTo-Json -InputObject @{Version=1;Previous=$previous} -Depth 8 -Compress)) -gt 16000)) { throw 'El valor del administrador anterior es demasiado largo o no es valido.' }
    Save-Record $machine 'TaskManagerPrevious' @{ Version=1; Previous=$previous }
    try {
        if (-not (Test-Value (Get-Value $machine $ifeoPath 'Debugger') $previous)) { throw 'El administrador de tareas cambio durante la configuracion.' }
        if ($previous) { Set-Value $machine $ifeoPath 'Debugger' $null }
        Invoke-Manager @('--argus-taskmgr-manage','enable',$desktop.Sid,([string]$desktop.Pid),([string]$desktop.Created))
        if (-not (Test-ManagerDefault)) { throw 'No se pudo activar Atlas Task Manager.' }
    } catch { Restore-Manager; throw }
}

function Invoke-ManagerSelection([bool]$Selected) {
    if ($Selected -eq [bool](Test-ManagerDefault) -and -not (-not $Selected -and (Read-Record $machine 'TaskManagerPrevious'))) { return }
    $powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $arguments = '-NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "' + $PSCommandPath + '" -Mode TaskManager'
    if ($Selected) { $arguments += ' -Enable' }
    $result = Start-Process -FilePath $powershell -ArgumentList $arguments -Verb RunAs -Wait -PassThru
    if ($result.ExitCode -ne 0) { throw 'No se pudo cambiar el administrador de tareas. Comprueba los permisos y la configuracion actual.' }
}

function Set-Selection($Hive, [string]$Directory, [int]$Selection) {
    if ($Selection -notin 0..3) { throw 'Invalid selection' }
    $wantFiles = $Selection -in @(0,2)
    $wantTask = $Selection -in @(1,2)
    Invoke-ManagerSelection $wantTask
    if ($wantFiles) { Enable-Files $Hive $Directory }
    else { Restore-UserFiles $Hive $Directory }
}

function Show-Configuration {
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    [Windows.Forms.Application]::EnableVisualStyles()
    $hive = [Microsoft.Win32.Registry]::CurrentUser
    $form = New-Object Windows.Forms.Form
    $form.Text = 'Atlas - Aplicaciones predeterminadas'
    $form.ClientSize = New-Object Drawing.Size(660, 405)
    $form.StartPosition = 'CenterScreen'
    $form.FormBorderStyle = 'FixedDialog'
    $form.MaximizeBox = $false
    $form.MinimizeBox = $false
    $form.AutoScaleMode = 'Dpi'
    $form.Font = New-Object Drawing.Font('Segoe UI', 10)
    $heading = New-Object Windows.Forms.Label
    $heading.Text = 'Elige tus aplicaciones predeterminadas'
    $heading.Font = New-Object Drawing.Font('Segoe UI', 16, [Drawing.FontStyle]::Bold)
    $heading.SetBounds(22, 18, 610, 32)
    $form.Controls.Add($heading)
    $detected = New-Object Windows.Forms.Label
    $detected.Text = "Explorador actual: $(Get-FilesDescription $hive)`r`nAdministrador actual: $(Get-ManagerDescription)"
    $detected.SetBounds(24, 60, 612, 78)
    $detected.AutoEllipsis = $true
    $form.Controls.Add($detected)
    $options = @('Solo Atlas Files como explorador predeterminado','Solo Atlas Task Manager como administrador predeterminado','Usar ambos como predeterminados','Usar ninguno y conservar o restaurar las aplicaciones anteriores')
    $radios = for ($index=0; $index -lt $options.Count; $index++) {
        $radio = New-Object Windows.Forms.RadioButton
        $radio.Text = $options[$index]
        $radio.SetBounds(26, 145 + 40*$index, 610, 34)
        $form.Controls.Add($radio)
        $radio
    }
    $files = [bool](Test-FilesDefault $hive $application)
    $task = [bool](Test-ManagerDefault)
    $selected = if ($files -and $task) {2} elseif ($files) {0} elseif ($task) {1} else {3}
    $radios[$selected].Checked = $true
    $notice = New-Object Windows.Forms.Label
    $notice.Text = 'Puedes cambiar esta seleccion desde Atlas. El administrador de tareas requiere autorizacion de Windows para cambiar.'
    $notice.SetBounds(24, 311, 610, 42)
    $form.Controls.Add($notice)
    $apply = New-Object Windows.Forms.Button
    $apply.Text = 'Aplicar'
    $apply.SetBounds(520, 361, 115, 34)
    $form.Controls.Add($apply)
    $cancel = New-Object Windows.Forms.Button
    $cancel.Text = if ($Initial) { 'Ahora no' } else { 'Cancelar' }
    $cancel.DialogResult = 'Cancel'
    $cancel.SetBounds(395, 361, 115, 34)
    $form.Controls.Add($cancel)
    $form.CancelButton = $cancel
    $form.AcceptButton = $apply
    $apply.Add_Click({
        $apply.Enabled = $false
        $cancel.Enabled = $false
        try {
            for ($index=0; $index -lt $radios.Count; $index++) {
                if ($radios[$index].Checked) { Set-Selection $hive $application $index; break }
            }
            $form.DialogResult = 'OK'
            $form.Close()
        } catch {
            [void][Windows.Forms.MessageBox]::Show($form, $_.Exception.Message, 'Atlas', 'OK', 'Warning')
            $apply.Enabled = $true
            $cancel.Enabled = $true
        }
    })
    [void]$form.ShowDialog()
    $form.Dispose()
}

function Start-UserConfiguration([string]$Sid, [ValidateSet('Configure','FilesRestore')][string]$Operation) {
    $name = 'Atlas integration ' + [guid]::NewGuid().ToString('N')
    $powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $arguments = '-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File "' + $PSCommandPath + '" -Mode ' + $Operation
    if ($Operation -eq 'Configure') { $arguments += ' -Initial' }
    $action = New-ScheduledTaskAction -Execute $powershell -Argument $arguments
    $principal = New-ScheduledTaskPrincipal -UserId $Sid -LogonType Interactive -RunLevel Limited
    $settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Minutes 30) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
    Register-ScheduledTask -TaskName $name -Action $action -Principal $principal -Settings $settings | Out-Null
    try {
        $before = (Get-ScheduledTaskInfo -TaskName $name).LastRunTime
        Start-ScheduledTask -TaskName $name
        $deadline = [DateTime]::UtcNow.AddSeconds(30)
        do {
            Start-Sleep -Milliseconds 250
            $info = Get-ScheduledTaskInfo -TaskName $name
            if ([DateTime]::UtcNow -gt $deadline) { throw 'No se pudo iniciar la configuracion de la cuenta de Windows.' }
        } while ($info.LastRunTime -eq $before)
        while ((Get-ScheduledTask -TaskName $name).State -in @('Running','Queued')) { Start-Sleep -Milliseconds 500 }
        if ((Get-ScheduledTaskInfo -TaskName $name).LastTaskResult -ne 0) { throw 'No se pudo completar la configuracion de la cuenta de Windows.' }
    } finally { Unregister-ScheduledTask -TaskName $name -Confirm:$false }
}

function Get-ScriptUpdateTaskAction {
    # accion registrada hasta la 2.0.3 (se conserva para reconocerla y reemplazarla)
    $powershell = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
    $dispatcher = Join-Path ([Environment]::GetFolderPath([Environment+SpecialFolder]::ProgramFiles)) 'Atlas\atlas-update-dispatch.ps1'
    $arguments = '-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File "' + $dispatcher + '"'
    [pscustomobject]@{ Execute=$powershell; Arguments=$arguments; WorkingDirectory=[Environment]::SystemDirectory }
}

function Get-HeadlessUpdateTaskAction {
    # accion de la 2.0.4 y la 2.0.5 (PowerShell sin ventana a traves de conhost)
    $legacy = Get-ScriptUpdateTaskAction
    $conhost = Join-Path ([Environment]::SystemDirectory) 'conhost.exe'
    $arguments = '--headless ' + $legacy.Execute + ' ' + $legacy.Arguments
    [pscustomobject]@{ Execute=$conhost; Arguments=$arguments; WorkingDirectory=$legacy.WorkingDirectory }
}

function Get-UpdateTaskAction {
    # el actualizador no tiene consola y la copia de la raiz arranca el de la version instalada
    $updater = Join-Path ([Environment]::GetFolderPath([Environment+SpecialFolder]::ProgramFiles)) 'Atlas\atlas-updater.exe'
    [pscustomobject]@{ Execute=$updater; Arguments='dispatch'; WorkingDirectory=[Environment]::SystemDirectory }
}

function Test-TaskAction($Task, $Expected) {
    @($Task.Actions).Count -eq 1 -and $Task.Actions[0].Execute -ieq $Expected.Execute -and
        $Task.Actions[0].Arguments -ceq $Expected.Arguments
}

function Test-AtlasUpdateTask($Task) {
    $Task.TaskPath -eq '\' -and $Task.TaskName -match '^Atlas Updates S-1-\d+(-\d+)+$' -and
        ((Test-TaskAction $Task (Get-UpdateTaskAction)) -or (Test-TaskAction $Task (Get-HeadlessUpdateTaskAction)) -or
            (Test-TaskAction $Task (Get-ScriptUpdateTaskAction)))
}

function Register-AtlasUpdateTask([string]$Sid) {
    $name = "Atlas Updates $Sid"
    $existing = Get-ScheduledTask -TaskPath '\' -TaskName $name -ErrorAction SilentlyContinue
    if ($existing -and -not (Test-AtlasUpdateTask $existing)) { throw 'Unexpected update task' }
    $installRoot = Join-Path ([Environment]::GetFolderPath([Environment+SpecialFolder]::ProgramFiles)) 'Atlas'
    if ((Split-Path -Parent $application) -ine $installRoot) { throw 'Unexpected Atlas installation root' }
    $source = Join-Path $application 'atlas-updater.exe'
    $destination = Join-Path $installRoot 'atlas-updater.exe'
    foreach ($path in @($source, $destination)) {
        if (Test-Path -LiteralPath $path) {
            $item = Get-Item -LiteralPath $path -Force
            if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unsafe update dispatcher' }
        }
    }
    try { Copy-Item -LiteralPath $source -Destination $destination -Force }
    catch {
        # un programa en ejecucion no se puede sobrescribir pero si renombrar
        Move-Item -LiteralPath $destination -Destination ($destination + '.old') -Force
        Copy-Item -LiteralPath $source -Destination $destination
    }
    if (-not $existing -or -not (Test-TaskAction $existing (Get-UpdateTaskAction))) {
        $definition = Get-UpdateTaskAction
        $action = New-ScheduledTaskAction -Execute $definition.Execute -Argument $definition.Arguments -WorkingDirectory $definition.WorkingDirectory
        $principal = New-ScheduledTaskPrincipal -UserId $Sid -LogonType Interactive -RunLevel Limited
        $logon = New-ScheduledTaskTrigger -AtLogOn -User $Sid
        $periodic = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(5) -RepetitionInterval (New-TimeSpan -Minutes 30)
        $settings = New-ScheduledTaskSettingsSet -MultipleInstances IgnoreNew -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 30)
        Register-ScheduledTask -TaskPath '\' -TaskName $name -Action $action -Principal $principal -Trigger @($logon,$periodic) -Settings $settings -Force | Out-Null
    }
    $scheduler = New-Object -ComObject 'Schedule.Service'
    $scheduler.Connect()
    $task = $scheduler.GetFolder('\').GetTask($name)
    $task.SetSecurityDescriptor("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGX;;;$Sid)", 0)
}

function Remove-AtlasUpdateTasks {
    foreach ($task in @(Get-ScheduledTask -TaskPath '\' -TaskName 'Atlas Updates *' -ErrorAction SilentlyContinue)) {
        if (Test-AtlasUpdateTask $task) { Unregister-ScheduledTask -InputObject $task -Confirm:$false }
    }
    $installRoot = Join-Path ([Environment]::GetFolderPath([Environment+SpecialFolder]::ProgramFiles)) 'Atlas'
    foreach ($name in @('atlas-update-dispatch.ps1', 'atlas-updater.exe', 'atlas-updater.exe.old')) {
        $dispatcher = Join-Path $installRoot $name
        if (Test-Path -LiteralPath $dispatcher -PathType Leaf) { Remove-Item -LiteralPath $dispatcher -Force -ErrorAction SilentlyContinue }
    }
}

if ($Mode -eq 'Library') { return }
try {
    $root = Join-Path $programFiles 'Atlas'
    if ((Split-Path -Parent $application) -ine $root -or (Split-Path -Leaf $application) -notmatch '^app-\d+\.\d+\.\d+$') { throw 'Invalid Atlas application path' }
    foreach ($path in @($root,$application,$PSCommandPath)) {
        if ((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unsafe Atlas application path' }
    }
    $elevated = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if ($Mode -in @('FilesRestore','FilesJournalRestore')) {
        if ($elevated) { throw 'Run the per-user restoration with standard rights' }
        if ($Mode -eq 'FilesJournalRestore') { Restore-Files ([Microsoft.Win32.Registry]::CurrentUser) $application }
        else { Restore-UserFiles ([Microsoft.Win32.Registry]::CurrentUser) $application }
    } elseif ($Mode -eq 'Configure') {
        if ($elevated) { throw 'Abre Atlas con permisos normales de usuario.' }
        Show-Configuration
    } else {
        if (-not $elevated) { throw 'Administrator rights required' }
        switch ($Mode) {
            'ConfigureUpdates' { Register-AtlasUpdateTask (Get-DesktopUser).Sid }
            'RestoreLegacyIntegration' {
                $registered = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Atlas'
                $version = (Get-Value $machine $registered 'DisplayVersion').Text
                $directory = (Get-Value $machine $registered 'InstallLocation').Text
                if ($version -notmatch '^\d+\.\d+\.\d+$' -or [version]$version -ge [version]'2.0.3' -or $directory -ine (Join-Path $root "app-$version")) { throw 'Unexpected legacy installation' }
                try {
                    foreach ($sid in [Microsoft.Win32.Registry]::Users.GetSubKeyNames() | Where-Object { $_ -match '^S-1-(5-21|12-1)-(\d+-){3}\d+$' }) {
                        $hive = [Microsoft.Win32.Registry]::Users.OpenSubKey($sid, $true)
                        if ($hive) {
                            try { Restore-DriveIntegration $hive $directory } finally { $hive.Dispose() }
                        }
                    }
                } finally { Remove-AtlasUpdateTasks }
            }
            'LaunchSetup' { Start-UserConfiguration (Get-DesktopUser).Sid 'Configure' }
            'TaskManager' {
                $mutex = New-Object Threading.Mutex($false, 'Global\AtlasDefaultTaskManager')
                $locked = $false
                try {
                    $locked = $mutex.WaitOne([TimeSpan]::FromSeconds(5))
                    if (-not $locked) { throw 'Otra configuracion del administrador de tareas esta en curso.' }
                    if ($Enable) { Enable-Manager } else { Restore-Manager }
                } finally { if ($locked) { $mutex.ReleaseMutex() }; $mutex.Dispose() }
            }
            'Restore' {
                foreach ($sid in [Microsoft.Win32.Registry]::Users.GetSubKeyNames() | Where-Object { $_ -match '^S-1-(5-21|12-1)-(\d+-){3}\d+$' }) {
                    $hive = [Microsoft.Win32.Registry]::Users.OpenSubKey($sid)
                    if (-not $hive) { continue }
                    try {
                        $managed = [bool](Read-Record $hive 'FilesPrevious')
                        foreach ($entry in @(Get-FileCommands $application)) {
                            $value = Get-Value $hive $entry.Path ''
                            if ($value -and $value.Text -ieq $entry.Command) { $managed = $true; break }
                        }
                        $drive = Get-Value $hive 'Software\Classes\Drive\shell\open\command' ''
                        if ($drive -and $drive.Text -ieq ('"' + (Join-Path $application 'rustyfiles.exe') + '" "%1"')) { $managed = $true }
                    } finally { $hive.Dispose() }
                    if ($managed) { Start-UserConfiguration $sid 'FilesRestore' }
                }
                Restore-Manager
                Remove-AtlasUpdateTasks
            }
        }
    }
    exit 0
} catch {
    Write-Error $_ -ErrorAction Continue
    exit 1
}

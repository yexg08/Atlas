param([switch]$Automatic, [switch]$SingleCheck, [int]$LauncherPid, [switch]$Library)

$ErrorActionPreference = 'Stop'
function Test-UpdateCheckDue([string]$LastVersion, [string]$LastUtc, [string]$Version, [DateTimeOffset]$Now) {
    if ($LastVersion -ne $Version) { return $true }
    $last = [DateTimeOffset]::MinValue
    if (-not [DateTimeOffset]::TryParse($LastUtc, [ref]$last)) { return $true }
    $age = $Now - $last
    return ($age.TotalMinutes -lt 0 -or $age.TotalMinutes -ge 10)
}
function Test-AtlasManagerImageName([string]$Name) {
    return $Name -match '^(argus\.exe|argus-(admin|taskmgr-ui)(?:-[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}|\.old(?:-[1-9][0-9]*)?)?\.exe)$'
}

function Test-AtlasInteractiveProcess($Process, [string]$Application, [string]$Privileged, [int]$Session) {
    $manager = Test-AtlasManagerImageName $Process.Name
    if (-not $manager -and $Process.Name -notin @('atlas.exe','atlas-clips.exe','atlas-clips-recorder.exe','rustyfiles.exe','directlook.exe','rustyfiles-shellguard.exe','rustyfiles-launcher.exe','rustyfiles-open.exe')) { return $false }
    if (-not $Process.ExecutablePath) { return ($manager -and $Process.SessionId -eq $Session) }
    $directory = Split-Path -Parent $Process.ExecutablePath
    if ($directory -ieq $Application) { return $true }
    if (-not $manager) { return $false }
    if ($Process.ExecutablePath.StartsWith($Privileged + '\', [StringComparison]::OrdinalIgnoreCase)) { return $true }
    return ((Split-Path -Parent $directory) -ieq (Split-Path -Parent $Application) -and (Split-Path -Leaf $directory) -match '^app-\d+\.\d+\.\d+$')
}

if ($Library) { return }
if (([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { exit 1 }
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Net.Http
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
[Windows.Forms.Application]::EnableVisualStyles()
$updater = Join-Path $PSScriptRoot 'atlas-update.exe'
$base = 'https://github.com/yexg08/Atlas/releases'
$registry = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Atlas'
$client = [Net.Http.HttpClient]::new()
$client.Timeout = [TimeSpan]::FromSeconds(30)
$mutex = [Threading.Mutex]::new($false, "Local\AtlasUpdate-$([Security.Principal.WindowsIdentity]::GetCurrent().User.Value)")
$ownsMutex = $false

function Show-Notice([string]$Text) {
    [Windows.Forms.MessageBox]::Show($Text, 'Atlas', 'OK', 'Information') | Out-Null
}

function Get-RegisteredApplication {
    $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', 'Registry64')
    try {
        $key = $hive.OpenSubKey($registry)
        if ($null -eq $key) { throw 'Atlas no esta instalado.' }
        try {
            $version = [string]$key.GetValue('DisplayVersion')
            $path = [string]$key.GetValue('InstallLocation')
        } finally { $key.Dispose() }
    } finally { $hive.Dispose() }
    $programFiles = if ($env:ProgramW6432) { $env:ProgramW6432 } else { $env:ProgramFiles }
    if ($version -notmatch '^\d+\.\d+\.\d+$' -or $path -ine (Join-Path $programFiles "Atlas\app-$version")) {
        throw 'La ruta registrada de Atlas no es valida.'
    }
    foreach ($directory in @((Split-Path $path -Parent), $path)) {
        $item = Get-Item -LiteralPath $directory
        if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Ruta de instalacion insegura.' }
    }
    [pscustomobject]@{ Version = $version; Directory = $path }
}

function New-ProgressWindow {
    $form = [Windows.Forms.Form]::new()
    $form.Text = 'Actualizaciones de Atlas'
    $form.ClientSize = [Drawing.Size]::new(440, 105)
    $form.StartPosition = 'CenterScreen'
    $form.FormBorderStyle = 'FixedDialog'
    $form.ControlBox = $false
    $label = [Windows.Forms.Label]::new()
    $label.Location = [Drawing.Point]::new(16, 16)
    $label.Size = [Drawing.Size]::new(410, 42)
    $bar = [Windows.Forms.ProgressBar]::new()
    $bar.Location = [Drawing.Point]::new(16, 64)
    $bar.Size = [Drawing.Size]::new(408, 22)
    $form.Controls.Add($label)
    $form.Controls.Add($bar)
    [pscustomobject]@{ Form = $form; Label = $label; Bar = $bar }
}

function Set-ProgressWindow($Progress, [string]$Text, [int]$Percent) {
    if ($null -eq $Progress) { return }
    $Progress.Label.Text = $Text
    $Progress.Bar.Value = [Math]::Min(100, [Math]::Max(0, $Percent))
    [Windows.Forms.Application]::DoEvents()
}

function Receive-File([string]$Url, [string]$Destination, [long]$Limit, $Progress = $null, [long]$ExpectedSize = 0) {
    $cancel = [Threading.CancellationTokenSource]::new([TimeSpan]::FromMinutes(10))
    $response = $null
    $stream = $null
    $output = $null
    try {
        $response = $client.GetAsync($Url, [Net.Http.HttpCompletionOption]::ResponseHeadersRead, $cancel.Token).GetAwaiter().GetResult()
        if ($response.StatusCode -eq [Net.HttpStatusCode]::NotFound) { return $false }
        $response.EnsureSuccessStatusCode() | Out-Null
        if ($response.Content.Headers.ContentLength -gt $Limit) { throw 'El archivo supera el limite permitido.' }
        $stream = $response.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
        $output = [IO.File]::Open($Destination, 'CreateNew', 'Write', 'None')
        $buffer = New-Object byte[] 65536
        $received = 0L
        while (($count = $stream.ReadAsync($buffer, 0, $buffer.Length, $cancel.Token).GetAwaiter().GetResult()) -gt 0) {
            $received += $count
            if ($received -gt $Limit) { throw 'El archivo supera el limite permitido.' }
            $output.Write($buffer, 0, $count)
            if ($ExpectedSize -gt 0) {
                Set-ProgressWindow $Progress "Descargando Atlas ($([Math]::Round($received / 1MB, 1)) MB)" ([int](100 * $received / $ExpectedSize))
            }
        }
        if ($ExpectedSize -gt 0 -and $received -ne $ExpectedSize) { throw 'La descarga esta incompleta.' }
        return $true
    } finally {
        if ($output) { $output.Dispose() }
        if ($stream) { $stream.Dispose() }
        if ($response) { $response.Dispose() }
        $cancel.Dispose()
    }
}

function Get-AtlasProcesses {
    $privileged = Join-Path ([Environment]::GetFolderPath([Environment+SpecialFolder]::ProgramFiles)) 'Atlas System Privileged'
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    Get-CimInstance Win32_Process | Where-Object { Test-AtlasInteractiveProcess $_ $PSScriptRoot $privileged $session }
}

function Start-RegisteredAtlas {
    $installed = Get-RegisteredApplication
    $executable = Join-Path $installed.Directory 'atlas.exe'
    if ((Get-Item -LiteralPath $executable).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Ejecutable de Atlas inseguro.' }
    return (Start-Process -FilePath $executable -PassThru)
}

function Add-UpdateHistory([string]$Version, [ValidateSet('installed','recovered','failed')][string]$Outcome) {
    if ($Version -notmatch '^\d+\.\d+\.\d+$') { return }
    try {
        $folder = Join-Path $env:LOCALAPPDATA 'Atlas'
        [IO.Directory]::CreateDirectory($folder) | Out-Null
        $path = Join-Path $folder 'update-history.txt'
        $lines = if (Test-Path -LiteralPath $path -PathType Leaf) { @(Get-Content -LiteralPath $path -Tail 99 -ErrorAction SilentlyContinue) } else { @() }
        $lines = @($lines) + ("$([DateTime]::UtcNow.ToString('o')) | $Version | $Outcome")
        [IO.File]::WriteAllLines($path, [string[]]$lines, [Text.UTF8Encoding]::new($false))
    } catch { }
}
function Start-VerifiedAtlas {
    try { $process = Start-RegisteredAtlas } catch { return $false }
    for ($attempt = 0; $attempt -lt 60; $attempt++) {
        $process.Refresh()
        if ($process.HasExited) { return $false }
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) { return $true }
        Start-Sleep -Milliseconds 500
    }
    # a slow launch is left running and cannot authorize a rollback
    return $true
}

function Invoke-StartupRecovery {
    $installed = Get-RegisteredApplication
    $script = Join-Path $installed.Directory 'atlas-recovery.ps1'
    if (-not (Test-Path -LiteralPath $script -PathType Leaf)) { return $false }
    if ((Get-Item -LiteralPath $script).Attributes -band [IO.FileAttributes]::ReparsePoint) { return $false }
    $powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $arguments = '-NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "' + $script + '" -Apply'
    $result = Start-Process -FilePath $powershell -Verb RunAs -ArgumentList $arguments -Wait -PassThru
    return ($result.ExitCode -eq 0)
}
function Start-RegisteredFiles {
    $installed = Get-RegisteredApplication
    $executable = Join-Path $installed.Directory 'rustyfiles.exe'
    if ((Get-Item -LiteralPath $executable).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Ejecutable de archivos inseguro.' }
    Start-Process -FilePath $executable -ArgumentList '--background' -WindowStyle Hidden
}

function Invoke-UpdateCheck {
    $installed = Get-RegisteredApplication
    if ($installed.Directory -ine $PSScriptRoot) { return 'Stop' }
    $state = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Software\Atlas\Updates')
    try {
        $now = [DateTimeOffset]::UtcNow
        if ($Automatic -and -not (Test-UpdateCheckDue ($state.GetValue('LastCheckVersion')) ($state.GetValue('LastCheckUtc')) $installed.Version $now)) {
            return 'Continue'
        }
        $state.SetValue('LastCheckVersion', $installed.Version)
        $state.SetValue('LastCheckUtc', $now.ToString('o'))
    } finally { $state.Dispose() }
    $directory = Join-Path $env:LOCALAPPDATA ('Atlas\Updates\' + [guid]::NewGuid().ToString('N'))
    $progress = $null
    $package = $null
    $restart = $false
    $restartFiles = $false
    $restartRecorder = $false
    try {
        New-Item -ItemType Directory -Path $directory | Out-Null
        $manifest = Join-Path $directory 'manifest.json'
        $signature = Join-Path $directory 'manifest.sig'
        if (-not (Receive-File "$base/latest/download/manifest.json" $manifest 16384)) {
            if (-not $Automatic) { Show-Notice 'Todavia no hay una version publicada.' }
            return 'Continue'
        }
        if (-not (Receive-File "$base/latest/download/manifest.sig" $signature 64)) { throw 'No se encontro la firma de la version.' }
        $result = & $updater inspect-available $manifest $signature
        if ($LASTEXITCODE -ne 0) { throw 'El manifiesto de actualizacion no pudo autenticarse.' }
        if (-not $result) {
            if (-not $Automatic) { Show-Notice "Atlas $($installed.Version) esta actualizado." }
            return 'Continue'
        }
        $release = $result | ConvertFrom-Json
        if ($release.version -notmatch '^\d+\.\d+\.\d+$' -or $release.file -cne "Atlas-$($release.version)-x64-setup.exe" -or $release.size -gt 1GB) { throw 'Paquete inesperado.' }
        $processes = @(Get-AtlasProcesses)
        $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
        $mainPid = $LauncherPid
        if ($mainPid -eq 0) {
            $centers = @($processes | Where-Object { $_.Name -eq 'atlas.exe' -and $_.SessionId -eq $session })
            if ($centers.Count -eq 1) { $mainPid = [int]$centers[0].ProcessId }
        }
        # task manager se ejecuta elevado y lo cierra el instalador
        $manager = @($processes | Where-Object { Test-AtlasManagerImageName $_.Name }).Count -gt 0
        $modules = @($processes | Where-Object { $_.SessionId -ne $session -or ($_.Name -eq 'atlas.exe' -and $_.ProcessId -ne $mainPid) })
        if ($modules.Count) {
            Show-Notice "Atlas $($release.version) esta disponible. Cierra los modulos de Atlas de otras sesiones antes de actualizar. Puedes buscar actualizaciones desde el menu Inicio o esperar a la siguiente comprobacion automatica."
            return 'Continue'
        }
        $answer = [Windows.Forms.MessageBox]::Show("Atlas $($release.version) esta disponible y su manifiesto es autentico. Se descargara y verificara el instalador. Atlas Files, el Dock, Task Manager y Atlas Clips se cerraran temporalmente si estan abiertos y Windows solicitara autorizacion. ¿Actualizar ahora?", 'Atlas', 'YesNo', 'Question')
        if ($answer -ne 'Yes') { return 'Continue' }
        $progress = New-ProgressWindow
        $progress.Form.Show()
        Set-ProgressWindow $progress "Preparando Atlas $($release.version)" 0
        $package = Join-Path $directory $release.file
        if (-not (Receive-File "$base/download/v$($release.version)/$($release.file)" $package $release.size $progress $release.size)) { throw 'El instalador publicado no esta disponible.' }
        Set-ProgressWindow $progress 'Verificando la firma y la integridad...' 100
        & $updater verify-installed $manifest $signature $directory | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'La integridad del instalador no coincide.' }
        $progress.Form.Hide()
        $processes = @(Get-AtlasProcesses)
        $files = @($processes | Where-Object { $_.Name -in @('rustyfiles.exe','directlook.exe','rustyfiles-shellguard.exe','rustyfiles-launcher.exe','rustyfiles-open.exe') })
        $modules = @($processes | Where-Object { $_.SessionId -ne $session -or ($_.Name -eq 'atlas.exe' -and $_.ProcessId -ne $mainPid) })
        if ($modules.Count) { throw 'Cierra los demas centros de Atlas antes de actualizar.' }
        if ($files.Count) {
            $restartFiles = $true
            $closer = Start-Process -FilePath (Join-Path $PSScriptRoot 'rustyfiles.exe') -ArgumentList '--atlas-close-files' -WindowStyle Hidden -PassThru -Wait
            if ($closer.ExitCode -ne 0) { throw 'Atlas Files no se pudo cerrar.' }
            for ($i = 0; $i -lt 30; $i++) {
                $remaining = @(Get-AtlasProcesses | Where-Object { $_.Name -in @('rustyfiles.exe','directlook.exe','rustyfiles-shellguard.exe','rustyfiles-launcher.exe','rustyfiles-open.exe') })
                if (-not $remaining.Count) { break }
                Start-Sleep -Seconds 1
            }
            if ($remaining.Count) { throw 'Atlas Files sigue ocupado. Vuelve a intentar cuando terminen las operaciones.' }
        }
        $clips = @($processes | Where-Object { $_.Name -in @('atlas-clips.exe','atlas-clips-recorder.exe') })
        if ($clips.Count) {
            $restartRecorder = @($clips | Where-Object { $_.Name -eq 'atlas-clips-recorder.exe' }).Count -gt 0
            Start-Process -FilePath (Join-Path $PSScriptRoot 'atlas-clips-recorder.exe') -ArgumentList '--orden','salir' -WindowStyle Hidden -Wait
            foreach ($item in @($clips | Where-Object { $_.Name -eq 'atlas-clips.exe' })) {
                $library = Get-Process -Id $item.ProcessId -ErrorAction SilentlyContinue
                if ($library) { $library.CloseMainWindow() | Out-Null }
            }
            for ($i = 0; $i -lt 30; $i++) {
                $remaining = @(Get-AtlasProcesses | Where-Object { $_.Name -in @('atlas-clips.exe','atlas-clips-recorder.exe') })
                if (-not $remaining.Count) { break }
                Start-Sleep -Seconds 1
            }
            if ($remaining.Count) { throw 'Atlas Clips sigue ocupado. Cierralo y vuelve a intentarlo.' }
        }
        if ($mainPid -gt 0) {
            $launcher = Get-Process -Id $mainPid -ErrorAction SilentlyContinue
            if ($launcher -and $launcher.Path -ieq (Join-Path $PSScriptRoot 'atlas.exe')) {
                if (-not $launcher.CloseMainWindow() -or -not $launcher.WaitForExit(15000)) { throw 'Cierra Atlas y vuelve a intentar la actualizacion.' }
                $restart = $true
            }
        }
        if (@(Get-AtlasProcesses | Where-Object { -not (Test-AtlasManagerImageName $_.Name) }).Count) { throw 'Hay modulos de Atlas abiertos.' }
        $progress.Form.Show()
        Set-ProgressWindow $progress 'Instalando la actualizacion verificada...' 100
        & $updater apply-installed $manifest $signature $directory
        if ($LASTEXITCODE -ne 0) { throw 'No se completo la instalacion. Revisa las integraciones de Windows y vuelve a intentarlo.' }
        $updated = Get-RegisteredApplication
        if ($updated.Version -ne $release.version) { throw 'La version registrada no coincide con la actualizacion.' }
        $progress.Form.Hide()
        $restart = $false
        if (-not (Start-VerifiedAtlas)) {
            if (-not (Invoke-StartupRecovery)) { throw 'La nueva version no inicio y no se pudo recuperar la anterior.' }
            Add-UpdateHistory $updated.Version 'recovered'
            Show-Notice 'Atlas recupero la version anterior porque la actualizacion no pudo iniciar.'
            [void](Start-RegisteredAtlas)
        } else {
            Add-UpdateHistory $updated.Version 'installed'
            Show-Notice "Atlas $($updated.Version) se actualizo correctamente."
        }
        if ($restartRecorder) {
            $restartRecorder = $false
            try { Start-Process -FilePath (Join-Path (Get-RegisteredApplication).Directory 'atlas-clips-recorder.exe') } catch { }
        }
        if ($restartFiles) {
            $restartFiles = $false
            try { Start-RegisteredFiles } catch { Show-Notice 'Abre Atlas Files desde el menu Inicio para continuar.' }
        }
        if ($manager) {
            try {
                $argus = Join-Path (Get-RegisteredApplication).Directory 'argus.exe'
                Start-Process -FilePath $argus -ArgumentList '--identifier', 'dev.atlas.system', '--hidden'
            } catch { Show-Notice 'Abre Atlas Task Manager desde el menu Inicio para continuar.' }
        }
        return 'Stop'
    } catch {
        if ($release -and $release.version) { Add-UpdateHistory $release.version 'failed' }
        if ($progress) { $progress.Form.Hide() }
        if (-not $Automatic -or $package -or $restart) { Show-Notice "No se pudo actualizar Atlas. $($_.Exception.Message)" }
        if ($restartRecorder) {
            $restartRecorder = $false
            try { Start-Process -FilePath (Join-Path (Get-RegisteredApplication).Directory 'atlas-clips-recorder.exe') } catch { }
        }
        if ($restartFiles) {
            try { Start-RegisteredFiles } catch { Show-Notice 'Abre Atlas Files desde el menu Inicio para continuar.' }
        }
        if ($restart) {
            try { [void](Start-RegisteredAtlas) } catch { Show-Notice 'Abre Atlas desde el menu Inicio para continuar.' }
            return 'Stop'
        }
        return 'Continue'
    } finally {
        if ($progress) { $progress.Form.Dispose() }
        foreach ($file in @($manifest, $signature, $package)) {
            if ($file -and (Test-Path -LiteralPath $file -PathType Leaf)) { Remove-Item -LiteralPath $file -ErrorAction SilentlyContinue }
        }
        if (Test-Path -LiteralPath $directory) { try { [IO.Directory]::Delete($directory, $false) } catch { } }
    }
}

try {
    do {
        $delay = 180
        try {
            try { $ownsMutex = $mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $ownsMutex = $true }
            if ($ownsMutex) {
                if ((Invoke-UpdateCheck) -eq 'Stop' -or -not $Automatic -or $SingleCheck) { break }
            } elseif (-not $Automatic) {
                Show-Notice 'Atlas ya esta comprobando actualizaciones.'
                break
            } elseif ($SingleCheck) {
                break
            } else {
                $delay = 1
            }
        } finally {
            if ($ownsMutex) { $mutex.ReleaseMutex(); $ownsMutex = $false }
        }
        for ($i = 0; $i -lt $delay; $i++) {
            Start-Sleep -Seconds 10
            $launcher = Get-Process -Id $LauncherPid -ErrorAction SilentlyContinue
            if (-not $launcher -or $launcher.Path -ine (Join-Path $PSScriptRoot 'atlas.exe')) { return }
        }
    } while ($Automatic)
} finally {
    $mutex.Dispose()
    $client.Dispose()
}

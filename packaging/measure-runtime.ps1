param([Parameter(Mandatory)][string]$Baseline, [Parameter(Mandatory)][string]$Candidate, [Parameter(Mandatory)][string]$Output)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS -or -not $env:RUNNER_TEMP) { throw 'Runtime measurement is limited to the isolated GitHub runner.' }
$root = Join-Path $env:RUNNER_TEMP ('atlas-runtime-measure-' + [guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($root) | Out-Null
function Measure-Atlas([string]$Directory, [string]$Kind, [int]$Trial) {
    $directory = (Resolve-Path -LiteralPath $Directory).Path
    $profile = Join-Path $root ([guid]::NewGuid().ToString('N'))
    [IO.Directory]::CreateDirectory($profile) | Out-Null
    $env:RUSTYFILES_CONFIG_DIR = $profile
    $env:RUSTYFILES_DESKTOP_DIR = $profile
    $env:RUSTYFILES_COVER_REAL_DESKTOP = '0'
    $env:RUSTYFILES_NO_DOCK = '1'
    $env:RUSTYFILES_MULTI_INSTANCE = '1'
    $env:RUSTYFILES_INSTANCE = 'atlas-measure'
    $settings = @'
    dock_enabled = false
    dock_one_switch = true
    dock_reserve = false
    dock_adaptive_tone = false
    shell_desktop_cover = false
    shell_hide_taskbar = false
    shell_win_key = false
    shell_own_switcher = false
    shell_tray_host = false
    shell_volume_keys = false
    ferry_enabled = false
'@
    $settings = ($settings -split "`n" | ForEach-Object { $_.Trim() }) -join "`n"
    if ($Kind -eq 'Dock') { $settings = $settings.Replace('dock_enabled = false','dock_enabled = true') }
    [IO.File]::WriteAllText((Join-Path $profile 'settings.toml'), $settings)
    $exe = Join-Path $directory 'rustyfiles.exe'
    $arguments = if ($Kind -eq 'Dock') { '--dock' } else { '"' + $profile + '"' }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process -FilePath $exe -ArgumentList $arguments -PassThru -WorkingDirectory $directory
    try {
        $ready = $false
        try { $ready = $process.WaitForInputIdle(15000) } catch { }
        $startup = if ($ready -and -not $process.HasExited) { $clock.Elapsed.TotalMilliseconds } else { $null }
        if (-not $startup) { return @{kind=$Kind;trial=$Trial;startupMs=$null;cpuPercent=$null;workingSetMiB=$null;status='Message loop unavailable'} }
        Start-Sleep -Seconds 5
        $process.Refresh()
        if ($process.HasExited) { return @{kind=$Kind;trial=$Trial;startupMs=$startup;cpuPercent=$null;workingSetMiB=$null;status='Process exited'} }
        $initial = $process.TotalProcessorTime.TotalMilliseconds
        $sample = [Diagnostics.Stopwatch]::StartNew()
        $memory = @()
        for ($i=0; $i -lt 10; $i++) {
            Start-Sleep -Seconds 1
            $process.Refresh()
            if ($process.HasExited) { return @{kind=$Kind;trial=$Trial;startupMs=$startup;cpuPercent=$null;workingSetMiB=$null;status='Process exited'} }
            $memory += $process.WorkingSet64 / 1MB
        }
        $cpu = 100 * ($process.TotalProcessorTime.TotalMilliseconds - $initial) / $sample.Elapsed.TotalMilliseconds / [Environment]::ProcessorCount
        return @{kind=$Kind;trial=$Trial;startupMs=[math]::Round($startup,2);cpuPercent=[math]::Round($cpu,3);workingSetMiB=[math]::Round(($memory | Measure-Object -Average).Average,2);status='Measured'}
    } finally {
        if (-not $process.HasExited) { [void]$process.CloseMainWindow(); if (-not $process.WaitForExit(2000)) { $process.Kill(); $process.WaitForExit() } }
        $process.Dispose()
    }
}
$results = @()
foreach ($trial in 1..3) {
    foreach ($kind in 'Files','Dock') {
        foreach ($entry in @(@{label='baseline';directory=$Baseline},@{label='candidate';directory=$Candidate})) {
            $measurement = Measure-Atlas $entry.directory $kind $trial
            $measurement['version'] = $entry.label
            $results += $measurement
        }
    }
}
$results | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $Output -Encoding utf8
$results | ForEach-Object { Write-Host (($_.version, $_.kind, $_.trial, $_.status, $_.startupMs, $_.cpuPercent, $_.workingSetMiB) -join ' | ') }

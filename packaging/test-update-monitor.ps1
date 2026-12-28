$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'atlas-integrations.ps1') -Mode Library

function Assert-True($Condition, [string]$Message) { if (-not $Condition) { throw $Message } }

$action = Get-UpdateTaskAction
$task = [pscustomobject]@{ TaskPath='\'; TaskName='Atlas Updates S-1-5-21-1-2-3-1001'; Actions=@($action) }
Assert-True (Test-AtlasUpdateTask $task) 'Expected Atlas update task'
$task.TaskName = 'Atlas Updates unrelated'
Assert-True (-not (Test-AtlasUpdateTask $task)) 'Unrelated task must be preserved'
$task.TaskName = 'Atlas Updates S-1-5-21-1-2-3-1001'
$task.Actions[0].Arguments = '-NoProfile -File "C:\Other\update.ps1"'
Assert-True (-not (Test-AtlasUpdateTask $task)) 'Foreign task action must be preserved'
Assert-True ((Split-Path -Leaf (Get-UpdateTaskAction).Execute) -ieq 'atlas-updater.exe') 'Update task must run the Atlas updater'
foreach ($previous in @((Get-ScriptUpdateTaskAction), (Get-HeadlessUpdateTaskAction))) {
    $task.Actions = @($previous)
    Assert-True (Test-AtlasUpdateTask $task) 'Previous Atlas task must be recognised for replacement'
    Assert-True (-not (Test-TaskAction $task (Get-UpdateTaskAction))) 'Previous Atlas task must be registered again'
}

. (Join-Path $PSScriptRoot 'atlas-check-updates.ps1') -Library
$now = [DateTimeOffset]::UtcNow
Assert-True (Test-UpdateCheckDue '' '' '2.0.3' $now) 'First check should run'
Assert-True (-not (Test-UpdateCheckDue '2.0.3' ($now.AddMinutes(-1).ToString('o')) '2.0.3' $now)) 'Repeated check should wait'
Assert-True (Test-UpdateCheckDue '2.0.3' ($now.AddMinutes(-10).ToString('o')) '2.0.3' $now) 'Check should run after cooldown'
Assert-True (Test-UpdateCheckDue '2.0.2' ($now.ToString('o')) '2.0.3' $now) 'New installed version should be checked'
Assert-True (Test-UpdateCheckDue '2.0.3' ($now.AddMinutes(1).ToString('o')) '2.0.3' $now) 'Clock rollback should not prevent checking'
Assert-True (Test-UpdateCheckDue '2.0.3' 'invalid' '2.0.3' $now) 'Invalid timestamp should not prevent checking'

$application = 'C:\Program Files\Atlas\app-2.0.3'
$privileged = 'C:\Program Files\Atlas System Privileged'
$session = 1
$manager = [pscustomobject]@{Name='argus-admin.exe';ExecutablePath="$privileged\runtime\dev.atlas.system\S-1-5-21-1-2-3-1001\argus-admin.exe";SessionId=$session}
Assert-True (Test-AtlasInteractiveProcess $manager $application $privileged $session) 'Elevated administrator UI must block update'
$manager.ExecutablePath = $null
Assert-True (Test-AtlasInteractiveProcess $manager $application $privileged $session) 'Inaccessible elevated UI in the current session must block update'
$manager.Name = 'argus-taskmgr-ui.old-2.exe'
Assert-True (Test-AtlasInteractiveProcess $manager $application $privileged $session) 'Running previous protected UI copy must block update'
$manager.ExecutablePath = 'C:\Program Files\Argus Privileged\argus-admin.exe'
Assert-True (-not (Test-AtlasInteractiveProcess $manager $application $privileged $session)) 'Known foreign executable must be ignored'
$manager.Name = 'argus.exe'
$manager.ExecutablePath = 'C:\Program Files\Atlas\app-2.0.2\argus.exe'
Assert-True (Test-AtlasInteractiveProcess $manager $application $privileged $session) 'Previous version of Atlas UI must block update'
foreach ($name in 'atlas-clips.exe','atlas-clips-recorder.exe') {
    $clips = [pscustomobject]@{Name=$name;ExecutablePath=(Join-Path $application $name);SessionId=$session}
    Assert-True (Test-AtlasInteractiveProcess $clips $application $privileged $session) 'Atlas Clips must be closed before an update'
}
$manager.Name = 'argus-service.exe'
$manager.ExecutablePath = "$privileged\argus-service.exe"
Assert-True (-not (Test-AtlasInteractiveProcess $manager $application $privileged $session)) 'Privileged background service must remain running during update'
$manager.Name = 'argus-admin-run.exe'
Assert-True (-not (Test-AtlasManagerImageName $manager.Name)) 'Launch helpers must not be classified as UI'

Write-Host "Atlas update monitor fixtures passed."

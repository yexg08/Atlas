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

. (Join-Path $PSScriptRoot 'atlas-check-updates.ps1') -Library
$now = [DateTimeOffset]::UtcNow
Assert-True (Test-UpdateCheckDue '' '' '2.0.3' $now) 'First check should run'
Assert-True (-not (Test-UpdateCheckDue '2.0.3' ($now.AddMinutes(-1).ToString('o')) '2.0.3' $now)) 'Repeated check should wait'
Assert-True (Test-UpdateCheckDue '2.0.3' ($now.AddMinutes(-10).ToString('o')) '2.0.3' $now) 'Check should run after cooldown'
Assert-True (Test-UpdateCheckDue '2.0.2' ($now.ToString('o')) '2.0.3' $now) 'New installed version should be checked'
Assert-True (Test-UpdateCheckDue '2.0.3' ($now.AddMinutes(1).ToString('o')) '2.0.3' $now) 'Clock rollback should not prevent checking'
Assert-True (Test-UpdateCheckDue '2.0.3' 'invalid' '2.0.3' $now) 'Invalid timestamp should not prevent checking'

Write-Host "Atlas update monitor fixtures passed."

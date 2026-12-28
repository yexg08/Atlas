$ErrorActionPreference = 'Stop'
$tokens = $null; $errors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'atlas-maintenance.ps1'),[ref]$tokens,[ref]$errors)
if ($errors.Count) { throw 'Maintenance script syntax invalid' }
$function = $ast.Find({param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Test-CandidatePackage'}, $true)
. ([scriptblock]::Create($function.Extent.Text))
foreach ($name in 'Get-VersionedCommand','Test-AtlasCommand') {
    $other = $ast.Find({param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq $name}, $true)
    . ([scriptblock]::Create($other.Extent.Text))
}
$old = 'C:\Program Files\Atlas\app-3.2.0'; $application = 'C:\Program Files\Atlas\app-3.3.0'
$startup = '"' + $old + '\atlas-clips-recorder.exe"'
$moved = Get-VersionedCommand $startup $old $application
if ($moved -cne ('"' + $application + '\atlas-clips-recorder.exe"')) { throw "The recorder keeps starting from the old version: $moved" }
if (-not (Test-AtlasCommand $moved) -or (Test-AtlasCommand $startup)) { throw 'The uninstaller does not recognize the startup entry of the recorder' }
$application = Join-Path ([IO.Path]::GetTempPath()) ('AtlasPackageTest-' + [guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($application) | Out-Null
$names = @('atlas.exe','argus.exe','rustyfiles.exe','directlook.exe','rustyfiles-elevated.exe','rustyfiles-shellguard.exe','rustyfiles-launcher.exe','rustyfiles-open.exe','rustyfiles_dialog.dll','atlas-update.exe','atlas-updater.exe','atlas-clips.exe','atlas-clips-recorder.exe')
$script:probe = $false
function Invoke-AtlasHelper { $script:probe = $true }
try {
    $manifest = foreach ($name in $names) {
        $path = Join-Path $application $name
        [IO.File]::WriteAllText($path,$name)
        @{file=$name;size=(Get-Item $path).Length;sha256=(Get-FileHash $path).Hash}
    }
    $manifest | ConvertTo-Json | Set-Content (Join-Path $application 'SHA256.json')
    Test-CandidatePackage
    if (-not $script:probe) { throw 'Health probe was skipped' }
    $script:probe = $false
    [IO.File]::WriteAllText((Join-Path $application 'atlas.exe'),'tampered')
    $failed = $false
    try { Test-CandidatePackage } catch { $failed = $true }
    if (-not $failed -or $script:probe) { throw 'Tampered candidate reached executable probe' }
    Write-Host 'Atlas candidate verification passed.'
} finally {
    foreach ($name in $names + @('SHA256.json')) { Remove-Item -LiteralPath (Join-Path $application $name) -ErrorAction SilentlyContinue }
    [IO.Directory]::Delete($application,$false)
}
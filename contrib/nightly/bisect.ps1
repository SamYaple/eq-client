# bisect.ps1: finds the commit that brought a defect or a slowdown, unattended, between a revision
# known good and one known bad.
#
# Works only in its own worktree, <workspace>\wt\bisect-<name>, which it makes, moves from revision to
# revision and removes; no other checkout is touched. Both ends are tested first, three times each:
# the search starts only when they answer differently and the same way every time. Revisions are taken
# along main's own line (--first-parent), so the answer is one merged change.
#
# A reproducer, one of:
#   -Script FILE     a .ps1 run in the worktree at each revision. Exit 0: fine. 1: the defect. 125, or a
#                    script that throws: this revision cannot be judged. 77: something the test needs is missing, such as an
#                    EverQuest installation, which stops the search. Any other exit is a broken setup and
#                    skips the revision.
#   -Test NAME       a focused test: `cargo test -p PACKAGE NAME -- --exact`. A revision that does not
#                    build, or has no such test, is skipped and never counted as the defect. -Patch FILE
#                    applies a diff first, for a test newer than the range.
#   -Scene NAME      a bench scene of nightly-config.json; -Metric names the figure (mean_ms). Each
#                    revision is measured in turns with the good end, so the machine's drift shows as
#                    noise and not as a verdict.
#
#   bisect.ps1 -Name slow-qeynos -Good 432b6bc3 -Bad 56c8d75e -Scene qeynos2-plain
#   bisect.ps1 -Name lost-loot -Good v0.1.0 -Bad origin/main -Package eq-client-state -Test loot::tests::keeps_the_last
#   bisect.ps1 -Name slow-qeynos -Resume       go on after -Until or a restart
#
# Never connects to a server: the bench is offline, the login variables are cleared, and the client's
# settings folder is an empty one. A script that names --online is refused.
#
# Output: bisect\<name>\ beside this script: report.md, state.json (every answer, for -Resume), logs.
# Exit 0: first bad commit found. 3: only a range. 4: the ends are not a stable good and bad. 5: stopped
# (time, missing assets).
param(
    [Parameter(Mandatory)][ValidatePattern('^[a-z0-9][a-z0-9-]*$')][string]$Name,
    [string]$Good,
    [string]$Bad,
    [string]$Script,
    [string]$Test,
    [string]$Package = 'eq-client-render',
    [string]$Patch,
    [string]$Scene,
    [string]$Metric = 'mean_ms',
    # Tests of one revision; a revision whose answers differ is skipped as unstable.
    [int]$Repeats = 0,
    [int]$TimeoutMinutes = 30,
    # Stop starting new revisions at this time today (or tomorrow, once past), such as 16:50.
    [string]$Until,
    [switch]$Resume,
    [switch]$NoFetch,
    [switch]$KeepWorktree
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

$Here = $PSScriptRoot
$Workspace = Split-Path -Parent (Split-Path -Parent $Here)
$Main = Join-Path (Join-Path $Workspace 'repos') 'eq-client'
$Toolchain = '+1.99.0'
$ConfigFile = Join-Path $Here 'nightly-config.json'
$Config = if (Test-Path -LiteralPath $ConfigFile) { Get-Content -LiteralPath $ConfigFile -Raw | ConvertFrom-Json } else { [pscustomobject]@{} }
. (Join-Path $Here 'nightly-lib.ps1')
. (Join-Path $Here 'perf-history.ps1')
. (Join-Path $Here 'bisect-lib.ps1')

$RunDir = Join-Path (Join-Path $Here 'bisect') $Name
$StateFile = Join-Path $RunDir 'state.json'
$Results = [ordered]@{ busy_waited_minutes = 0; busy_notes = @(); problems = @() }
$WorktreeName = "bisect-$Name"
$Slot = Join-Path (Join-Path $Workspace 'wt') $WorktreeName
$Target = Join-Path $Slot 'target'
$Wt = Join-Path $Workspace '.local\tools\wt.ps1'
$UseWt = (Test-Path -LiteralPath $Wt) -and [bool](Get-Command pwsh -ErrorAction SilentlyContinue)
$Marker = Join-Path $RunDir 'worktree.txt'

if ($Resume) {
    if (-not (Test-Path -LiteralPath $StateFile)) { throw "Nothing to resume: no $StateFile." }
    $State = Read-State $StateFile
} else {
    if (Test-Path -LiteralPath $StateFile) { throw "bisect\$Name exists. Go on with -Resume, or choose another -Name." }
    $kinds = @($Script, $Test, $Scene | Where-Object { $_ })
    if ($kinds.Count -ne 1) { throw 'Give one reproducer: -Script, -Test or -Scene.' }
    if ($Scene -and -not (Get-Limits).Contains($Metric)) { throw "-Metric is one of: $(@((Get-Limits).Keys) -join ', ')." }
    if (-not $Good -or -not $Bad) { throw 'Give both ends: -Good and -Bad.' }
    New-Item -ItemType Directory -Force -Path $RunDir | Out-Null
    if (-not $NoFetch) { Invoke-Git $Main 'fetch', '--quiet', 'origin' | Out-Null }
    $State = New-State
    # The reproducer is copied, so an edit halfway through does not change the question.
    foreach ($file in 'Script', 'Patch') {
        $path = $State.reproducer[$file.ToLower()]
        if ($path) {
            $copy = Join-Path $RunDir ($file.ToLower() + [IO.Path]::GetExtension($path))
            Copy-Item -LiteralPath $path -Destination $copy
            $State.reproducer[$file.ToLower()] = $copy
        }
    }
    Save-State
}
if ($State.reproducer.script -and (Get-Content -LiteralPath $State.reproducer.script -Raw) -match '--online\b') {
    throw 'The script names --online. A bisect never connects to a server.'
}
$Deadline = Get-Deadline $Until
$script:QuietDeadline = if ($Deadline) { $Deadline } else { (Get-Date).AddHours(12) }

# No login, no one's settings, CI's build environment; all put back at the end, for whoever runs this
# from a shell of their own.
$before = @{}
foreach ($variable in 'EQ_ACCOUNT', 'EQ_PASSWORD', 'EQ_CLIENT_SETTINGS_DIR', 'EQ_BISECT_REVISION', 'CARGO_PROFILE_DEV_DEBUG',
    'CARGO_PROFILE_TEST_DEBUG', 'CARGO_TERM_COLOR', 'CARGO_TARGET_DIR') {
    $before[$variable] = [Environment]::GetEnvironmentVariable($variable)
}
foreach ($variable in 'EQ_ACCOUNT', 'EQ_PASSWORD') {
    [Environment]::SetEnvironmentVariable($variable, $null)
}
$env:EQ_CLIENT_SETTINGS_DIR = Join-Path $RunDir 'settings'
New-Item -ItemType Directory -Force -Path $env:EQ_CLIENT_SETTINGS_DIR | Out-Null
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_PROFILE_TEST_DEBUG = '0'
$env:CARGO_TERM_COLOR = 'never'
$env:CARGO_TARGET_DIR = $Target

$code = 5
try {
    $code = Invoke-Search
} catch {
    $State.outcome = 'stopped'
    $State.why = '{0} {1}' -f $_.Exception.Message, $_.InvocationInfo.PositionMessage
} finally {
    foreach ($variable in $before.Keys) { [Environment]::SetEnvironmentVariable($variable, $before[$variable]) }
    # A stopped search keeps its worktree, whose build the next start can use.
    if (-not $KeepWorktree -and $State.outcome -ne 'stopped') { Remove-OwnWorktree }
    Save-State
    $report = Format-BisectReport
    Set-Content -LiteralPath (Join-Path $RunDir 'report.md') -Value $report -Encoding UTF8
}
$report
exit $code

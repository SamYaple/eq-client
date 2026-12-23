# nightly.ps1: an unattended nightly run of eq-client main on a Windows development PC.
#
#   1. Move its own worktree, <workspace>\wt\nightly (target wt\nightly\target), to the newest main,
#      with .local\tools\wt.ps1 when the PC has it (shared sccache cache), else with plain git.
#   2. Run CI's Windows checks with CI's toolchain and env: strict clippy, the full test suite, and the
#      movement crate alone. Times each step.
#   3. Build the release client and measure fixed offline scenes with --bench: frame times (mean, p95,
#      p99, worst, hitches) and the process's peak memory, `repeats` runs each (nightly-config.json), median and slowest run kept.
#   4. Compare with budgets.json, with the previous night and with a kept good build
#      (perf-history.ps1): a scene that looks slower is measured again side by side with that build,
#      and only a confirmed slowdown is reported, with the commits it can have come from.
#   5. A smoke login on a local EQEmu test server (config smoke_login, off by default): log in with the
#      release client in the background, enter the world, camp out, time it.
#   6. Compare the client's offline scenes with the pictures a person approved (visual-checks.ps1; config
#      visual_checks, off by default). A changed scene is reported; no approved picture is ever changed.
#   7. Check what a release depends on besides our own code (supply-checks.ps1): the locked packages'
#      advisories and licenses, the files the Linux package downloads, and whether the client builds
#      against the newest eq-network main.
#
# The bench is offline. The smoke login is the only step that connects to a game server, and it refuses
# any login server that is not on a private, loopback or Tailscale (100.64.0.0/10) address.
#
# Install: copy this folder to <workspace>\.local\nightly, write nightly-config.json from
# nightly-config.example.json, run install-task.ps1. Output: runs\<yyyy-MM-dd>\ here (logs,
# results.json, report.md), plus latest.md / latest.json in the config's report_copy_dir.
#
#   nightly.ps1                 full run
#   nightly.ps1 -SkipTests      build + bench only (quick check of the bench part)
#   nightly.ps1 -SkipBench      checks and smoke login only
#   nightly.ps1 -SkipTests -SkipBench   smoke login, screenshots and supply checks (still builds the release client)
#   nightly.ps1 -SkipTests -SkipBench -SkipSmoke -SkipVisual   supply checks only
#   nightly.ps1 -Head origin/<branch>   the same run on a branch
param(
    # What to check out; a branch here tries the run on work before it reaches main.
    [string]$Head = 'origin/main',
    [switch]$SkipTests,
    [switch]$SkipBench,
    [switch]$SkipSupply,
    [switch]$SkipSmoke,
    [switch]$SkipVisual,
    [switch]$NoFetch,
    # Take this scene's present speed as its new level, after a slowdown worth its price: writes one
    # line to history.jsonl and runs nothing.
    [string]$Accept
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

# Installed as <workspace>\.local\nightly\nightly.ps1, beside <workspace>\repos\eq-client.
$Here = $PSScriptRoot
$Workspace = Split-Path -Parent (Split-Path -Parent $Here)
$Main = Join-Path $Workspace 'repos\eq-client'
$Toolchain = '+1.99.0'
$Config = Get-Content -LiteralPath (Join-Path $Here 'nightly-config.json') -Raw | ConvertFrom-Json
. (Join-Path $Here 'nightly-lib.ps1')
. (Join-Path $Here 'perf-history.ps1')
if ($Accept) {
    if (@($Config.scenes | ForEach-Object name) -cnotcontains $Accept) { throw "The config has no scene '$Accept'." }
    Add-History ([ordered]@{ scene = $Accept; date = (Get-Date -Format 'yyyy-MM-dd'); verdict = 'accepted' })
    "The next clean night sets the level of $Accept."
    return
}
# The run's own worktree and its own target, under <workspace>\wt like every other task's
# (never under repos\, whose cargo config points every build at one shared target).
$WorktreeName = Get-Field $Config 'worktree' 'nightly'
$Slot = Join-Path $Workspace "wt\$WorktreeName"
$Target = Join-Path $Slot 'target'
# wt.ps1 (PowerShell 7) makes and moves worktrees and lists them for the shared sccache cache.
$Wt = Join-Path $Workspace '.local\tools\wt.ps1'
$UseWt = (Test-Path -LiteralPath $Wt) -and [bool](Get-Command pwsh -ErrorAction SilentlyContinue)
# Where a copy of the newest report goes for whoever reads it in the morning; none by default.
$Outbox = if ($Config.PSObject.Properties['report_copy_dir']) { $Config.report_copy_dir } else { $null }

$Date = Get-Date -Format 'yyyy-MM-dd'
$RunDir = Join-Path $Here "runs\$Date"
New-Item -ItemType Directory -Force -Path $RunDir | Out-Null
if ($Outbox) { New-Item -ItemType Directory -Force -Path $Outbox | Out-Null }
$Lock = Join-Path $Here 'nightly.lock'
if (Test-Path -LiteralPath $Lock) {
    $age = (Get-Date) - (Get-Item -LiteralPath $Lock).LastWriteTime
    if ($age.TotalHours -lt 6) { throw "Another nightly run holds $Lock (started $([int]$age.TotalMinutes) min ago)." }
}
Set-Content -LiteralPath $Lock -Value $PID
# Everything the run prints, errors included, for when a run ends without its report.
try { Start-Transcript -LiteralPath (Join-Path $RunDir 'transcript.log') -Append | Out-Null } catch { }

$Started = Get-Date
$Results = [ordered]@{
    date = $Date
    started = $Started.ToString('yyyy-MM-ddTHH:mm:ssK')
    machine = $env:COMPUTERNAME
    head = $null
    network_pin = $null
    steps = @()
    bench = @()
    smoke = $null
    visual_lines = @()
    supply_lines = @()
    busy_waited_minutes = 0
    busy_notes = @()
    problems = @()
}

try {
    # 1. The newest main in the nightly worktree. wt.ps1 always fetches first.
    $exists = Test-Path -LiteralPath (Join-Path $Slot '.git')
    if ($UseWt -and -not ($exists -and $NoFetch)) {
        $verb = if ($exists) { 'go' } else { 'new' }
        Invoke-Wt @($verb, $WorktreeName, '-Ref', $Head) | Out-Null
    } else {
        if (-not $NoFetch) { Invoke-Git $Main 'fetch', '--quiet', 'origin' | Out-Null }
        if (-not $exists) { Invoke-Git $Main 'worktree', 'add', '--detach', $Slot, $Head | Out-Null }
        Invoke-Git $Slot 'checkout', '--quiet', '--detach', '--force', $Head | Out-Null
    }
    if ($Head -ne 'origin/main') { $Results.ref = $Head }
    $Results.head = (Invoke-Git $Slot 'rev-parse', '--short=8', 'HEAD').Trim()
    $pin = Select-String -LiteralPath (Join-Path $Slot 'Cargo.toml') -Pattern 'eq-network = \{.*rev = "([0-9a-f]+)"' | Select-Object -First 1
    if ($pin) { $Results.network_pin = $pin.Matches[0].Groups[1].Value.Substring(0, 8) }

    # CI's env (ci.yml) and this worktree's own target (cargo's default there; named so that
    # no CARGO_TARGET_DIR set elsewhere can move it).
    $env:CARGO_INCREMENTAL = '0'
    $env:CARGO_PROFILE_DEV_DEBUG = '0'
    $env:CARGO_PROFILE_TEST_DEBUG = '0'
    $env:CARGO_TARGET_DIR = $Target
    $env:CARGO_TERM_COLOR = 'never'

    # 2. CI's Windows checks, in CI's order.
    if (-not $SkipTests) {
        Invoke-Step 'clippy' 'cargo' @($Toolchain, 'clippy', '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings') $Slot | Out-Null
        $t = Invoke-Step 'test' 'cargo' @($Toolchain, 'test', '--workspace', '--locked', '--no-fail-fast') $Slot
        $t.tests = Read-TestLog (Join-Path $RunDir 'test.log')
        Invoke-Step 'clippy-movement' 'cargo' @($Toolchain, 'clippy', '-p', 'eq-client-movement', '--all-targets', '--locked', '--', '-D', 'warnings') $Slot | Out-Null
        $m = Invoke-Step 'test-movement' 'cargo' @($Toolchain, 'test', '-p', 'eq-client-movement', '--locked') $Slot
        $m.tests = Read-TestLog (Join-Path $RunDir 'test-movement.log')
    }

    # 3. Release build (for the bench, the smoke login and the screenshots) and the bench scenes.
    $smoke = Get-Field $Config 'smoke_login'
    $smokeOn = [bool](Get-Field $smoke 'enabled' $false) -and -not $SkipSmoke
    $exe = Join-Path $Target 'release\eq-client.exe'
    $built = $false
    $visualOn = [bool](Get-Field (Get-Field $Config 'visual_checks') 'enabled' $false) -and -not $SkipVisual
    if (-not $SkipBench -or $smokeOn -or $visualOn) {
        $env:CARGO_INCREMENTAL = $null
        $b = Invoke-Step 'build-release' 'cargo' @($Toolchain, 'build', '--release', '-p', 'eq-client', '--locked') $Slot
        $built = $b.ok
    }
    if (-not $SkipBench) {
        # Another client or a build on the machine skews the figures: before each run, wait for it to
        # end, up to busy_wait_minutes in all.
        $script:QuietDeadline = (Get-Date).AddMinutes([double](Get-Field $Config 'busy_wait_minutes' 60))
        if (-not $built) {
            Add-Problem 'bench skipped: the release build failed'
        } elseif (-not ((cmd.exe /d /c "`"$exe`" --help 2>&1" | Out-String) -match '--bench')) {
            Add-Problem 'bench skipped: this main has no --bench yet'
        } else {
            foreach ($scene in $Config.scenes) {
                $runs = @()
                Wait-Quiet | Out-Null
                $load = Get-IdleLoad
                for ($i = 1; $i -le $Config.repeats; $i++) {
                    $busy = Wait-Quiet
                    # Not $run: PowerShell names ignore case, and $Run once held the run folder.
                    try {
                        $measured = Measure-Scene $exe $scene $i
                    } catch {
                        # One run that cannot start costs that run, not the night.
                        $measured = [ordered]@{ scene = $scene.name; run = $i; ok = $false; killed = $false
                            exit = ('error: {0}' -f $_.Exception.Message) }
                    }
                    if (-not $busy) { $busy = Get-Busy }
                    if ($busy) { $measured.busy = $busy }
                    $runs += $measured
                }
                $joined = Join-Scene $scene $runs
                if ($null -ne $load) { $joined.idle_load = $load }
                $Results.bench += $joined
            }
            try { Test-Regressions $exe } catch {
                Add-Problem ('the regression check stopped: {0} {1}' -f $_.Exception.Message, $_.InvocationInfo.PositionMessage)
            }
        }
    }

    # 5. Smoke login on a local EQEmu test server.
    if (-not $smokeOn) {
        $Results.smoke = if ($SkipSmoke) { 'skipped (-SkipSmoke)' } else { Get-Field $smoke 'off_reason' 'off' }
    } elseif (-not $built) {
        $Results.smoke = 'skipped: the release build failed'
        Add-Problem 'smoke login skipped: the release build failed'
    } else {
        try {
            $Results.smoke_login = Invoke-SmokeLogin $exe $smoke
            # A character left linkdead by a run that was cut short (a killed client stays in the world
            # for a while) can refuse the next login; the server clears it, so wait and try once more.
            if (-not $Results.smoke_login.ok -and $Results.smoke_login.retry) {
                $Results.smoke_first_try = $Results.smoke_login.message
                Start-Sleep -Seconds ([int](Get-Field $smoke 'retry_after_seconds' 120))
                $Results.smoke_login = Invoke-SmokeLogin $exe $smoke 2
            }
        } catch {
            $Results.smoke_login = [ordered]@{ ok = $false; message = $_.Exception.Message }
        }
        $Results.smoke = Format-Smoke $Results.smoke_login
        if (-not $Results.smoke_login.ok) { Add-Problem ('smoke login failed: {0}' -f $Results.smoke_login.message) }
    }

    # 6. The approved screenshots, after everything that measures time.
    if ($visualOn) {
        if (-not $built) {
            $Results.visual_lines += 'Screenshots: not checked, the release build failed.'
        } else {
            try {
                . (Join-Path $Here 'visual-checks.ps1')
                Test-Visual $exe
            } catch {
                Add-Problem ('the screenshot checks stopped: {0} {1}' -f $_.Exception.Message, $_.InvocationInfo.PositionMessage)
            }
        }
    }

    # 7. Last, so that nothing here can disturb the bench or the login.
    if (-not $SkipSupply) {
        try {
            . (Join-Path $Here 'supply-checks.ps1')
            Test-Supply
        } catch {
            Add-Problem ('the supply checks stopped: {0}' -f $_.Exception.Message)
        }
    }
} catch {
    Add-Problem ("the run stopped: {0} {1}" -f $_.Exception.Message, $_.InvocationInfo.PositionMessage)
} finally {
    $Results.finished = (Get-Date).ToString('yyyy-MM-ddTHH:mm:ssK')
    $Results.minutes = [math]::Round(((Get-Date) - $Started).TotalMinutes, 1)
    try {
        Write-Report
    } catch {
        # Still leave a report: what failed and the problems so far.
        $fallback = @("# Nightly ${Date}: REPORT FAILED", '', ('{0} {1}' -f $_.Exception.Message, $_.InvocationInfo.PositionMessage), '', 'Problems:') +
            @($Results.problems | ForEach-Object { "- $_" })
        Set-Content -LiteralPath (Join-Path $RunDir 'report.md') -Value ($fallback -join "`r`n") -Encoding UTF8
        if ($Outbox) { Set-Content -LiteralPath (Join-Path $Outbox 'latest.md') -Value ($fallback -join "`r`n") -Encoding UTF8 }
    }
    Remove-Item -LiteralPath $Lock -ErrorAction SilentlyContinue
    try { Stop-Transcript | Out-Null } catch { }
    # Keep the newest 30 runs.
    Get-ChildItem -LiteralPath (Join-Path $Here 'runs') -Directory | Sort-Object Name -Descending |
        Select-Object -Skip 30 | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
}

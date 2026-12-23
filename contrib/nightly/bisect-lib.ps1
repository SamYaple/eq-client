# bisect-lib.ps1: the functions bisect.ps1 uses (dot-sourced after nightly-lib.ps1 and
# perf-history.ps1). They share its $State, $RunDir, $Slot, $Main and $Config.
#
# An answer about one revision is one of:
#   good, bad   the reproducer ran and said so
#   skip        this revision could not be asked: it does not build, lacks the test, or its setup broke
#   noisy       it was asked and its answers, or the machine, did not hold still
#   missing     an asset or installation the reproducer needs is not there: no revision can be asked

function New-Answer([string]$verdict, [string]$why, $figures = $null) {
    [ordered]@{ verdict = $verdict; why = $why; figures = $figures }
}

function Get-Deadline([string]$until) {
    if (-not $until) { return $null }
    $at = [datetime]::ParseExact($until, 'HH:mm', [Globalization.CultureInfo]::InvariantCulture)
    if ($at -le (Get-Date)) { $at = $at.AddDays(1) }
    $at
}

# The full hash of a revision given by any name.
function Resolve-Revision([string]$name) { (Invoke-Git $Main 'rev-parse', '--verify', '--quiet', ($name + '~0')).Trim() }

function New-State {
    $goodSha = Resolve-Revision $Good
    $badSha = Resolve-Revision $Bad
    if ($goodSha -eq $badSha) { throw 'The good and the bad end are the same commit.' }
    $line = @((Invoke-Git $Main 'rev-list', '--reverse', '--first-parent', "$goodSha..$badSha") -split "`r?`n" | Where-Object { $_ })
    # On main's own line the first commit after the good end has it as its first parent.
    if (-not $line.Count -or (Invoke-Git $Main 'rev-parse', "$($line[0])~1").Trim() -ne $goodSha) {
        throw "$Good is not on the first-parent line that leads to $Bad."
    }
    $repeatCount = if ($Repeats -gt 0) { $Repeats } elseif ($Scene) { 3 } else { 1 }
    # Every field needs a value of its own: PowerShell 5.1 writes the nothing of an `if` without `else`
    # as {}, which is not $null when the state is read again.
    [ordered]@{
        name = $Name; started = (Get-Date).ToString('yyyy-MM-ddTHH:mm:ssK'); machine = [Environment]::MachineName
        reproducer = [ordered]@{ script = $(if ($Script) { (Resolve-Path -LiteralPath $Script).Path } else { $null }); test = $Test; package = $Package
            patch = $(if ($Patch) { (Resolve-Path -LiteralPath $Patch).Path } else { $null }); scene = $Scene; metric = $Metric
            repeats = $repeatCount; timeout_minutes = $TimeoutMinutes }
        good = $goodSha; bad = $badSha; line = $line; answers = [ordered]@{}; controls = $null
        outcome = $null; why = $null; first_bad = $null; range = $null
    }
}

function ConvertTo-Ordered($object) {
    if ($object -is [Management.Automation.PSCustomObject]) {
        $table = [ordered]@{}
        foreach ($property in $object.PSObject.Properties) {
            # An array is built here and not returned from a call: PowerShell 5.1 wraps a returned one, and
            # writes it as { value, Count } the next time.
            $table[$property.Name] = if ($property.Value -is [array]) { $null } else { ConvertTo-Ordered $property.Value }
            if ($property.Value -is [array]) { $table[$property.Name] = @(foreach ($item in $property.Value) { ConvertTo-Ordered $item }) }
        }
        return $table
    }
    $object
}

function Read-State([string]$file) {
    $state = ConvertTo-Ordered (Get-Content -LiteralPath $file -Raw -Encoding UTF8 | ConvertFrom-Json)
    $state.outcome = $null; $state.why = $null
    $state
}

# By a rename, so a run cut off while saving leaves the last whole state.
function Save-State {
    $temp = "$StateFile.new"
    Set-Content -LiteralPath $temp -Value ($State | ConvertTo-Json -Depth 10) -Encoding UTF8
    Move-Item -LiteralPath $temp -Destination $StateFile -Force
}

# Puts the bisect's own worktree on a revision. The marker says this script made it: a folder of that
# name made by anyone else is refused, never moved or cleaned.
function Set-Revision([string]$sha) {
    if (Test-Path -LiteralPath $Slot) {
        if (-not (Test-Path -LiteralPath $Marker)) { throw "$Slot exists and is not this bisect's. Choose another -Name." }
    } else {
        Set-Content -LiteralPath $Marker -Value $Slot
        if ($UseWt) { Invoke-Wt @('new', $WorktreeName, '-Ref', $sha) | Out-Null }
        else { Invoke-Git $Main 'worktree', 'add', '--detach', $Slot, $sha | Out-Null }
    }
    Invoke-Git $Slot 'reset', '--quiet', '--hard' | Out-Null
    Invoke-Git $Slot 'clean', '--quiet', '-fd' | Out-Null
    Invoke-Git $Slot 'checkout', '--quiet', '--detach', $sha | Out-Null
}

function Remove-OwnWorktree {
    if (-not (Test-Path -LiteralPath $Marker)) { return }
    try {
        if (Test-Path -LiteralPath $Slot) {
            if ($UseWt) { Invoke-Wt @('rm', $WorktreeName, '-Force') | Out-Null }
            else { Invoke-Git $Main 'worktree', 'remove', '--force', $Slot | Out-Null }
        }
        Remove-Item -LiteralPath $Marker -Force
    } catch { $State.cleanup = $_.Exception.Message }
}

# Runs a command in the worktree, its output to a log; the exit code, or $null when it ran too long.
function Invoke-Timed([string]$log, [string]$exe, [string[]]$arguments) {
    $line = (@($exe) + $arguments | ForEach-Object { ConvertTo-Arg $_ }) -join ' '
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = 'cmd.exe'
    $info.Arguments = "/d /c `"$line > `"$log`" 2>&1`""
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.WorkingDirectory = $Slot
    $process = [Diagnostics.Process]::Start($info)
    if ($process.WaitForExit([int]$State.reproducer.timeout_minutes * 60000)) { $process.WaitForExit(); return $process.ExitCode }
    # The whole tree this script started, by its own process id.
    cmd.exe /d /c "taskkill /T /F /PID $($process.Id) >nul 2>&1"
    $process.WaitForExit(10000) | Out-Null
    $null
}

function Get-LogPath([string]$sha, [string]$what) { Join-Path $RunDir ('{0}-{1}.log' -f $sha.Substring(0, 8), $what) }

# One run of the reproducer's script, by its exit code.
function Test-ByScript([string]$sha, [int]$run) {
    $env:EQ_BISECT_REVISION = $sha
    $shell = (Get-Process -Id $PID).Path
    $code = Invoke-Timed (Get-LogPath $sha "script-$run") $shell @('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $Here 'bisect-script.ps1'), $State.reproducer.script)
    if ($null -eq $code) { return New-Answer 'skip' "ran over $($State.reproducer.timeout_minutes) minutes" }
    switch ($code) {
        0 { New-Answer 'good' 'exit 0' }
        1 { New-Answer 'bad' 'exit 1' }
        77 { New-Answer 'missing' 'the script says something it needs is not there (exit 77)' }
        125 { New-Answer 'skip' 'the script stopped, or cannot judge this revision (exit 125)' }
        default { New-Answer 'skip' "the script's setup failed (exit $code)" }
    }
}

function Invoke-Build([string]$sha, [string[]]$arguments) {
    $code = Invoke-Timed (Get-LogPath $sha 'build') 'cargo' (@($Toolchain) + $arguments)
    if ($null -eq $code) { return "the build ran over $($State.reproducer.timeout_minutes) minutes" }
    if ($code -ne 0) { return "does not build (exit $code)" }
}

# One run of the focused test. Only a test that ran and failed is the defect.
function Test-ByTest([string]$sha, [int]$run) {
    $log = Get-LogPath $sha "test-$run"
    $code = Invoke-Timed $log 'cargo' @($Toolchain, 'test', '-p', $State.reproducer.package, '--locked', '--no-fail-fast', $State.reproducer.test, '--', '--exact')
    if ($null -eq $code) { return New-Answer 'skip' "the test ran over $($State.reproducer.timeout_minutes) minutes" }
    $counts = Read-TestLog $log
    if ($counts.failed) { return New-Answer 'bad' "$($counts.failed) failed" }
    if ($counts.passed -and $code -eq 0) { return New-Answer 'good' "$($counts.passed) passed" }
    if (-not $counts.passed -and $code -eq 0) { return New-Answer 'skip' 'this revision has no such test' }
    New-Answer 'skip' "the test run broke off (exit $code)"
}

function Get-BenchScene { $Config.scenes | Where-Object { $_.name -ceq $State.reproducer.scene } | Select-Object -First 1 }

# What the bench needs besides the client; the text of what is missing, or nothing.
function Get-MissingAssets {
    $wanted = Get-BenchScene
    if (-not $wanted) { return "nightly-config.json has no scene '$($State.reproducer.scene)'" }
    if (-not (Test-Path -LiteralPath $Config.eq_dir)) { return "no EverQuest installation at the config's eq_dir" }
    if (-not @(Get-ChildItem -Path (Join-Path $Config.eq_dir ($wanted.zone + '.*')) -File -ErrorAction SilentlyContinue).Count) {
        return "the installation has no $($wanted.zone) archives"
    }
}

function Get-BuiltExe([string]$sha) { Join-Path (Join-Path (Join-Path $RunDir 'exes') $sha.Substring(0, 8)) 'eq-client.exe' }

# Builds a revision's release client once and keeps it beside the state; what went wrong, or nothing.
function Build-Client([string]$sha) {
    $kept = Get-BuiltExe $sha
    if (Test-Path -LiteralPath $kept) { return }
    Set-Revision $sha
    $failed = Add-Patch
    if ($failed) { return $failed }
    $failed = Invoke-Build $sha @('build', '--release', '-p', 'eq-client', '--locked')
    if ($failed) { return $failed }
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $kept) | Out-Null
    Copy-Item -LiteralPath (Join-Path $Target 'release\eq-client.exe') -Destination $kept
}

function Add-Patch {
    if (-not $State.reproducer.patch) { return }
    try { Invoke-Git $Slot 'apply', '--whitespace=nowarn', $State.reproducer.patch | Out-Null } catch { 'the patch does not apply' }
}

# A revision's bench figures in turns with the good end's: @{ mine; control } medians, or an answer
# when it could not be measured.
function Measure-Revision([string]$sha, [int]$pairs) {
    foreach ($one in $State.good, $sha) {
        $failed = Build-Client $one
        if ($failed) { return New-Answer 'skip' $(if ($one -eq $sha) { $failed } else { "the good end $failed" }) }
    }
    $runs = Measure-SideBySide (Get-BuiltExe $State.good) (Get-BuiltExe $sha) (Get-BenchScene) $pairs $sha.Substring(0, 8)
    if ($runs.reason) {
        if ($runs.reason -match 'figures') { return New-Answer 'skip' $runs.reason }
        return New-Answer 'noisy' $runs.reason
    }
    $metric = $State.reproducer.metric
    $mine = @($runs.now | ForEach-Object { [double](Get-Value $_ $metric) })
    $control = @($runs.good | ForEach-Object { [double](Get-Value $_ $metric) })
    [ordered]@{ mine = [math]::Round((Get-Median $mine), 3); control = [math]::Round((Get-Median $control), 3)
        mine_runs = $mine; control_runs = $control }
}

# Where a revision stands between the two ends, as a share of the gap measured at the start: 0 at the
# good end, 1 at the bad one. The figures are ratios to the good end measured in the same minutes.
# Between a third and two thirds it is neither.
function Resolve-Measured($figures, [double]$gap) {
    $share = ($figures.mine / $figures.control - 1) / $gap
    $figures.share = [math]::Round($share, 2)
    if ($share -lt 1 / 3) { 'good' } elseif ($share -gt 2 / 3) { 'bad' } else { 'noisy' }
}

function Test-ByScene([string]$sha) {
    for ($try = 1; $try -le 2; $try++) {
        # The second look takes twice the runs.
        $figures = Measure-Revision $sha ([int]$State.reproducer.repeats * $try)
        if ($figures.Contains('verdict')) { if ($figures.verdict -ne 'noisy' -or $try -eq 2) { return $figures } else { continue } }
        $verdict = Resolve-Measured $figures $State.controls.gap
        if ($verdict -ne 'noisy') { break }
    }
    $why = '{0} {1} beside the good end''s {2}' -f $State.reproducer.metric, $figures.mine, $figures.control
    New-Answer $verdict $why $figures
}

# Asks a revision `$times` times. Runs that disagree make it noisy.
function Test-Revision([string]$sha, [int]$times) {
    if ($State.reproducer.scene) { return Test-ByScene $sha }
    Set-Revision $sha
    $failed = Add-Patch
    if ($failed) { return New-Answer 'skip' $failed }
    if ($State.reproducer.test) {
        $failed = Invoke-Build $sha @('test', '-p', $State.reproducer.package, '--locked', '--no-run')
        if ($failed) { return New-Answer 'skip' $failed }
    }
    $answers = @(for ($run = 1; $run -le $times; $run++) {
        $answer = if ($State.reproducer.test) { Test-ByTest $sha $run } else { Test-ByScript $sha $run }
        $answer
        if ($answer.verdict -eq 'missing') { break }
    })
    $verdicts = @($answers | ForEach-Object { $_.verdict } | Select-Object -Unique)
    if ($verdicts -contains 'missing') { return $answers[-1] }
    if ($verdicts.Count -eq 1) { return New-Answer $verdicts[0] ('{0}, {1} of {1} runs' -f $answers[0].why, $answers.Count) }
    New-Answer 'noisy' ('its runs disagree: ' + (($answers | ForEach-Object { $_.verdict }) -join ', '))
}

function Format-Runs($runs) { @($runs | ForEach-Object { [math]::Round([double]$_, 3) }) -join ', ' }

# Are the two ends what they were said to be, every time? Nothing when they are, else an answer that
# says why not.
function Test-Ends {
    if (-not $State.reproducer.scene) {
        foreach ($end in 'good', 'bad') {
            $sha = $State[$end]
            if ($State.answers.Contains($sha)) { continue }
            $answer = Test-Revision $sha ([math]::Max(3, [int]$State.reproducer.repeats))
            if ($answer.verdict -eq 'missing') { return $answer }
            if ($answer.verdict -ne $end) { return New-Answer $answer.verdict "the $end end answered '$($answer.verdict)' ($($answer.why))" }
            $State.answers[$sha] = $answer; Save-State
        }
        return
    }
    if ($State.controls) { return }
    $figures = Measure-Revision $State.bad ([math]::Max(5, [int]$State.reproducer.repeats))
    if ($figures.Contains('verdict')) { return New-Answer $figures.verdict "the ends could not be measured: $($figures.why)" }
    $limits = Get-Limits
    $metric = $State.reproducer.metric
    if ($figures.control -le 0) { return New-Answer 'skip' "the good end has no $metric to measure a slowdown against" }
    $grown = $figures.mine - $figures.control
    if ($grown -lt $limits[$metric].least -or $grown -lt $figures.control * $limits[$metric].share) {
        return New-Answer 'good' "$metric is $($figures.mine) at the bad end and $($figures.control) at the good one: no slowdown to look for (runs: good $(Format-Runs $figures.control_runs); bad $(Format-Runs $figures.mine_runs))"
    }
    # Stable: every run of the bad end is slower than every run of the good one.
    if (($figures.mine_runs | Measure-Object -Minimum).Minimum -le ($figures.control_runs | Measure-Object -Maximum).Maximum) {
        return New-Answer 'noisy' "the runs of the two ends overlap: good $(Format-Runs $figures.control_runs); bad $(Format-Runs $figures.mine_runs)"
    }
    $State.controls = [ordered]@{ gap = $figures.mine / $figures.control - 1; good = $figures.control; bad = $figures.mine
        good_runs = $figures.control_runs; bad_runs = $figures.mine_runs }
    $State.answers[$State.good] = New-Answer 'good' "$metric $($figures.control)"
    $State.answers[$State.bad] = New-Answer 'bad' "$metric $($figures.mine)"
    Save-State
}

function Get-Verdict([string]$sha) { if ($State.answers.Contains($sha)) { $State.answers[$sha].verdict } }

# The open stretch of the line: the index of the last good before the first bad (-1: the good end), and
# of that bad.
function Get-Bounds {
    $line = @($State.line)
    $high = $line.Count - 1
    for ($i = 0; $i -lt $line.Count; $i++) { if ((Get-Verdict $line[$i]) -eq 'bad') { $high = $i; break } }
    $low = -1
    for ($i = 0; $i -lt $high; $i++) { if ((Get-Verdict $line[$i]) -eq 'good') { $low = $i } }
    $low, $high
}

# The next revision to ask: the one nearest the middle not asked yet, or nothing when none is left.
function Get-Next([int]$low, [int]$high) {
    $middle = [math]::Floor(($low + $high) / 2)
    @(for ($i = $low + 1; $i -lt $high; $i++) { if (-not (Get-Verdict $State.line[$i])) { $i } }) |
        Sort-Object { [math]::Abs($_ - $middle) }, { $_ } | Select-Object -First 1 | ForEach-Object { return $_ }
}

# The search itself; returns the script's exit code.
function Invoke-Search {
    if ($State.reproducer.scene) {
        $missing = Get-MissingAssets
        if ($missing) { $State.outcome = 'stopped'; $State.why = $missing; return 5 }
    }
    $wrong = Test-Ends
    if ($wrong) {
        $State.why = $wrong.why
        if ($wrong.verdict -eq 'missing') { $State.outcome = 'stopped'; return 5 }
        $State.outcome = 'no stable ends'
        return 4
    }
    while ($true) {
        $low, $high = Get-Bounds
        $next = Get-Next $low $high
        if ($null -eq $next) { break }
        if ($Deadline -and (Get-Date) -ge $Deadline) {
            $State.outcome = 'stopped'; $State.why = 'out of time; go on with -Resume'
            Set-Range $low $high
            return 5
        }
        $sha = $State.line[$next]
        $answer = Test-Revision $sha ([int]$State.reproducer.repeats)
        if ($answer.verdict -eq 'missing') { $State.outcome = 'stopped'; $State.why = $answer.why; Set-Range $low $high; return 5 }
        $State.answers[$sha] = $answer
        Save-State
        Write-Host ('{0} {1}: {2}' -f $sha.Substring(0, 8), $answer.verdict, $answer.why)
    }
    Set-Range $low $high
    if ($high - $low -gt 1) {
        $State.outcome = 'range'; $State.why = "the $($high - $low - 1) revisions between could not be judged"
        return 3
    }
    # One more look at the pair: a defect that comes and goes must not name an innocent commit.
    $before = if ($low -ge 0) { $State.line[$low] } else { $State.good }
    foreach ($pair in @(@($before, 'good'), @($State.line[$high], 'bad'))) {
        if ($State.reproducer.scene -and $pair[0] -eq $State.good) { continue }
        $answer = Test-Revision $pair[0] ([int]$State.reproducer.repeats)
        if ($answer.verdict -ne $pair[1]) {
            $State.outcome = 'range'
            $State.why = "$($pair[0].Substring(0, 8)) was $($pair[1]) and then $($answer.verdict) ($($answer.why)): the reproducer is not stable enough to name one commit"
            return 3
        }
    }
    $State.outcome = 'found'; $State.first_bad = $State.line[$high]
    0
}

function Set-Range([int]$low, [int]$high) {
    $State.range = [ordered]@{ good = $(if ($low -ge 0) { $State.line[$low] } else { $State.good }); bad = $State.line[$high] }
}

function Get-Subject([string]$sha) { (Invoke-Git $Main 'log', '-1', '--format=%h %s', $sha).Trim() }

function Get-Pin([string]$sha) {
    try { if ((Invoke-Git $Main 'show', "${sha}:Cargo.toml") -match 'eq-network = \{.*rev = "([0-9a-f]{8})') { $Matches[1] } } catch { }
}

function Format-BisectReport {
    $what = $State.reproducer
    $lines = New-Object System.Collections.Generic.List[string]
    $title = switch ($State.outcome) {
        'found' { 'first bad commit ' + (Get-Subject $State.first_bad) }
        'range' { 'only a range' }
        'no stable ends' { 'the ends are not a stable good and bad' }
        default { 'stopped' }
    }
    $lines.Add("# Bisect $($State.name): $title"); $lines.Add('')
    $asked = if ($what.scene) { "bench scene $($what.scene), $($what.metric), $($what.repeats) pairs a revision" }
        elseif ($what.test) { "test $($what.test) in $($what.package)" } else { "script $(Split-Path -Leaf $what.script)" }
    $lines.Add("Reproducer: $asked$(if ($what.patch) { ', with a patch' }). $(@($State.line).Count) commits in $($State.good.Substring(0, 8))..$($State.bad.Substring(0, 8)), on $($State.machine).")
    if ($State.why) { $lines.Add("Why: $($State.why).") }
    if ($State.controls) {
        $lines.Add(('Ends: good {0} (runs {1}), bad {2} (runs {3}).' -f $State.controls.good, (Format-Runs $State.controls.good_runs), $State.controls.bad, (Format-Runs $State.controls.bad_runs)))
    }
    if ($State.range) {
        $pins = @((Get-Pin $State.range.good), (Get-Pin $State.range.bad))
        $lines.Add("Range: $($State.range.good.Substring(0, 8))..$($State.range.bad.Substring(0, 8))$(if ($pins[0] -and $pins[1] -and $pins[0] -ne $pins[1]) { ", which also moves eq-network $($pins[0])..$($pins[1])" }).")
    }
    $lines.Add(''); $lines.Add('| Revision | Answer | Evidence |'); $lines.Add('| --- | --- | --- |')
    foreach ($sha in @($State.good) + @($State.line)) {
        if (-not $State.answers.Contains($sha)) { continue }
        $lines.Add(('| {0} | {1} | {2} |' -f ((Get-Subject $sha) -replace '\|', '/'), $State.answers[$sha].verdict, ($State.answers[$sha].why -replace '\|', '/')))
    }
    if ($State.Contains('cleanup')) { $lines.Add(''); $lines.Add("Its worktree is still there: $($State.cleanup)") }
    $lines -join "`r`n"
}

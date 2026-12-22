# perf-history.ps1: the nightly's memory of past benches (dot-sourced after nightly-lib.ps1).
#
# history.jsonl beside this script holds one line per scene and run: the revision, the SDK pin, the
# setup it was measured under, the load, every run's figures and the verdict. From it each night's
# figures are judged against the scene's level under the same setup. A slowdown is never reported from
# one night's figures alone: the build that set the level, kept under exes\, is measured again in turns
# with tonight's, on the same machine within the same minutes.
#
# Verdicts: good       no slower than the scene's level; can set the level
#           slower     slower than the build that set the level, confirmed side by side
#           busy       something else ran, or the machine was loaded: not judged
#           failed     some of its runs gave no figures: not judged
#           noisy      looked slower, and did not when measured again: not judged
#           unsettled  looked slower, and the side by side runs could not settle it

# What each figure may grow by before it counts as slower: a share of the old figure, and at least
# `least` in its own unit, so a tiny figure's rounding is no regression.
function Get-Limits {
    $limits = [ordered]@{
        mean_ms = @{ share = 0.05; least = 0.05 }
        p95_ms = @{ share = 0.08; least = 0.10 }
        p99_ms = @{ share = 0.15; least = 0.25 }
        hitches = @{ share = 0.5; least = 2 }
        peak_private_mb = @{ share = 0.05; least = 25 }
        startup_s = @{ share = 0.5; least = 1.5 }
    }
    $own = Get-Field $Config 'regression_limits'
    foreach ($name in @($limits.Keys)) {
        $share = Get-Field $own $name
        if ($null -ne $share) { $limits[$name].share = [double]$share }
    }
    $limits
}

# A field of a dictionary or a JSON object alike.
function Get-Value($object, [string]$name) {
    if ($object -is [Collections.IDictionary]) { if ($object.Contains($name)) { return $object[$name] } else { return $null } }
    Get-Field $object $name
}

# The figures of $now above $before by more than the limits, worst first: name, before, now, percent.
function Compare-Figures($now, $before) {
    $limits = Get-Limits
    $order = 0
    $slower = @(foreach ($name in $limits.Keys) {
        $new = Get-Value $now $name; $old = Get-Value $before $name
        if ($null -eq $new -or $null -eq $old) { continue }
        $grown = [double]$new - [double]$old
        if ($grown -lt $limits[$name].least -or $grown -lt [double]$old * $limits[$name].share) { continue }
        $percent = if ([double]$old) { [math]::Round($grown / [double]$old * 100, 1) } else { $null }
        $order++
        [pscustomobject]@{ name = $name; order = $order; before = [double]$old; now = [double]$new; percent = $percent }
    })
    # PowerShell 5.1 does not keep the order of equals, so that is a key of its own.
    $slower | Sort-Object { - $(if ($null -eq $_.percent) { 1000 } else { $_.percent }) }, order
}

function Format-Slower($slower) {
    (@($slower) | ForEach-Object {
        $change = if ($null -eq $_.percent) { '' } else { ' (+{0:0}%)' -f $_.percent }
        '{0} {1:0.##} to {2:0.##}{3}' -f $_.name, $_.before, $_.now, $change
    }) -join ', '
}

# (max - min) / median of the runs' mean frame times: how far one night's runs disagree.
function Get-Spread($values) {
    $values = @($values | Where-Object { $null -ne $_ })
    if ($values.Count -lt 2) { return 0.0 }
    $stats = $values | Measure-Object -Minimum -Maximum
    [math]::Round(($stats.Maximum - $stats.Minimum) / (Get-Median $values), 3)
}

# What else shapes the figures besides our code. Two results compare only where all of it matches.
function Get-MachineSetup {
    $setup = [ordered]@{ machine = [Environment]::MachineName; cpu = $null; gpu = $null; gpu_driver = $null; windows = $null; power_plan = $null }
    try { $setup.cpu = (@(Get-CimInstance Win32_Processor -ErrorAction Stop)[0].Name).Trim() } catch { }
    try {
        # A discrete card, where there is one beside an integrated or a virtual adapter.
        $cards = @(Get-CimInstance Win32_VideoController -ErrorAction Stop | Sort-Object { [double]$_.AdapterRAM } -Descending)
        $setup.gpu = (@($cards | ForEach-Object Name) | Sort-Object) -join ' + '
        $setup.gpu_driver = (@($cards | Sort-Object Name | ForEach-Object DriverVersion)) -join ' + '
    } catch { }
    try { $setup.windows = (Get-CimInstance Win32_OperatingSystem -ErrorAction Stop).Version } catch { }
    try { if ((powercfg.exe /getactivescheme | Out-String) -match '([0-9a-f]{8}-[0-9a-f-]{27})') { $setup.power_plan = $Matches[1] } } catch { }
    $setup
}

function Get-SceneSetup($scene, $machine) {
    $setup = [ordered]@{}
    foreach ($name in $machine.Keys) { $setup[$name] = $machine[$name] }
    $setup.toolchain = $Toolchain
    $setup.window_size = $Config.window_size
    $setup.warmup_seconds = $Config.warmup_seconds
    $setup.measure_seconds = $Config.measure_seconds
    $setup.scene = ($scene | ConvertTo-Json -Compress -Depth 5)
    # The zone's own archives by count and size, so a changed installation is seen.
    $files = @(Get-ChildItem -Path (Join-Path $Config.eq_dir ($scene.zone + '*')) -File -ErrorAction SilentlyContinue)
    $bytes = 0L
    foreach ($file in $files) { $bytes += $file.Length }
    $setup.zone_files = '{0} files, {1} bytes' -f $files.Count, $bytes
    $setup
}

# The names of the setup fields that differ, with both values.
function Compare-Setup($now, $before) {
    $names = if ($now -is [Collections.IDictionary]) { @($now.Keys) } else { @($now.PSObject.Properties | ForEach-Object { $_.Name }) }
    foreach ($name in $names) {
        $old = Get-Value $before $name; $new = Get-Value $now $name
        if ([string]$old -cne [string]$new) { '{0} was "{1}", now "{2}"' -f $name, $old, $new }
    }
}

# Average processor load over a few seconds with nothing of ours running, in percent.
function Get-IdleLoad([int]$samples = 5) {
    try {
        $values = @(for ($i = 0; $i -lt $samples; $i++) {
            [double](Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter "Name='_Total'" -ErrorAction Stop).PercentProcessorTime
            Start-Sleep -Seconds 1
        })
        [math]::Round((Get-Median $values), 1)
    } catch { $null }
}

function Get-HistoryFile { Join-Path $Here 'history.jsonl' }

# The scene's records, oldest first. A line that does not read is skipped: a run cut off while
# writing costs that line, not the history.
function Read-History([string]$scene) {
    $file = Get-HistoryFile
    if (-not (Test-Path -LiteralPath $file)) { return }
    foreach ($line in Get-Content -LiteralPath $file -Encoding UTF8) {
        if (-not $line.Trim()) { continue }
        try { $record = $line | ConvertFrom-Json } catch { continue }
        if ((Get-Field $record 'scene') -ceq $scene) { $record }
    }
}

function Add-History($record) {
    $line = ($record | ConvertTo-Json -Compress -Depth 8) + "`n"
    [IO.File]::AppendAllText((Get-HistoryFile), $line, (New-Object Text.UTF8Encoding $false))
}

# The records that still count: those after the last one that accepted a new level.
function Select-Current($history) {
    $current = @()
    foreach ($record in @($history | Where-Object { $_ })) {
        if ((Get-Field $record 'verdict') -eq 'accepted') { $current = @() } else { $current += $record }
    }
    $current
}

# main's last record that was good or a slowdown confirmed side by side. The later nights of an open
# slowdown are left out: they were only compared with it, and could creep on past it.
function Get-LastJudged($current, [string[]]$verdicts) {
    $current | Where-Object {
        (Get-Field $_ 'ref') -eq 'main' -and $verdicts -contains (Get-Field $_ 'verdict') -and
            ((Get-Field $_ 'verdict') -eq 'good' -or (Get-Field $_ 'confirmed' $false))
    } | Select-Object -Last 1
}

# The level to hold a scene to under this setup, figure by figure: { value; mark }, the mark being the
# build that set it, with the figures it had. Every good night of main's is a candidate. The level is the
# lowest of the medians of three such nights in a row, so one lucky night does not lower it and a real
# gain does; until there are three, the first night is. A slow creep is so compared with, and measured
# beside, the build it began from and not last night's.
#
# A record's own `level` starts a figure over: a kept build was measured again side by side because the
# setup, or the machine under it, had changed. What it did then is firm, and needs no median.
function Get-Level($current, $setup) {
    $known = @{}
    $names = @((Get-Limits).Keys)
    foreach ($name in $names) { $known[$name] = @() }
    foreach ($record in @($current)) {
        $verdict = Get-Field $record 'verdict'
        if ((Get-Field $record 'ref') -ne 'main' -or @(Compare-Setup $setup (Get-Field $record 'setup')).Count) { continue }
        if ($verdict -ne 'good' -and -not (Get-Field $record 'confirmed' $false)) { continue }
        $again = Get-Field $record 'level'
        foreach ($name in $names) {
            $set = Get-Field $again $name
            if (-not $set) { continue }
            $figures = [ordered]@{}
            foreach ($other in $names) { if ((Get-Field (Get-Field $again $other) 'head') -ceq $set.head) { $figures[$other] = $again.$other.value } }
            $mark = [pscustomobject]@{ head = $set.head; network_pin = $set.network_pin; figures = $figures }
            $known[$name] = @([pscustomobject]@{ value = [double]$set.value; firm = $true; night = 0; mark = $mark })
        }
        if ($verdict -ne 'good') { continue }
        $mark = [pscustomobject]@{ head = $record.head; network_pin = Get-Field $record 'network_pin'; figures = $record }
        foreach ($name in $names) {
            $value = Get-Field $record $name
            if ($null -ne $value) { $known[$name] += [pscustomobject]@{ value = [double]$value; firm = $false; night = $known[$name].Count; mark = $mark } }
        }
    }
    $level = [ordered]@{}
    foreach ($name in $names) {
        $nights = @($known[$name])
        if (-not $nights.Count) { continue }
        $levels = @($nights | Where-Object { $_.firm })
        for ($i = 0; $i -le $nights.Count - 3; $i++) { $levels += @($nights[$i..($i + 2)] | Sort-Object value, night)[1] }
        $level[$name] = if ($levels.Count) { $levels | Sort-Object value, night | Select-Object -First 1 } else { $nights[0] }
    }
    $level
}

function Get-LevelFigures($level) {
    $figures = [ordered]@{}
    foreach ($name in $level.Keys) { $figures[$name] = $level[$name].value }
    $figures
}

# The builds to measure beside for these figures: { mark; names }. A build speaks only for the figures
# whose level it set, or came within half a limit of; so mostly one build does for all.
function Get-Groups($level, [string[]]$names) {
    $limits = Get-Limits
    $left = @($names)
    while ($left.Count) {
        $mark = $level[$left[0]].mark
        $own = @($left | Where-Object {
            $value = Get-Value $mark.figures $_
            $_ -ceq $left[0] -or ($null -ne $value -and
                [double]$value - $level[$_].value -le [math]::Max($limits[$_].least, $level[$_].value * $limits[$_].share) / 2)
        })
        [pscustomobject]@{ mark = $mark; names = $own }
        $left = @($left | Where-Object { $own -cnotcontains $_ })
    }
}

# The commits after $good up to $bad on main's own line, newest first, and the SDK's between their pins.
function Get-Suspects($good, $bad) {
    $suspects = [ordered]@{ good = $good.head; bad = $bad.head; commits = @(); network = $null }
    try {
        $suspects.commits = @((Invoke-Git $Main 'log', '--first-parent', '--format=%h %s', "$($good.head)..$($bad.head)") -split "`r?`n" | Where-Object { $_ })
    } catch { $suspects.error = $_.Exception.Message }
    $from = Get-Value $good 'network_pin'; $to = Get-Value $bad 'network_pin'
    if ($from -and $to -and $from -ne $to) { $suspects.network = "$from..$to" }
    $suspects
}

function Format-Suspects($suspects, [int]$show = 12) {
    $commits = @($suspects.commits)
    $text = 'suspects {0}..{1}, {2} commit{3}' -f $suspects.good, $suspects.bad, $commits.Count, $(if ($commits.Count -eq 1) { '' } else { 's' })
    if ($suspects.network) { $text += ", eq-network $($suspects.network)" }
    if ($commits.Count) { $text += ': ' + (($commits | Select-Object -First $show) -join '; ') }
    if ($commits.Count -gt $show) { $text += '; and {0} more in results.json' -f ($commits.Count - $show) }
    $text
}

function Get-KeptExe([string]$head) { Join-Path $Here "exes\$head\eq-client.exe" }

# Keeps tonight's client for later side by side runs, and of the older ones only those still needed.
function Save-Exe([string]$exe, [string]$head) {
    $kept = Get-KeptExe $head
    if (-not (Test-Path -LiteralPath $kept)) {
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $kept) | Out-Null
        Copy-Item -LiteralPath $exe -Destination $kept
    }
    $needed = @($head)
    foreach ($scene in $Config.scenes) {
        $current = @(Select-Current (Read-History $scene.name))
        $needed += Get-Field (Get-LastJudged $current 'slower') 'head'
        # What set the level under tonight's setup and the last good night's, and the last three good
        # builds, whose middle one the next night can make the level.
        $needed += @($current | Where-Object { (Get-Field $_ 'verdict') -eq 'good' -and (Get-Field $_ 'ref') -eq 'main' } |
            Select-Object -Last 3 | ForEach-Object { $_.head })
        foreach ($record in @((Get-LastJudged $current 'good'), ($current | Select-Object -Last 1) | Where-Object { $_ })) {
            $level = Get-Level $current (Get-Field $record 'setup')
            $needed += @($level.Keys | ForEach-Object { $level[$_].mark.head })
        }
    }
    Get-ChildItem -LiteralPath (Join-Path $Here 'exes') -Directory | Where-Object { $needed -notcontains $_.Name } |
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
}

# Judges side by side runs by the named figures. Each side is the list of its runs' figures, in the
# order measured, and the n-th of one side ran right beside the n-th of the other.
#   slower     a figure of `now` is over its limit against `good`, and in at least three pairs of four
#   same       none is
#   unsettled  the medians say slower and the pairs do not
function Resolve-SideBySide($goodRuns, $nowRuns, [string[]]$names) {
    $goodRuns = @($goodRuns); $nowRuns = @($nowRuns)
    $pairs = [math]::Min($goodRuns.Count, $nowRuns.Count)
    $medians = @(foreach ($side in @(, $goodRuns) + @(, $nowRuns)) {
        $middle = [ordered]@{}
        foreach ($name in (Get-Limits).Keys) {
            $values = @($side | ForEach-Object { Get-Value $_ $name } | Where-Object { $null -ne $_ })
            if ($values.Count) { $middle[$name] = Get-Median $values }
        }
        $middle
    })
    $over = @(Compare-Figures $medians[1] $medians[0] | Where-Object { $names -ccontains $_.name })
    $steady = @($over | Where-Object {
        $name = $_.name
        $wins = @(for ($i = 0; $i -lt $pairs; $i++) {
            if ([double](Get-Value $nowRuns[$i] $name) -gt [double](Get-Value $goodRuns[$i] $name)) { 1 }
        }).Count
        $wins -ge [math]::Ceiling($pairs * 0.75)
    })
    $verdict = if ($steady.Count) { 'slower' } elseif ($over.Count) { 'unsettled' } else { 'same' }
    [pscustomobject]@{ verdict = $verdict; slower = $steady; good = $medians[0]; now = $medians[1]; pairs = $pairs }
}

# Why two builds that ran alike looked different on the night, by the named figures:
#   noisy      tonight's is not over the level any more
#   machine    the good build is over its own level now too: our code is not what changed
#   unsettled  it is in some runs and not in others
function Resolve-Alike($goodRuns, $now, $level, [string[]]$names) {
    $figures = Get-LevelFigures $level
    if (-not @(Compare-Figures $now $figures | Where-Object { $names -ccontains $_.name }).Count) { return 'noisy' }
    $over = @($goodRuns | Where-Object { @(Compare-Figures $_ $figures | Where-Object { $names -ccontains $_.name }).Count }).Count
    if ($over -ge [math]::Ceiling(@($goodRuns).Count * 0.75)) { 'machine' } else { 'unsettled' }
}

# Measures two builds of one scene in turns (good, now, now, good, ...), so whatever drifts on the
# machine meanwhile falls on both. $null runs, and a reason, when it could not.
function Measure-SideBySide([string]$goodExe, [string]$nowExe, $scene, [int]$pairs, [string]$tag = 'recheck') {
    $sides = @{ good = @(); now = @() }
    for ($i = 1; $i -le $pairs; $i++) {
        $order = if ($i % 2) { 'good', 'now' } else { 'now', 'good' }
        foreach ($side in $order) {
            $busy = Wait-Quiet
            if ($busy) { return [pscustomobject]@{ reason = "$busy kept running" } }
            $exe = if ($side -eq 'good') { $goodExe } else { $nowExe }
            $one = Measure-Scene $exe $scene $i "$tag-$side-"
            if (-not $one.ok) { return [pscustomobject]@{ reason = "a run of the $side build gave no figures (exit $($one.exit))" } }
            $busy = Get-Busy
            if ($busy) { return [pscustomobject]@{ reason = "$busy started during a run" } }
            $sides[$side] += $one
        }
    }
    [pscustomobject]@{ reason = $null; good = $sides.good; now = $sides.now }
}

# Judges one scene of tonight's bench and returns its history record. $sideBySide measures two builds
# in turns; the tests pass their own.
function Get-SceneVerdict($figures, $history, $setup, [string]$exe, [scriptblock]$sideBySide) {
    $record = [ordered]@{ scene = $figures.scene; date = $Results.date; started = $Results.started
        ref = $(if ($Results.Contains('ref')) { $Results.ref } else { 'main' })
        head = $Results.head; network_pin = $Results.network_pin; verdict = $null; why = $null }
    foreach ($name in @($script:BenchFields) + 'run_means', 'spread', 'busy_runs', 'idle_load') {
        if ($figures.Contains($name)) { $record[$name] = $figures[$name] }
    }
    $record.setup = $setup

    if ($figures.good -lt $figures.runs) { $record.verdict = 'failed'; $record.why = "$($figures.good) of $($figures.runs) runs gave figures"; return $record }
    if ($record.Contains('busy_runs') -and $record.busy_runs) { $record.verdict = 'busy'; $record.why = "other work during $($record.busy_runs) of $($figures.runs) runs"; return $record }
    $loadLimit = [double](Get-Field $Config 'idle_load_limit' 15)
    if ($record.Contains('idle_load') -and $null -ne $record.idle_load -and $record.idle_load -gt $loadLimit) {
        $record.verdict = 'busy'; $record.why = "the processor was $($record.idle_load)% busy before the runs"; return $record
    }

    $current = @(Select-Current $history)
    $lastGood = Get-LastJudged $current 'good'
    if (-not $lastGood) { $record.verdict = 'good'; $record.why = 'the first result to compare with'; $record.new_level = $true; return $record }
    $level = Get-Level $current $setup
    $slower = @()
    $changed = @()
    if ($level.Count) {
        $slower = @(Compare-Figures $record (Get-LevelFigures $level))
        if (-not $slower.Count) { $record.verdict = 'good'; return $record }
        $groups = @(Get-Groups $level @($slower | ForEach-Object { $_.name }))
    } else {
        # Nothing was measured under this setup yet: measure beside the builds that set the last one's level.
        $changed = @(Compare-Setup $setup $lastGood.setup)
        $last = Get-Level $current $lastGood.setup
        $groups = @(Get-Groups $last @($last.Keys))
    }

    # An open slowdown already has its suspects: say it is still there, unless it got worse again.
    $previous = Get-LastJudged $current 'good', 'slower'
    $isOpen = (Get-Field $previous 'verdict') -eq 'slower'
    $worse = $false
    if ($isOpen) {
        $open = [ordered]@{ since = $previous.since; suspects = $previous.suspects; open = $true }
        if (-not @(Compare-Setup $setup $previous.setup).Count) {
            if (-not @(Compare-Figures $record $previous.confirmed_at).Count) {
                $record.verdict = 'slower'; $record.slower = $slower
                foreach ($name in $open.Keys) { $record[$name] = $open[$name] }
                return $record
            }
            $groups = @([pscustomobject]@{ mark = $previous; names = @((Get-Limits).Keys) })
            $worse = $true
        }
    }

    $record.against = $groups[0].mark.head
    $missing = @($groups | Where-Object { -not (Test-Path -LiteralPath (Get-KeptExe $_.mark.head)) })
    if ($missing.Count) {
        $record.verdict = 'unsettled'; $record.slower = $slower
        $record.why = "the build of $($missing[0].mark.head) is not kept, so nothing to measure beside"
        # With no build and a new setup nothing can compare any more: start again from here.
        if ($changed.Count) { $record.verdict = 'good'; $record.new_level = $true; $record.why = 'a new setup: ' + ($changed -join '; ') }
        return $record
    }
    $record.recheck = @()
    $outcomes = @()
    # What each figure's level becomes if this night turns out to start one over.
    $again = [ordered]@{}
    foreach ($name in $level.Keys) { $again[$name] = [ordered]@{ value = $level[$name].value; head = $level[$name].mark.head; network_pin = $level[$name].mark.network_pin } }
    $found = $null
    foreach ($group in $groups) {
        $runs = & $sideBySide (Get-KeptExe $group.mark.head) $exe
        if ($runs.reason) {
            if ($found) { break }
            $record.verdict = 'unsettled'; $record.slower = $slower; $record.why = $runs.reason
            return $record
        }
        $result = Resolve-SideBySide $runs.good $runs.now $group.names
        $record.recheck += [ordered]@{ against = $group.mark.head; names = $group.names; pairs = $result.pairs; good = $result.good; now = $result.now }
        $outcome = $result.verdict
        if ($outcome -eq 'same' -and -not $worse -and $level.Count) { $outcome = Resolve-Alike $runs.good $result.now $level $group.names }
        $outcomes += $outcome
        if ($outcome -eq 'slower' -and -not $found) { $found = [pscustomobject]@{ mark = $group.mark; result = $result } }
        if ($outcome -eq 'machine' -or $changed.Count) {
            foreach ($name in $group.names) {
                if ($null -ne (Get-Value $result.good $name)) {
                    $again[$name] = [ordered]@{ value = $result.good[$name]; head = $group.mark.head; network_pin = Get-Field $group.mark 'network_pin' }
                }
            }
        }
        # One slowdown is enough to report. A new setup still needs every figure's level.
        if ($found -and -not $changed.Count) { break }
    }

    if ($found) {
        $record.verdict = 'slower'; $record.confirmed = $true; $record.confirmed_at = $found.result.now
        $record.against = $found.mark.head; $record.slower = $found.result.slower
        if ($changed.Count) { $record.level = $again }
        if ($isOpen -and -not $worse) {
            # The same open slowdown, only measured again because the setup changed under it.
            foreach ($name in $open.Keys) { $record[$name] = $open[$name] }
        } else {
            $record.since = $record.head; $record.suspects = Get-Suspects $found.mark $record
        }
    } elseif ($worse) {
        # No worse than the build of the open slowdown after all: that one stands.
        $record.verdict = 'slower'; $record.slower = $slower
        foreach ($name in $open.Keys) { $record[$name] = $open[$name] }
    } elseif ($outcomes -contains 'unsettled') {
        $record.verdict = 'unsettled'; $record.slower = $slower; $record.why = 'the side by side runs disagree'
    } elseif ($changed.Count) {
        $record.verdict = 'good'; $record.new_level = $true; $record.level = $again
        $record.why = 'a new setup, and its builds run alike: ' + ($changed -join '; ')
    } elseif ($outcomes -contains 'machine') {
        $record.verdict = 'good'; $record.new_level = $true; $record.level = $again
        $record.why = "the machine changed, not the client: the build of $($record.against) now runs alike ($(Format-Slower $slower))"
    } else {
        $record.verdict = 'noisy'; $record.slower = $slower
        $record.why = "looked slower ($(Format-Slower $slower)) and did not when measured again"
    }
    $record
}

# Judges every scene, keeps the records and the build, and returns the report's lines. A confirmed
# slowdown is a problem; what could not be judged is only said.
function Test-Regressions([string]$exe) {
    $machine = Get-MachineSetup
    $pairs = [int](Get-Field $Config 'recheck_pairs' 4)
    $lines = @()
    $judged = 0
    $records = @(foreach ($figures in $Results.bench) {
        $scene = $Config.scenes | Where-Object { $_.name -ceq $figures.scene } | Select-Object -First 1
        $measure = { param($goodExe, $nowExe) Measure-SideBySide $goodExe $nowExe $scene $pairs }
        # One scene that cannot be judged costs that scene, not the others' records.
        try { Get-SceneVerdict $figures @(Read-History $figures.scene) (Get-SceneSetup $scene $machine) $exe $measure } catch {
            Add-Problem ('the regression check of {0} stopped: {1} {2}' -f $figures.scene, $_.Exception.Message, $_.InvocationInfo.PositionMessage)
        }
    })
    foreach ($record in $records) {
        Add-History $record
        $why = if ($record.why) { ": $($record.why)" } else { '' }
        switch ($record.verdict) {
            'good' { $judged++; if ($record.why) { $lines += "$($record.scene)$why" } }
            'slower' {
                $judged++
                $still = if ($record.Contains('open')) { "still slower since $($record.since)" } else { 'slower, confirmed side by side' }
                Add-Problem ('{0} is {1}: {2}; {3}' -f $record.scene, $still, (Format-Slower $record.slower), (Format-Suspects $record.suspects))
            }
            'unsettled' {
                $looked = if (@($record.slower).Count) { "looked slower ($(Format-Slower $record.slower))" } else { 'has a new setup' }
                $lines += "$($record.scene) $looked and was not settled$why"
            }
            default { $lines += "$($record.scene) not judged$why" }
        }
    }
    $Results.regressions = $records
    Save-Exe $exe $Results.head
    $slowerCount = @($records | Where-Object { $_.verdict -eq 'slower' }).Count
    $Results.regression_lines = @(('Regression check: {0} of {1} scenes judged, {2} slower than its good build.' -f $judged, $records.Count, $slowerCount)) + $lines
}

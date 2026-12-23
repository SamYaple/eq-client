# nightly-lib.ps1: the functions nightly.ps1 uses (dot-sourced). They read the run's $Results,
# $RunDir, $Here and $Config from the script that loads them.

function Add-Problem([string]$text) { $script:Results.problems += $text }

# A JSON object's field, or $default where it has none (StrictMode-safe).
function Get-Field($object, [string]$name, $default = $null) {
    if ($null -eq $object) { return $default }
    $property = $object.PSObject.Properties[$name]
    if ($property) { $property.Value } else { $default }
}

# Quotes one argument for a Windows command line.
function ConvertTo-Arg([string]$value) {
    if ($value -match '[\s"]') { '"' + ($value -replace '"', '\"') + '"' } else { $value }
}

# Runs git in a folder through cmd, so its stderr never trips $ErrorActionPreference; throws on failure.
function Invoke-Git([string]$dir, [string[]]$arguments) {
    $line = (@('git', '-C', $dir) + $arguments | ForEach-Object { ConvertTo-Arg $_ }) -join ' '
    $output = cmd.exe /d /c "$line 2>&1" | Out-String
    if ($LASTEXITCODE -ne 0) { throw "git $($arguments -join ' ') failed: $output" }
    $output
}

# Runs .local\tools\wt.ps1 under PowerShell 7 (this script may run under 5.1); throws with its
# output when it fails.
function Invoke-Wt([string[]]$arguments) {
    $line = (@('pwsh', '-NoProfile', '-NonInteractive', '-File', $Wt) + $arguments | ForEach-Object { ConvertTo-Arg $_ }) -join ' '
    $output = cmd.exe /d /c "$line 2>&1" | Out-String
    if ($LASTEXITCODE -ne 0) { throw "wt.ps1 $($arguments -join ' ') failed: $output" }
    $output
}

# Runs one command, logging its output (stdout and stderr, as cargo prints them) to <name>.log;
# returns the step's record, also added to $Results.steps.
function Invoke-Step([string]$name, [string]$exe, [string[]]$arguments, [string]$dir) {
    $log = Join-Path $RunDir "$name.log"
    $line = (@($exe) + $arguments | ForEach-Object { ConvertTo-Arg $_ }) -join ' '
    $watch = [Diagnostics.Stopwatch]::StartNew()
    Push-Location $dir
    try {
        cmd.exe /d /c "$line > `"$log`" 2>&1"
        $code = $LASTEXITCODE
    } finally { Pop-Location }
    $watch.Stop()
    $step = [ordered]@{ name = $name; ok = ($code -eq 0); exit = $code; seconds = [math]::Round($watch.Elapsed.TotalSeconds, 1) }
    $script:Results.steps += $step
    if ($code -ne 0) { Add-Problem "$name failed (exit $code); see $name.log" }
    $step
}

# Runs one command line through cmd, its output to <name>.log, and ends its whole process tree after
# $minutes. Returns the exit code, whether it ran out of time, and the log's lines.
function Invoke-Limited([string]$name, [string[]]$command, [string]$dir, [double]$minutes) {
    $log = Join-Path $RunDir "$name.log"
    $line = ($command | ForEach-Object { ConvertTo-Arg $_ }) -join ' '
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = 'cmd.exe'
    $info.Arguments = "/d /s /c `"$line > `"$log`" 2>&1`""
    $info.WorkingDirectory = $dir
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $process = [Diagnostics.Process]::Start($info)
    $late = -not $process.WaitForExit([int]($minutes * 60000))
    if ($late) {
        cmd.exe /d /c "taskkill /T /F /PID $($process.Id) >nul 2>&1"
        $process.WaitForExit(10000) | Out-Null
    }
    $lines = @(Get-Content -LiteralPath $log -ErrorAction SilentlyContinue)
    @{ exit = $(if ($late) { -1 } else { $process.ExitCode }); late = $late; lines = $lines; log = "$name.log" }
}

# Why a command gave no answer: out of time, or its last words.
function Format-NoAnswer($run) {
    if ($run.late) { return "ran out of time; see $($run.log)" }
    $last = @($run.lines | Where-Object { $_.Trim() } | Select-Object -Last 1)
    if ($last.Count) { "$($last[0].Trim()); see $($run.log)" } else { "exit $($run.exit)" }
}

# Totals of cargo test's "test result:" lines, and the names of failed tests.
function Read-TestLog([string]$log) {
    $passed = 0; $failed = 0; $ignored = 0
    $names = New-Object System.Collections.Generic.List[string]
    if (Test-Path -LiteralPath $log) {
        foreach ($line in Get-Content -LiteralPath $log) {
            if ($line -match 'test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored') {
                $passed += [int]$Matches[1]; $failed += [int]$Matches[2]; $ignored += [int]$Matches[3]
            } elseif ($line -match '^test (\S+) \.\.\. FAILED') {
                $names.Add($Matches[1])
            }
        }
    }
    [ordered]@{ passed = $passed; failed = $failed; ignored = $ignored; failures = @($names | Select-Object -Unique) }
}

# The names of other game clients and builds running now, or nothing.
function Get-Busy {
    $pattern = '^(eqgame|play-.*|eq-client|cargo|rustc|link|lld-link|rust-lld)$'
    @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -match $pattern } |
        ForEach-Object ProcessName | Select-Object -Unique) -join ', '
}

# Waits until no other game client or build runs, as long as $QuietDeadline allows; returns what
# was still running when it gave up (and notes it), or nothing.
function Wait-Quiet {
    $started = Get-Date
    while ($true) {
        $busy = Get-Busy
        if (-not $busy) { break }
        if ((Get-Date) -ge $script:QuietDeadline) {
            $script:Results.busy_notes += ('measured anyway while {0} ran' -f $busy)
            return $busy
        }
        Start-Sleep -Seconds 30
    }
    $waited = ((Get-Date) - $started).TotalMinutes
    if ($waited -ge 1) { $script:Results.busy_waited_minutes += [math]::Round($waited, 1) }
}

# One --bench run of one scene: the client's frame-time figures plus the process's peak memory
# (sampled from outside every half second) and how long it took to get going. $tag starts the names
# of the run's files, to keep other measurements of a scene apart from the night's own.
function Measure-Scene([string]$exe, $scene, [int]$index, [string]$tag = '') {
    $name = '{0}{1}-{2}' -f $tag, $scene.name, $index
    $json = Join-Path $RunDir "bench-$name.json"
    # An earlier run's figures must never pass for this one's.
    Remove-Item -LiteralPath $json -Force -ErrorAction SilentlyContinue
    $settings = Join-Path $env:TEMP "eq-nightly-settings-$name"
    Remove-Item -LiteralPath $settings -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force -Path $settings | Out-Null
    $warmup = [double]$Config.warmup_seconds
    $measure = [double]$Config.measure_seconds
    $arguments = @(
        '--eq-dir', $Config.eq_dir, '--settings-dir', $settings, '--offline', '--zone', $scene.zone,
        '--no-navmesh', '--max-fps', '0', '--window-size', $Config.window_size, '--window-position', '0,0',
        '--bench', $json, '--bench-warmup', "$warmup", '--bench-seconds', "$measure"
    )
    $x = Get-Field $scene 'x'
    if ($null -ne $x) {
        $arguments += @('--start-x', "$x", '--start-y', "$(Get-Field $scene 'y')")
        $z = Get-Field $scene 'z'; if ($null -ne $z) { $arguments += @('--start-z', "$z") }
        $h = Get-Field $scene 'heading'; if ($null -ne $h) { $arguments += @('--start-heading', "$h") }
    }
    $d = Get-Field $scene 'camera_distance'; if ($null -ne $d) { $arguments += @('--camera-distance', "$d") }
    foreach ($fix in @(Get-Field $scene 'qol' @())) { $arguments += @('--force-qol', $fix) }
    foreach ($flag in @(Get-Field $scene 'flags' @())) { $arguments += $flag }

    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $exe
    $info.Arguments = ($arguments | ForEach-Object { ConvertTo-Arg $_ }) -join ' '
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.WorkingDirectory = $RunDir
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $process = [Diagnostics.Process]::Start($info)
    # Read both streams as the client writes them, so a full pipe never holds it up.
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    $peakPrivate = 0L; $peakWorking = 0L; $killed = $false
    $limit = $warmup + $measure + [double]$Config.startup_limit_seconds
    while (-not $process.HasExited) {
        try {
            $process.Refresh()
            if ($process.PrivateMemorySize64 -gt $peakPrivate) { $peakPrivate = $process.PrivateMemorySize64 }
            if ($process.PeakWorkingSet64 -gt $peakWorking) { $peakWorking = $process.PeakWorkingSet64 }
        } catch { }
        if ($watch.Elapsed.TotalSeconds -gt $limit) {
            $process.Kill(); $killed = $true; break
        }
        Start-Sleep -Milliseconds 500
    }
    $process.WaitForExit()
    $watch.Stop()
    Set-Content -LiteralPath (Join-Path $RunDir "bench-$name.log") -Value ($stdout.Result + $stderr.Result) -Encoding UTF8
    $result = [ordered]@{ scene = $scene.name; run = $index; ok = $false; exit = $process.ExitCode; killed = $killed }
    if (-not $killed -and $process.ExitCode -eq 0 -and (Test-Path -LiteralPath $json)) {
        $figures = Get-Content -LiteralPath $json -Raw | ConvertFrom-Json
        foreach ($field in 'fps', 'mean_ms', 'p50_ms', 'p95_ms', 'p99_ms', 'max_ms', 'hitches', 'frames') {
            $result[$field] = Get-Field $figures $field
        }
        $result.ok = $true
    }
    $result.peak_private_mb = [math]::Round($peakPrivate / 1MB)
    $result.peak_working_set_mb = [math]::Round($peakWorking / 1MB)
    $result.startup_s = [math]::Round([math]::Max(0, $watch.Elapsed.TotalSeconds - $warmup - $measure), 1)
    Remove-Item -LiteralPath $settings -Recurse -Force -ErrorAction SilentlyContinue
    $result
}

# True for an IPv4 address the smoke login may reach: loopback, private (RFC 1918) or Tailscale's
# shared range (100.64.0.0/10). Names are refused too, since a name can point anywhere.
function Test-LocalHost([string]$text) {
    $address = $null
    if (-not [Net.IPAddress]::TryParse($text, [ref]$address)) { return $false }
    if ($address.AddressFamily -ne [Net.Sockets.AddressFamily]::InterNetwork) { return $false }
    $b = $address.GetAddressBytes()
    ($b[0] -eq 127) -or ($b[0] -eq 10) -or ($b[0] -eq 172 -and $b[1] -ge 16 -and $b[1] -le 31) -or
        ($b[0] -eq 192 -and $b[1] -eq 168) -or ($b[0] -eq 100 -and $b[1] -ge 64 -and $b[1] -le 127)
}

# status.json of a --script-control folder, or $null while it is missing or being replaced.
function Read-ControlStatus([string]$control) {
    $file = Join-Path $control 'status.json'
    # Test-Path first: a caught error still lands in the run's transcript.
    if (-not (Test-Path -LiteralPath $file)) { return $null }
    try { Get-Content -LiteralPath $file -Raw -ErrorAction Stop | ConvertFrom-Json } catch { $null }
}

# Logs in to the configured local EQEmu test server with the release client, in the background and
# with its own settings folder, waits for the world, then has the client camp out and close by a
# --script-control script. Never prints or logs the account file's values: they go only into the
# client's own environment.
function Invoke-SmokeLogin([string]$exe, $smoke, [int]$attempt = 1) {
    $result = [ordered]@{ ok = $false; host = $null; server = $null; world_s = $null; zone = $null; camp = $null
        exit = $null; killed = $false; message = $null; attempt = $attempt; retry = $false }
    $suffix = if ($attempt -gt 1) { "-$attempt" } else { '' }
    $loginHost = [string](Get-Field $smoke 'host' '')
    $result.host = $loginHost
    if (-not (Test-LocalHost $loginHost)) {
        $result.message = "refused: login host '$loginHost' is not a loopback, private or Tailscale address"
        return $result
    }
    $port = [int](Get-Field $smoke 'port' 5998)
    $server = [string](Get-Field $smoke 'server' '')
    $character = [string](Get-Field $smoke 'character' '')
    $result.server = $server
    if (-not $server -or -not $character) { $result.message = 'the config names no server or character'; return $result }
    $accountFile = [string](Get-Field $smoke 'account_file' '')
    if (-not $accountFile -or -not (Test-Path -LiteralPath $accountFile)) { $result.message = 'the account file is missing'; return $result }
    $account = Get-Content -LiteralPath $accountFile -Raw | ConvertFrom-Json
    $user = $null; $pass = $null
    foreach ($n in 'user', 'account', 'username', 'login') { if (-not $user) { $user = Get-Field $account $n } }
    foreach ($n in 'pass', 'password') { if (-not $pass) { $pass = Get-Field $account $n } }
    if (-not $user -or -not $pass) { $result.message = 'the account file has no user or password'; return $result }

    # Its own settings folder with one login server, so the run neither reads nor rewrites anyone's.
    $preset = 'Nightly EQEmu'
    $settings = Join-Path $env:TEMP 'eq-nightly-smoke-settings'
    Remove-Item -LiteralPath $settings -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force -Path $settings | Out-Null
    Set-Content -LiteralPath (Join-Path $settings 'login-servers.txt') -Encoding ASCII -Value (
        "# eq-client login servers v1`r`n`r`n[$preset]`r`ntype = eqemu`r`nhost = $loginHost`r`nport = $port`r`ninstallation = $($Config.eq_dir)`r`n")
    # The client makes the control folder itself and refuses one that exists.
    $control = Join-Path $RunDir "smoke-control$suffix"
    Remove-Item -LiteralPath $control -Recurse -Force -ErrorAction SilentlyContinue
    $arguments = @('--eq-dir', $Config.eq_dir, '--settings-dir', $settings, '--preset', $preset, '--online',
        '--server', $server, '--character', $character, '--script-control', $control, '--script-background',
        '--window-size', $Config.window_size, '--window-position', '0,0')

    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $exe
    $info.Arguments = ($arguments | ForEach-Object { ConvertTo-Arg $_ }) -join ' '
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.WorkingDirectory = $RunDir
    foreach ($n in 'EQ_PRESET', 'EQ_PROTOCOL', 'EQ_LOGIN_HOST', 'EQ_LOGIN_PORT', 'EQ_SERVER', 'EQ_CHARACTER', 'EQ_CLIENT_SETTINGS_DIR') {
        if ($info.EnvironmentVariables.ContainsKey($n)) { $info.EnvironmentVariables.Remove($n) }
    }
    $info.EnvironmentVariables['EQ_ACCOUNT'] = [string]$user
    $info.EnvironmentVariables['EQ_PASSWORD'] = [string]$pass
    $user = $null; $pass = $null; $account = $null

    $watch = [Diagnostics.Stopwatch]::StartNew()
    $process = [Diagnostics.Process]::Start($info)
    $info.EnvironmentVariables.Remove('EQ_PASSWORD')
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    try {
        # Log in and enter the world.
        $loginLimit = [double](Get-Field $smoke 'login_seconds' 180)
        $status = $null
        while (-not $process.HasExited -and $watch.Elapsed.TotalSeconds -lt $loginLimit) {
            $status = Read-ControlStatus $control
            if ($status -and (Get-Field $status 'world')) { break }
            Start-Sleep -Milliseconds 500
        }
        if (-not $status -or -not (Get-Field $status 'world')) {
            $result.message = if ($process.HasExited) { "the client closed before entering the world (exit $($process.ExitCode))" }
                else { "not in the world after $loginLimit s" }
            # Worth one more try: the character may still be linkdead from a run that was cut short.
            $result.retry = $true
            return $result
        }
        $result.world_s = [math]::Round($watch.Elapsed.TotalSeconds, 1)
        $result.zone = $status.world.zone

        # Camp out and close, by script. The request goes in by a rename, as the control docs ask.
        $source = "report(`"in_world`")`nwait(5000)`nslash(`"camp`")`nwait(35000)`nreport(`"camped`")`nquit()`n"
        $request = [ordered]@{ version = 1; instance = $status.instance; id = [int64]$status.last_processed_id + 1; op = 'start'; source = $source }
        $temp = Join-Path $control 'request.tmp'
        Set-Content -LiteralPath $temp -Value ($request | ConvertTo-Json -Compress) -Encoding ASCII
        Move-Item -LiteralPath $temp -Destination (Join-Path $control 'request.json') -Force
        # The script's steps before quit(): report, wait, camp, wait, report. The camp is done once the
        # last report has run; quit() then closes the client mid-run, so the run's phase says nothing.
        $campSteps = 5
        $campLimit = $watch.Elapsed.TotalSeconds + 120
        $done = 0
        do {
            $status = Read-ControlStatus $control
            $run = Get-Field $status 'run'
            if ($run -and (Get-Field $run 'id') -and (Get-Field $run 'origin') -ne 'other') {
                $steps = [int](Get-Field $run 'completed_steps' 0)
                if ($steps -gt $done) { $done = $steps }
            }
            if ($process.HasExited) { break }
            Start-Sleep -Milliseconds 500
        } while ($watch.Elapsed.TotalSeconds -lt $campLimit)
        $result.camp = if ($done -ge $campSteps) { 'done' } else { "stopped after $done of $campSteps steps" }
        if (-not $process.HasExited) {
            $process.Kill(); $result.killed = $true
            $result.message = 'the client did not close within 2 minutes of the camp script'
            return $result
        }
        $result.exit = $process.ExitCode
        if ($process.ExitCode -ne 0) { $result.message = "the client exited $($process.ExitCode) after the camp script"; return $result }
        if ($done -lt $campSteps) { $result.message = "the client closed before the camp-out finished ($($result.camp))"; return $result }
        $result.ok = $true
        $result
    } finally {
        if (-not $process.HasExited) { try { $process.Kill(); $result.killed = $true } catch { } }
        $process.WaitForExit()
        if ($null -eq $result.exit) { try { $result.exit = $process.ExitCode } catch { } }
        $result.seconds = [math]::Round($watch.Elapsed.TotalSeconds, 1)
        # The client's output; its eq-client.log in the settings folder holds the same lines.
        Set-Content -LiteralPath (Join-Path $RunDir "smoke$suffix.log") -Value ($stdout.Result + $stderr.Result) -Encoding UTF8
        Remove-Item -LiteralPath $settings -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# One line for the report.
function Format-Smoke($smoke) {
    if ($smoke.ok) {
        $second = if ($smoke.attempt -gt 1) { ', on the second try' } else { '' }
        return ('ok: in {0} on {1} after {2} s, camped out and closed ({3} s in all){4}' -f $smoke.zone, $smoke.server, $smoke.world_s, $smoke.seconds, $second)
    }
    $where = if ($smoke.zone) { " (reached $($smoke.zone) after $($smoke.world_s) s)" } else { '' }
    'FAILED: {0}{1}' -f $smoke.message, $where
}

function Get-Median([double[]]$values) {
    if ($null -eq $values -or $values.Count -eq 0) { return $null }
    # @(): one value comes out of Sort-Object bare, and StrictMode refuses .Count on it.
    $sorted = @($values | Sort-Object)
    $middle = [math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { [double]$sorted[$middle] } else { ([double]$sorted[$middle - 1] + [double]$sorted[$middle]) / 2 }
}

$script:BenchFields = 'fps', 'mean_ms', 'p95_ms', 'p99_ms', 'max_ms', 'hitches', 'peak_private_mb', 'peak_working_set_mb', 'startup_s'

# The scene's figures: the median of its good runs, field by field.
function Join-Scene($scene, $runs) {
    $good = @($runs | Where-Object { $_.ok })
    $joined = [ordered]@{ scene = $scene.name; zone = $scene.zone; runs = @($runs).Count; good = $good.Count }
    if ($good.Count -lt @($runs).Count) {
        Add-Problem ('{0}: {1} of {2} bench runs failed (exit {3})' -f $scene.name, (@($runs).Count - $good.Count), @($runs).Count,
            ((@($runs | Where-Object { -not $_.ok }) | ForEach-Object { if ($_.killed) { 'timeout' } else { $_.exit } }) -join ', '))
    }
    foreach ($field in $script:BenchFields) {
        $values = @($good | ForEach-Object { $_[$field] } | Where-Object { $null -ne $_ })
        $median = Get-Median $values
        if ($null -ne $median) { $joined[$field] = [math]::Round($median, 2) }
    }
    # The median hides one bad run: keep the worst one too, and call out a run at under half the
    # median frame rate as a stall.
    if ($good.Count) {
        # The worst run is the slowest one; its own hitches and slowest frame go with it.
        $worst = $good | Sort-Object { [double]$_.fps } | Select-Object -First 1
        $joined.worst_run_fps = [math]::Round([double]$worst.fps, 1)
        $joined.worst_run_hitches = $worst.hitches
        $joined.worst_frame_ms = [math]::Round([double]$worst.max_ms, 1)
        $joined.busy_runs = @($runs | Where-Object { $_.Contains('busy') }).Count
        $joined.run_means = @($good | ForEach-Object { $_.mean_ms })
        $joined.spread = Get-Spread $joined.run_means
        foreach ($one in $good) {
            if ($joined.Contains('fps') -and [double]$one.fps -lt $joined.fps / 2) {
                Add-Problem ('{0}: run {1} stalled: {2:0} fps against a median of {3:0}, {4} hitches, worst frame {5:0} ms' -f
                    $scene.name, $one.run, $one.fps, $joined.fps, $one.hitches, $one.max_ms)
            }
        }
    }
    $joined
}

# Budgets: budgets.json beside this script. A scene with none gets one from tonight's figures,
# with the margins in nightly-config.json, and the report says so.
function Test-Budgets {
    $file = Join-Path $Here 'budgets.json'
    $budgets = if (Test-Path -LiteralPath $file) { Get-Content -LiteralPath $file -Raw | ConvertFrom-Json } else { [pscustomobject]@{} }
    $changed = $false
    $margins = $Config.budget_margins
    foreach ($scene in $Results.bench) {
        if (-not $scene.Contains('mean_ms')) { continue }
        $budget = Get-Field $budgets $scene.scene
        if ($null -eq $budget) {
            $budget = [ordered]@{
                mean_ms = [math]::Round($scene.mean_ms * $margins.frame, 2)
                p95_ms = [math]::Round($scene.p95_ms * $margins.frame, 2)
                p99_ms = [math]::Round($scene.p99_ms * $margins.frame, 2)
                peak_private_mb = [math]::Round($scene.peak_private_mb * $margins.memory)
                startup_s = [math]::Round($scene.startup_s * $margins.startup, 1)
                set = $Results.date
                from_head = $Results.head
            }
            $budgets | Add-Member -NotePropertyName $scene.scene -NotePropertyValue ([pscustomobject]$budget)
            $scene.budget_new = $true
            $changed = $true
            continue
        }
        $over = @()
        foreach ($field in 'mean_ms', 'p95_ms', 'p99_ms', 'peak_private_mb', 'startup_s') {
            $limit = Get-Field $budget $field
            if ($null -ne $limit -and $scene.Contains($field) -and $scene[$field] -gt $limit) {
                $over += ('{0} {1} > {2}' -f $field, $scene[$field], $limit)
            }
        }
        $scene.over = $over
        if ($over.Count) { Add-Problem ('{0} over budget: {1}' -f $scene.scene, ($over -join '; ')) }
    }
    if ($changed) { $budgets | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $file -Encoding UTF8 }
}

# Last night's results, if any, for the change column.
function Get-PreviousResults {
    $runs = Join-Path $Here 'runs'
    $previous = Get-ChildItem -LiteralPath $runs -Directory -ErrorAction SilentlyContinue |
        # Only a night's own folder (yyyy-MM-dd): a renamed one such as 2026-12-19-failed sorts after
        # that night's real run and would be taken for it.
        Where-Object { $_.Name -match '^\d{4}-\d{2}-\d{2}$' -and $_.Name -lt $Results.date -and
            (Test-Path -LiteralPath (Join-Path $_.FullName 'results.json')) } |
        Sort-Object Name -Descending | Select-Object -First 1
    if ($previous) { Get-Content -LiteralPath (Join-Path $previous.FullName 'results.json') -Raw | ConvertFrom-Json }
}

function Format-Change($now, $before) {
    if ($null -eq $now -or $null -eq $before -or [double]$before -eq 0) { return '' }
    $percent = ([double]$now - [double]$before) / [double]$before * 100
    if ([math]::Abs($percent) -lt 1) { return '=' }
    '{0:+0;-0}%' -f $percent
}

function Format-Duration([double]$seconds) {
    if ($seconds -ge 60) { '{0}m{1:00}s' -f [math]::Floor($seconds / 60), ($seconds % 60) } else { '{0:0}s' -f $seconds }
}

function Write-Report {
    try { Test-Budgets } catch { Add-Problem ("budget check failed: {0}" -f $_.Exception.Message) }
    $previous = $null
    try { $previous = Get-PreviousResults } catch { }
    $lines = New-Object System.Collections.Generic.List[string]
    $status = if ($Results.problems.Count) { 'PROBLEMS: {0}' -f $Results.problems.Count } else { 'all green' }
    $lines.Add(('# Nightly {0}: {1}' -f $Results.date, $status))
    $lines.Add('')
    $what = if ($Results.Contains('ref')) { $Results.ref } else { 'main' }
    $lines.Add(('{0} {1}, eq-network pin {2}, {3} min on {4}' -f $what, $Results.head, $Results.network_pin, $Results.minutes, $Results.machine))
    $lines.Add('')
    if ($Results.steps.Count) {
        $lines.Add('| Step | Result | Time | vs last night |')
        $lines.Add('| --- | --- | --- | --- |')
        foreach ($step in $Results.steps) {
            $result = if ($step.ok) { 'ok' } else { 'FAILED (exit {0})' -f $step.exit }
            if ($step.Contains('tests')) {
                $result = '{0}: {1} passed, {2} failed, {3} ignored' -f $result, $step.tests.passed, $step.tests.failed, $step.tests.ignored
            }
            $before = $null
            if ($previous) { $before = @($previous.steps | Where-Object { $_.name -eq $step.name } | Select-Object -First 1) }
            $change = if ($before) { Format-Change $step.seconds $before[0].seconds } else { '' }
            $lines.Add(('| {0} | {1} | {2} | {3} |' -f $step.name, $result, (Format-Duration $step.seconds), $change))
        }
        $lines.Add('')
    }
    foreach ($step in $Results.steps) {
        if ($step.Contains('tests') -and $step.tests.failures.Count) {
            $lines.Add(('Failed in {0}: {1}' -f $step.name, (($step.tests.failures | Select-Object -First 15) -join ', ')))
        }
    }
    if ($Results.bench.Count) {
        $lines.Add(('Bench: {0}, no vsync; each column is the median of {1} runs of {2} s, and the slowest run is beside it with its own hitches and slowest frame; vs last night on mean frame time and memory.' -f $Config.window_size, $Config.repeats, $Config.measure_seconds))
        if ($Results.busy_waited_minutes) { $lines.Add(('Waited {0} min in all for other clients or builds to end.' -f $Results.busy_waited_minutes)) }
        foreach ($note in $Results.busy_notes) { $lines.Add("Note: $note.") }
        $lines.Add('')
        $lines.Add('| Scene | fps | mean ms | p95 | p99 | max ms | hitches | slowest run | peak MB | start s | budget | vs last night |')
        $lines.Add('| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |')
        foreach ($scene in $Results.bench) {
            if (-not $scene.Contains('mean_ms')) {
                $lines.Add(('| {0} | failed | | | | | | | | | | |' -f $scene.scene)); continue
            }
            $budget = if ($scene.Contains('budget_new')) { 'set tonight' } elseif ($scene.Contains('over') -and $scene.over.Count) { 'OVER' } else { 'ok' }
            $change = ''
            if ($previous) {
                $before = @($previous.bench | Where-Object { $_.scene -eq $scene.scene } | Select-Object -First 1)
                if ($before.Count -and $before[0]) {
                    $change = '{0} ms, {1} mem' -f (Format-Change $scene.mean_ms (Get-Field $before[0] 'mean_ms')), (Format-Change $scene.peak_private_mb (Get-Field $before[0] 'peak_private_mb'))
                }
            }
            $worst = '{0:0} fps, {1} hitches, {2:0} ms' -f $scene.worst_run_fps, $scene.worst_run_hitches, $scene.worst_frame_ms
            $lines.Add(('| {0} | {1:0} | {2:0.00} | {3:0.00} | {4:0.00} | {5:0.0} | {6:0} | {7} | {8:0} | {9:0.0} | {10} | {11} |' -f
                $scene.scene, $scene.fps, $scene.mean_ms, $scene.p95_ms, $scene.p99_ms, $scene.max_ms, $scene.hitches,
                $worst, $scene.peak_private_mb, $scene.startup_s, $budget, $change))
        }
        $lines.Add('')
    }
    if ($Results.Contains('regression_lines')) {
        foreach ($line in $Results.regression_lines) { $lines.Add("- $line") }
        $lines.Add('')
    }
    if ($Results.smoke) { $lines.Add(('Smoke login: {0}' -f $Results.smoke)); $lines.Add('') }
    if ($Results.visual_lines.Count) {
        foreach ($line in $Results.visual_lines) { $lines.Add("- $line") }
        $lines.Add('')
    }
    if ($Results.supply_lines.Count) {
        foreach ($line in $Results.supply_lines) { $lines.Add("- $line") }
        $lines.Add('')
    }
    if ($Results.problems.Count) {
        $lines.Add('Problems:')
        foreach ($problem in $Results.problems) { $lines.Add("- $problem") }
        $lines.Add('')
    }
    $lines.Add(('Logs: runs\{0} beside nightly.ps1' -f $Results.date))
    $report = $lines -join "`r`n"
    $json = $Results | ConvertTo-Json -Depth 8
    Set-Content -LiteralPath (Join-Path $RunDir 'report.md') -Value $report -Encoding UTF8
    Set-Content -LiteralPath (Join-Path $RunDir 'results.json') -Value $json -Encoding UTF8
    if ($Outbox) {
        Set-Content -LiteralPath (Join-Path $Outbox 'latest.md') -Value $report -Encoding UTF8
        Set-Content -LiteralPath (Join-Path $Outbox 'latest.json') -Value $json -Encoding UTF8
    }
}

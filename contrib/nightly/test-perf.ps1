# test-perf.ps1: checks of perf-history.ps1's and bisect-lib.ps1's judgement on made-up figures, in a
# temporary folder of its own. No client, build or EverQuest installation needed:  pwsh -File contrib/nightly/test-perf.ps1
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2
# A folder of its own, made here and deleted at the end by this name, which nothing below sets again.
# The scripts keep their files under $Here, so that points into it for good.
$TestFolder = Join-Path ([IO.Path]::GetTempPath()) "eq-perf-test-$([Guid]::NewGuid())"
New-Item -ItemType Directory -Path $TestFolder | Out-Null
$Here = $TestFolder
$Main = $Here
$Toolchain = 'test'
$Config = '{"window_size":"1x1","warmup_seconds":1,"measure_seconds":1,"eq_dir":".","scenes":[{"name":"s","zone":"none"}]}' | ConvertFrom-Json
$Results = $null
. (Join-Path $PSScriptRoot 'nightly-lib.ps1')
. (Join-Path $PSScriptRoot 'perf-history.ps1')
. (Join-Path $PSScriptRoot 'bisect-lib.ps1')
# No repository here: name the range only.
function Get-Suspects($good, $bad) { [ordered]@{ good = $good.head; bad = $bad.head; commits = @(); network = $null } }

$script:failed = 0
function Assert-Equal($got, $want, [string]$what) {
    if ("$got" -ceq "$want") { "ok    $what" } else { $script:failed++; "FAIL  ${what}: got '$got', want '$want'" }
}

function New-Runs([double[]]$means) { @($means | ForEach-Object { [ordered]@{ mean_ms = $_; p99_ms = $_ * 1.5; hitches = 0; peak_private_mb = 1000 } }) }

$setup = [ordered]@{ machine = 'pc'; gpu_driver = '1' }
$never = { throw 'measured side by side without a reason to' }

# One night: judges $mean, records it, and returns the record. $speed is what the night's build really
# does. A recheck measures every build at its own speed, times $drag for a machine that slowed down.
$speeds = @{}
function Test-Night([string]$head, [double]$mean, [double]$speed = $mean, $recheck = $null, $with = @{}, $on = $setup, [double]$drag = 1) {
    $speeds[$head] = $speed
    $script:Results = [ordered]@{ date = 'd'; started = 't'; head = $head; network_pin = 'p' }
    $kept = Get-KeptExe $head
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $kept) | Out-Null
    Set-Content -LiteralPath $kept -Value 'x'
    $figures = [ordered]@{ scene = 's'; runs = 5; good = 5; busy_runs = 0; mean_ms = $mean; p99_ms = $mean * 1.5; hitches = 0; peak_private_mb = 1000 }
    foreach ($name in $with.Keys) { $figures[$name] = $with[$name] }
    $script:beside = $null
    if (-not $recheck) {
        $recheck = {
            param($goodExe, $nowExe)
            $script:beside = Split-Path -Leaf (Split-Path -Parent $goodExe)
            $was = $speeds[$script:beside] * $drag; $is = $speed * $drag
            [pscustomobject]@{ reason = $null; good = (New-Runs $was, ($was * 1.01), $was, $was); now = (New-Runs $is, $is, ($is * 1.01), $is) }
        }
    }
    $record = Get-SceneVerdict $figures @(Read-History 's') $on 'tonight.exe' $recheck
    Add-History $record
    # As the nightly does: only the builds still needed stay, so a recheck finds its build or says so.
    Save-Exe $kept $head
    $record
}
function Clear-Level { Add-History ([ordered]@{ scene = 's'; verdict = 'accepted' }) }
function Format-Range($record) { '{0}..{1}' -f $record.suspects.good, $record.suspects.bad }

try {
    Assert-Equal (Test-Night 'a1' 2.50 2.50 $never).verdict 'good' 'the first night sets the level'
    Assert-Equal (Test-Night 'a2' 2.54 2.54 $never).verdict 'good' 'a night within the limits is good, with no recheck'
    Assert-Equal (Test-Night 'a3' 3.10 2.50 $never @{ busy_runs = 1 }).verdict 'busy' 'a night with other work is not judged'
    Assert-Equal (Test-Night 'a3' 3.10 2.50 $never @{ idle_load = 60 }).verdict 'busy' 'nor one on a loaded machine'
    Assert-Equal (Test-Night 'a3' 3.10 2.50 $never @{ good = 4 }).verdict 'failed' 'nor one with a run missing'

    Assert-Equal (Test-Night 'a4' 2.80 2.50).verdict 'noisy' 'a slow night that does not repeat is noise'
    $mixed = { param($goodExe, $nowExe) [pscustomobject]@{ reason = $null; good = (New-Runs 2.5, 2.9, 2.5, 2.9); now = (New-Runs 2.8, 2.8, 2.8, 2.8) } }
    Assert-Equal (Test-Night 'a5' 2.80 2.80 $mixed).verdict 'unsettled' 'runs that disagree settle nothing'
    $night = Test-Night 'a6' 2.80
    Assert-Equal $night.verdict 'slower' 'a slowdown that repeats side by side is one'
    Assert-Equal "$beside $(Format-Range $night)" 'a1 a1..a6' 'measured beside the build that set the level, where its suspects start'
    $night = Test-Night 'a7' 2.81 2.81 $never
    Assert-Equal "$($night.verdict) $($night.since) $($night.open) $(Format-Range $night)" 'slower a6 True a1..a6' 'the next night it is still open, with its suspects and no second recheck'
    $night = Test-Night 'a8' 3.10 2.81
    Assert-Equal "$($night.verdict) $($night.since)" 'slower a6' 'a worse night that does not repeat leaves it as it was'
    $night = Test-Night 'a9' 3.10
    Assert-Equal (Format-Range $night) 'a6..a9' 'a second slowdown has its own suspects'
    Assert-Equal (Test-Night 'b1' 2.52 2.52 $never).verdict 'good' 'a fix closes it'

    $two = [ordered]@{ machine = 'pc'; gpu_driver = '2' }
    $night = Test-Night 'b2' 2.80 2.50 $null @{} $two 1.12
    Assert-Equal "$($night.verdict) $($night.new_level)" 'good True' 'a new driver that slows both builds is no regression'
    Assert-Equal (Test-Night 'b3' 2.82 2.50 $never @{} $two).verdict 'good' 'and sets a new level'
    Assert-Equal (Test-Night 'b4' 2.50 2.50 $never).verdict 'good' 'back on the old driver, its old level still counts'
    $three = [ordered]@{ machine = 'pc'; gpu_driver = '3' }
    $night = Test-Night 'b5' 2.90 2.90 $null @{} $three
    Assert-Equal $night.verdict 'slower' 'a slowdown on the night of a new driver is still found'
    Assert-Equal (Test-Night 'b6' 2.90 2.90 $never @{} $three).open 'True' 'and stays open'
    Assert-Equal (Format-Slower (Test-Night 'b7' 2.90 2.90 $never @{} $three).slower) 'mean_ms 2.52 to 2.9 (+15%), p99_ms 3.78 to 4.35 (+15%)' 'with its figures'
    Assert-Equal (Test-Night 'b8' 2.50 2.50 $never @{} $three).verdict 'good' 'until the fix, though that driver never had a good night'
    $night = Test-Night 'b9' 2.90 2.50 $null @{} $three 1.16
    Assert-Equal ($night.why -match '^the machine changed') 'True' 'a machine that slows both builds with no change of setup is seen'

    Clear-Level
    Assert-Equal (Test-Night 'c0' 3.10 3.10 $never @{} $three).verdict 'good' 'an accepted slowdown is the new level'

    # A creep of 1.5% a night, every build measured at its own speed, noise on every figure.
    $random = New-Object Random 7
    $blamed = 0; $missed = 0; $late = 0
    foreach ($try in 1..20) {
        Clear-Level
        $speed = 2.5; $found = 0
        for ($i = 1; $i -le 14 -and -not $found; $i++) {
            $noise = { param([double]$of) $of * (0.99 + $random.NextDouble() * 0.02) }
            $measure = {
                param($goodExe, $nowExe)
                $was = $speeds[(Split-Path -Leaf (Split-Path -Parent $goodExe))]
                [pscustomobject]@{ reason = $null; good = (New-Runs @(1..4 | ForEach-Object { & $noise $was })); now = (New-Runs @(1..4 | ForEach-Object { & $noise $speed })) }
            }
            $night = Test-Night "t$try-$i" (& $noise $speed) $speed $measure
            if ($night.verdict -eq 'slower') { $found = $i }
            if ($i -gt 1 -and $night.Contains('new_level')) { $blamed++ }
            $speed *= 1.015
        }
        if (-not $found) { $missed++ } elseif ($found -gt 8) { $late++ }
    }
    Assert-Equal "$blamed $missed $late" '0 0 0' 'a slow creep is found within eight nights, and never blamed on the machine'

    # Memory's level was set by a later build than the frame time's. One noisy frame time beside a real
    # growth in memory: the older build, which used as much, must not speak for memory.
    foreach ($seen in 2.25, 2.38) {
        Clear-Level
        $memory = @{}
        $measure = {
            param($goodExe, $nowExe)
            $was = Split-Path -Leaf (Split-Path -Parent $goodExe)
            $good = New-Runs (@($speeds[$was]) * 4); $now = New-Runs (@($speeds[$tonight]) * 4)
            foreach ($one in $good) { $one.peak_private_mb = $memory[$was] }
            foreach ($one in $now) { $one.peak_private_mb = $memory[$tonight] }
            [pscustomobject]@{ reason = $null; good = $good; now = $now }
        }
        foreach ($i in 1..7) {
            $tonight = "m$seen-$i"
            $speed = if ($i -le 3) { 2.2 } else { 2.25 }
            $memory[$tonight] = if ($i -le 3) { 1000 } elseif ($i -le 6) { 900 } else { 960 }
            $night = Test-Night $tonight $(if ($i -eq 7) { $seen } else { $speed }) $speed $measure @{ peak_private_mb = $memory[$tonight] }
        }
        Assert-Equal "$($night.verdict) $(@($night.slower | ForEach-Object { $_.name }) -join ',')" 'slower peak_private_mb' "memory growth is found with the frame time read as $seen"
        # The same on the night of a new driver, when every figure is measured again.
        Clear-Level
        foreach ($i in 1..6) { $tonight = "m$seen-$i"; Test-Night $tonight $speeds[$tonight] $speeds[$tonight] $measure @{ peak_private_mb = $memory[$tonight] } | Out-Null }
        $tonight = "m$seen-7"
        $night = Test-Night $tonight $seen 2.25 $measure @{ peak_private_mb = 960 } $three
        Assert-Equal "$($night.verdict) $(@($night.slower | ForEach-Object { $_.name }) -join ',')" 'slower peak_private_mb' 'and on the night of a new driver'
    }

    $kept = @(Get-ChildItem (Join-Path $Here 'exes')).Count
    Assert-Equal ($kept -le 6) 'True' "only the builds still needed are kept ($kept)"

    Add-Content -LiteralPath (Get-HistoryFile) -Value '{"scene":"s","verd'
    Assert-Equal (@(Read-History 's').Count -gt 20) 'True' 'a line cut off while writing costs only itself'

    # The bisect's walk, on a line of twelve commits whose eighth brought the defect.
    function Save-State { }
    $line = @(1..12 | ForEach-Object { '{0:x8}' -f $_ })
    function Start-Walk([scriptblock]$ask) {
        $script:asked = @()
        $script:ask = $ask
        $script:State = [ordered]@{ reproducer = [ordered]@{ scene = $null; test = 't'; repeats = 1 }; good = '00000000'; bad = $line[-1]
            line = $line; answers = [ordered]@{}; controls = $null; outcome = $null; why = $null; first_bad = $null; range = $null }
        Invoke-Search
    }
    function Test-Revision([string]$sha, [int]$times) { $script:asked += $sha; New-Answer (& $script:ask ([Convert]::ToInt32($sha, 16))) 'made up' }
    $Deadline = $null
    $code = Start-Walk { param($n) if ($n -ge 8) { 'bad' } else { 'good' } }
    Assert-Equal "$code $($State.first_bad)" '0 00000008' 'the walk finds the first bad commit'
    Assert-Equal ($asked.Count -le 8) 'True' 'in few steps'
    $code = Start-Walk { param($n) if ($n -eq 7) { 'skip' } elseif ($n -ge 8) { 'bad' } else { 'good' } }
    Assert-Equal "$code $($State.range.good)..$($State.range.bad)" '3 00000006..00000008' 'a revision that cannot be asked beside it leaves a range'
    $code = Start-Walk { param($n) if ($n -eq 6) { 'skip' } elseif ($n -ge 8) { 'bad' } else { 'good' } }
    Assert-Equal "$code $($State.first_bad)" '0 00000008' 'one elsewhere does not matter'
    $code = Start-Walk { param($n) 'bad' }
    Assert-Equal "$code $($State.outcome)" '4 no stable ends' 'a good end that fails stops it'
    $code = Start-Walk { param($n) if ($n -eq 12) { 'noisy' } else { 'good' } }
    Assert-Equal "$code $($State.outcome)" '4 no stable ends' 'so does a bad end that comes and goes'
    $code = Start-Walk { param($n) if ($n -in 0, 12) { if ($n) { 'bad' } else { 'good' } } else { 'missing' } }
    Assert-Equal "$code $($State.outcome)" '5 stopped' 'missing assets stop it, and blame no commit'
    Assert-Equal $State.first_bad '' 'nor name one'
    $code = Start-Walk { param($n) if ($n -eq 8 -and @($script:asked | Where-Object { $_ -eq '00000008' }).Count -gt 1) { 'good' } elseif ($n -ge 8) { 'bad' } else { 'good' } }
    Assert-Equal "$code $($State.outcome)" '3 range' 'an answer that does not repeat names no commit'
    $Deadline = (Get-Date).AddMinutes(-1)
    $code = Start-Walk { param($n) if ($n -ge 8) { 'bad' } else { 'good' } }
    Assert-Equal "$code $($State.range.good)..$($State.range.bad)" '5 00000000..0000000c' 'out of time it gives the range so far'

    # A script reproducer, by how it ends.
    $RunDir = $Here; $Slot = $Here
    $State = [ordered]@{ reproducer = [ordered]@{ script = (Join-Path $Here 'reproducer.ps1'); timeout_minutes = 1 } }
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'bisect-script.ps1') -Destination $Here
    foreach ($case in @('exit 0', 'good'), @('exit 1', 'bad'), @('$x = 1', 'good'), @('exit 77', 'missing'), @('exit 125', 'skip'), @('exit 9', 'skip'),
        @('throw "setup"', 'skip'), @('$ErrorActionPreference = "Stop"; Get-Item no-such-file', 'skip'), @('if (', 'skip'), @('cmd.exe /d /c "exit 1"', 'good'),
        @('cmd.exe /d /c "echo progress 1>&2" 2>&1 | Out-Null; exit 0', 'good')) {
        # The scripts run through cmd.exe, which only Windows has.
        if (-not (Get-Command cmd.exe -ErrorAction SilentlyContinue)) { "skip  a script that is '$($case[0])': no cmd.exe here"; continue }
        Set-Content -LiteralPath $State.reproducer.script -Value $case[0]
        Assert-Equal (Test-ByScript '0123456789' 1).verdict $case[1] "a script that is '$($case[0])'"
    }

    # A new state, read again, says nothing where there was no script and no patch.
    function Invoke-Git([string]$dir, [string[]]$arguments) { if ($arguments[0] -eq 'rev-list') { 'b' } elseif ($arguments[-1] -match '^good|~1$') { 'g' } else { 'b' } }
    $Name = 'x'; $Good = 'good'; $Bad = 'bad'; $Repeats = 0; $TimeoutMinutes = 1; $Script = ''; $Patch = ''; $Test = 't'; $Package = 'p'; $Scene = ''; $Metric = 'mean_ms'
    $file = Join-Path $Here 'state-new.json'
    Set-Content -LiteralPath $file -Value (New-State | ConvertTo-Json -Depth 10) -Encoding UTF8
    $again = (Read-State $file).reproducer
    Assert-Equal "$($null -eq $again.script) $($null -eq $again.patch) $($again.test)" 'True True t' 'a reproducer without a script or a patch has none after a restart'

    # The state survives being saved and read again and again.
    $file = Join-Path $Here 'state-test.json'
    $state = [ordered]@{ outcome = 'x'; why = 'y'; line = @('a', 'b'); one = @('a'); answers = [ordered]@{ a = [ordered]@{ figures = [ordered]@{ mine_runs = @(1.5, 2.5) } } } }
    foreach ($round in 1..3) {
        Set-Content -LiteralPath $file -Value ($state | ConvertTo-Json -Depth 10) -Encoding UTF8
        $state = Read-State $file
    }
    Assert-Equal "$($state.line -join ',') $(@($state.one).Count) $($state.answers.a.figures.mine_runs -join ',') $($state.line -is [array])" 'a,b 1 1.5,2.5 True' 'the state is the same after three rounds'

    Assert-Equal (Resolve-Measured ([ordered]@{ mine = 2.52; control = 2.5 }) 0.1) 'good' 'near the good end'
    Assert-Equal (Resolve-Measured ([ordered]@{ mine = 2.74; control = 2.5 }) 0.1) 'bad' 'near the bad end'
    Assert-Equal (Resolve-Measured ([ordered]@{ mine = 2.62; control = 2.5 }) 0.1) 'noisy' 'halfway is neither'
} finally { Remove-Item -LiteralPath $TestFolder -Recurse -Force }
if ($script:failed) { "$($script:failed) failed"; exit 1 }
'all passed'

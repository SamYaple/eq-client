# supply-checks.ps1: what a release depends on besides this repository's own code (dot-sourced by
# nightly.ps1 after nightly-lib.ps1, whose functions and variables it uses). Three checks, each with
# a time limit, so that nothing here is first found on a release tag:
#
#   1. the packages Cargo.lock holds, against deny.toml (advisories, licenses, sources);
#   2. the files contrib/appimage/build.sh downloads from a rolling address, against its SHA-256s;
#   3. whether this client still builds against the newest eq-network main.
#
# A check that fails is a problem in the report. One that couldn't run (offline, a tool missing, out
# of time) is a plain line, and so is an eq-network change the client has yet to follow, which its
# next pin takes care of.

$DenyVersion = '0.22.1'

function Add-Supply([string]$text) { $script:Results.supply_lines += $text }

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

function Test-LockedPackages {
    if (-not (Test-Path -LiteralPath (Join-Path $Slot 'deny.toml'))) {
        Add-Supply 'Locked packages: not checked, this revision has no deny.toml.'
        return
    }
    $tool = Invoke-Limited 'deny-version' @('cargo', 'deny', '--version') $Slot 1
    if ($tool.exit -ne 0) {
        Add-Supply "Locked packages: not checked, cargo-deny is missing (cargo install cargo-deny --locked --version $DenyVersion)."
        return
    }
    $run = Invoke-Limited 'deny' @('cargo', $Toolchain, 'deny', '--color', 'never', '--locked', 'check') $Slot 5
    # The line it ends with once every check has run: 'advisories ok, bans ok, licenses ok, sources ok'.
    $verdict = @($run.lines | Where-Object { $_ -match '^advisories \w+, bans \w+, licenses \w+, sources \w+' } | Select-Object -Last 1)
    if ($run.late -or -not $verdict.Count) {
        Add-Supply "Locked packages: not checked, $(Format-NoAnswer $run)."
    } elseif ($run.exit -eq 0) {
        Add-Supply "Locked packages: $($verdict[0])."
    } else {
        $errors = @($run.lines | Where-Object { $_ -match '^error\[' } | Select-Object -Unique)
        $more = if ($errors.Count -gt 6) { "; and $($errors.Count - 6) more" } else { '' }
        Add-Problem ("locked packages: {0} ({1}{2}); see {3} and deny.toml" -f
            $verdict[0], (@($errors | Select-Object -First 6) -join '; '), $more, $run.log)
    }
}

function Test-PinnedDownloads {
    $script = Join-Path $Slot 'contrib\appimage\build.sh'
    $text = if (Test-Path -LiteralPath $script) { Get-Content -LiteralPath $script -Raw } else { '' }
    $pins = [regex]::Matches($text, '(?m)^fetch (https://\S+) \\\r?\n\s+(\S+) ([0-9a-f]{64})')
    if (-not $pins.Count) {
        Add-Supply 'AppImage downloads: not checked, contrib/appimage/build.sh has no fetch line this check can read.'
        return
    }
    $same = 0
    foreach ($pin in $pins) {
        $url = $pin.Groups[1].Value; $name = $pin.Groups[2].Value
        $file = Join-Path $RunDir "download-$name"
        $run = Invoke-Limited "download-$name" @('curl.exe', '--proto', '=https', '--fail', '--location', '--silent',
            '--show-error', '--retry', '2', '--max-time', '120', '--output', $file, $url) $RunDir 7
        if (@($run.lines | Where-Object { $_ -match 'returned error: (404|410)' }).Count) {
            Add-Problem "AppImage downloads: $url is gone, so the Linux package can't be built"
        } elseif ($run.exit -ne 0 -or -not (Test-Path -LiteralPath $file)) {
            Add-Supply "AppImage downloads: $name not checked, $(Format-NoAnswer $run)."
        } elseif ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $pin.Groups[3].Value) {
            Add-Problem "AppImage downloads: $url no longer has the pinned bytes, so the Linux package can't be built; review the new file, then its pin (contrib/appimage/README.md)"
        } else { $same++ }
        Remove-Item -LiteralPath $file -Force -ErrorAction SilentlyContinue
    }
    if ($same) { Add-Supply "AppImage downloads: $same of $($pins.Count) checked, unchanged." }
}

# Unpacks a revision into a new folder, without .git and with the time of day on every file, so that
# cargo never takes a changed file for one it has already built.
function Export-Revision([string]$repository, [string]$revision, [string]$folder) {
    New-Item -ItemType Directory -Force -Path $folder | Out-Null
    $archive = "$folder.tar"
    Invoke-Git $repository 'archive', '--format=tar', "--output=$archive", $revision | Out-Null
    $tar = Invoke-Limited 'sdk-unpack' @('tar.exe', '-xmf', $archive, '-C', $folder) $Here 3
    if ($tar.exit -ne 0) { throw "tar failed: $(Format-NoAnswer $tar)" }
}

function Test-NextNetwork {
    $network = Join-Path $Workspace 'repos\eq-network'
    if (-not (Test-Path -LiteralPath $network)) {
        Add-Supply 'Client against eq-network main: not checked, there is no repos\eq-network.'
        return
    }
    $found = Select-String -LiteralPath (Join-Path $Slot 'Cargo.toml') -Pattern 'eq-network = \{.*rev = "([0-9a-f]{40})"' | Select-Object -First 1
    if (-not $found) { throw 'Cargo.toml has no eq-network pin' }
    $pin = $found.Matches[0].Groups[1].Value
    Invoke-Git $network 'fetch', '--quiet', 'origin', 'main' | Out-Null
    $next = (Invoke-Git $network 'rev-parse', 'origin/main').Trim()
    $what = 'Client against eq-network main {0}' -f $next.Substring(0, 8)
    if ($next -eq $pin) { Add-Supply "${what}: that is the pin."; return }
    $ahead = (Invoke-Git $network 'rev-list', '--count', "$pin..$next").Trim()

    # Copies, not worktrees: the check rewrites Cargo.lock, and a run cut off here must leave no
    # worktree dirty for the next night.
    $scratch = Join-Path $Here 'sdk-check'
    Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction SilentlyContinue
    $incremental = $env:CARGO_INCREMENTAL
    try {
        $client = Join-Path $scratch 'eq-client'
        Export-Revision $Slot 'HEAD' $client
        Export-Revision $network $next (Join-Path $scratch 'eq-network')
        New-Item -ItemType Directory -Force -Path (Join-Path $client '.cargo') | Out-Null
        # Through .NET, because Windows PowerShell's UTF8 starts a file with a byte order mark.
        [IO.File]::WriteAllText((Join-Path $client '.cargo\config.toml'), (@(
            "[patch.'https://github.com/eq-p99-tools/eq-network']"
            "eq-network = { path = '../eq-network/crates/eq-network' }"
            "eq-network-game = { path = '../eq-network/crates/eq-network-game' }"
        ) -join "`n") + "`n")
        $env:CARGO_INCREMENTAL = '0'
        $run = Invoke-Limited 'sdk-check' @('cargo', $Toolchain, 'check', '--workspace', '--keep-going') $client 20
    } finally {
        $env:CARGO_INCREMENTAL = $incremental
        Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction SilentlyContinue
    }
    $broken = @($run.lines | Where-Object { $_ -match '^error: could not compile' })
    $unused = @($run.lines | Where-Object { $_ -match '^warning: [Pp]atch .* was not used' })
    if ($run.late -or $unused.Count -or ($run.exit -ne 0 -and -not $broken.Count)) {
        Add-Supply "${what}: not checked, $(if ($unused.Count) { $unused[0] } else { Format-NoAnswer $run })."
    } elseif ($run.exit -eq 0) {
        Add-Supply "${what}: builds, $ahead commit(s) past the pin."
    } elseif (@($broken | Where-Object { $_ -match '`eq-network' }).Count) {
        Add-Problem "eq-network main $($next.Substring(0, 8)) doesn't build in the client's workspace; see $($run.log)"
    } else {
        $errors = @($run.lines | Where-Object { $_ -match '^error(\[E\d+\])?: ' -and $_ -notmatch '^error: could not compile' })
        $first = @($errors | Select-Object -Unique -First 3)
        Add-Supply ("{0}: the next pin needs client changes, {1} error(s) {2} commit(s) past the pin: {3}; see {4}." -f
            $what, $errors.Count, $ahead, ($first -join '; '), $run.log)
    }
}

# All three, each on its own: a fault in one costs neither the others nor the report.
function Test-Supply {
    foreach ($check in 'Test-LockedPackages', 'Test-PinnedDownloads', 'Test-NextNetwork') {
        try { & $check } catch { Add-Supply ('{0} stopped: {1}' -f $check, $_.Exception.Message.Trim()) }
    }
}

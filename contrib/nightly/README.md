# Nightly run

An unattended nightly check of `main` on a Windows development PC: CI's
Windows checks, a frame-time and memory bench of fixed offline scenes against
budgets and against a kept good build, and one short report. The only server it
ever connects to is the local test server of the smoke login, off by default.
`bisect.ps1` finds the commit behind a defect or a slowdown.

1. Copy this folder to `<workspace>\.local\nightly`, where `<workspace>\repos\eq-client`
   is a clone of this repository.
2. Write `nightly-config.json` from `nightly-config.example.json`: the EverQuest
   installation the bench reads, and optionally `report_copy_dir`, where the
   newest `latest.md` and `latest.json` are copied.
3. Run `install-task.ps1` to schedule it daily at 03:00 for the logged-on user.

Each run:

- checks out `origin/main` in its own worktree, `wt\nightly` (config `worktree`),
  which builds into its own `wt\nightly\target`. When the PC has
  `.local\tools\wt.ps1` and PowerShell 7, the worktree is made and moved with it,
  so builds share its sccache cache; otherwise plain git does the same;
- runs the four commands of `ci.yml`'s Windows job with Rust 1.99.0 and CI's
  environment, and times each;
- builds the release client and runs every scene `repeats` times with
  `--bench`: no vsync or frame cap, a fixed window size, the camera turning once
  round the character. It keeps the median of the frame-time figures and of the
  process's peak memory, sampled from outside;
- compares the figures with `budgets.json`. A scene without a budget gets one
  from that night's figures times `budget_margins`; edit the file to tighten it;
- checks every scene for a slowdown against the build that set its level (below);
- with `smoke_login.enabled`, logs in to a local EQEmu test server with the
  release client: in the background, with its own settings folder holding one
  login server, straight to `server` and `character`. Once in the world, a
  `--script-control` script camps out and closes the client. The report gives
  the zone and the seconds to reach it. A login that never reaches the world is
  tried once more after `retry_after_seconds` (120), since a character left
  linkdead by a run that was cut short can refuse it for a while. It refuses any login server not on a
  loopback, private or Tailscale (100.64.0.0/10) address. The account file is a
  JSON object with `user` and `pass` (git-ignored, kept outside this folder);
  its values only ever go into the client's environment. Use an account no one
  else plays, since a login there ends another session on it;
- with `visual_checks.enabled`, draws the offline scenes of `visual-checks/scenes.json`
  with the night's client and compares them with the pictures a person approved, in
  `visual_checks.baselines` ([docs/visual-checks.md](../../docs/visual-checks.md)).
  A scene that differs is drawn once more and reported only when it differs again,
  with how much changed. The approved pictures are only read. The new ones stay on
  the PC, in `runs\<date>\visual\changed\review.html`, and only for a night on
  which a scene changed. `visual_checks.eq_dir` is the installation the approved
  pictures were drawn from, when the bench uses another;
- checks what a release depends on besides our own code (`supply-checks.ps1`), so
  that it isn't first found on a release tag: the packages in `Cargo.lock` against
  `deny.toml` (needs `cargo install cargo-deny --locked --version 0.22.1`), the files
  the Linux package downloads against their SHA-256s, and whether the client builds
  against the newest main of `<workspace>\repos\eq-network`. An SDK change the
  client has yet to follow is a line in the report, not a problem: the next pin takes
  care of it. A check that can't run says so and fails nothing;
- writes `runs\<date>\report.md` and `results.json`, with the change since the
  night before. The newest 30 runs are kept.

`nightly.ps1 -SkipTests` leaves out CI's checks, `-SkipBench` the bench,
`-SkipSmoke` the smoke login, `-SkipVisual` the screenshots and `-SkipSupply` the supply checks. Before each bench run it waits, up to `busy_wait_minutes` (60) in all, for any other game client or build (cargo, rustc, linker) to end; runs measured anyway are noted in the report.

## Slowdowns

Budgets catch a jump past a fixed line. `perf-history.ps1` catches smaller ones and
says where they came from. `history.jsonl` gets one line per scene and night, and is
never trimmed: the revision, the eq-network pin, the setup (machine, processor,
graphics card and driver, Windows, power plan, toolchain, window size, scene, zone
files), the load before the runs, every run's mean and their spread, the frame-time
tails, hitches, startup and peak memory.

A night is held to the scene's level, the best that three good nights in a row had
under the same setup. The build that set the level is kept under `exes\`, so a creep
is measured from where it began and not from last night. Each figure has its own level,
and a build speaks only for the figures whose level it set or came close to, so a
night can need more than one of them. A night with other
work running, a loaded processor (`idle_load_limit`, 15 percent) or a failed run is
kept but not judged.

A scene over its limits is not reported yet. The build that set the level and
tonight's are measured in turns, `recheck_pairs` (4) times each, and then:

- tonight's is slower in at least three pairs of four: a problem in the report, with
  the figures and the commits since that build, and the eq-network range if
  the pin moved. It is repeated each night, without a new recheck, until it is fixed
  or accepted;
- both are alike and slow: the machine changed, not the client. The report says so,
  and the scene gets a new level. The first night under a new setup, such as a new
  graphics driver, is always measured this way;
- neither is slow any more, or the runs disagree: said in the report, judged as nothing.

`nightly.ps1 -Accept SCENE` takes a slowdown worth its price as the new level.
The limits are 5% for the mean frame time, 8% for p95, 15% for p99, 50% for hitches,
5% for peak memory and 50% for startup, each with a least amount; `regression_limits`
in the config changes a share, such as `{ "mean_ms": 0.03 }`.

## Finding the commit

`bisect.ps1` walks `main`'s own line between a good and a bad revision, in its own
worktree, with a script, a focused test or a bench scene as its question:

    bisect.ps1 -Name slow-qeynos -Good 432b6bc3 -Bad 56c8d75e -Scene qeynos2-plain
    bisect.ps1 -Name lost-loot -Good v0.1.0 -Bad origin/main -Package eq-client-state -Test loot::tests::keeps_the_last
    bisect.ps1 -Name odd-crash -Good v0.1.0 -Bad origin/main -Script C:\work\crash.ps1

It asks both ends several times first and goes no further unless they differ and hold
still. A revision that does not build, lacks the test or gives noisy answers is
skipped, as is one whose script throws (one that wants every error to count so sets
`$ErrorActionPreference = 'Stop'` itself), never counted as the defect, and missing assets stop the search. It names one
commit only when the commits on both sides of the change answered, and answered the same
again; otherwise it gives the range left. `bisect\<name>\report.md` has every answer
with its evidence. `-Until 16:50` stops it in time and `-Resume` goes on. See the top of
the script for the exit codes a `-Script` uses. A test that crashes its whole process
counts as broken setup: ask for it with `-Script`.

`test-perf.ps1` checks the judgement of both on made-up figures, in a temporary folder.
It runs on any system with PowerShell 7, or with Windows PowerShell; away from Windows
it leaves out the script reproducers.

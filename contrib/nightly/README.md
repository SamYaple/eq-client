# Nightly run

An unattended nightly check of `main` on a Windows development PC: CI's
Windows checks, a frame-time and memory bench of fixed offline scenes against
budgets, and one short report. Nothing here connects to a server.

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
`-SkipSmoke` the smoke login and `-SkipSupply` the supply checks. Before each bench run it waits, up to `busy_wait_minutes` (60) in all, for any other game client or build (cargo, rustc, linker) to end; runs measured anyway are noted in the report.

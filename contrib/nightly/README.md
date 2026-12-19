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
- writes `runs\<date>\report.md` and `results.json`, with the change since the
  night before. The newest 30 runs are kept.

`nightly.ps1 -SkipTests` runs only the build and the bench; `-SkipBench` only
the checks. Before each bench run it waits, up to `busy_wait_minutes` (60) in all, for any other game client or build (cargo, rustc, linker) to end; runs measured anyway are noted in the report.

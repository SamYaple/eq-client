- Crash reports are safe to file as written: `report.md` no longer carries a
  panic message that can quote names or paths, nor folders of this PC or the
  build PC; those stay beside it in `details-local.txt`. The filing command in
  `bead-command.txt` now quotes its arguments, so nothing in them can run.

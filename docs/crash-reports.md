# Crash and hang reports

[Documentation index](README.md)

When the client panics, stops drawing, loses its network thread or ends
without a word, it writes a report on this PC. Nothing is uploaded anywhere.
Each report is meant to become one bead (or issue) as it stands.

## Where reports go

Each report is a folder of its own in the settings folder's `crash-reports`
(on Windows `%APPDATA%\eq-client\crash-reports`, or under `--settings-dir`),
named for the time in UTC and the kind of trouble, such as
`20261218T163000Z-panic`:

| File | What it holds |
| --- | --- |
| `report.md` | A title line, what happened, when, the build, how long the client had run, the system, and for a panic its message, place, thread and backtrace. It is a bead's body as it stands. |
| `recent-log.txt` | The client's log for the last 30 seconds before the report, kept in memory while the client runs, with thread names. It can hold character, zone and server names. |
| `minidump.dmp` | Windows only: every thread's stack at the moment of the report. Open it in WinDbg or Visual Studio with `eq-client.pdb` from the same build. |
| `bead-command.txt` | The one `bd create ... --body-file report.md` line that files the report as a bead; run it through your `bd` wrapper. |

## What writes a report

| Kind | When | Notes |
| --- | --- | --- |
| `panic` | Any thread panics. | One report per code location per run, at most five a run, so a repeating panic can't fill the disk. |
| `window-stall` | The window draws no frame for 15 seconds. | The minidump shows where the frame is stuck: the main thread, or a frame system on a worker thread. A minimized window keeps drawing, so minimizing never counts. If frames come back, the report says how long the stall lasted. |
| `network-stall` | In a zone, the network thread goes 3 minutes without handling an event. | A zone session reports at least every 30 seconds however quiet the zone is. At the login, server and character screens the thread may wait on the player, so it is not watched there. |
| `unclean-end` | The next launch finds that a run never ended. | Covers crashes in native code (such as a graphics driver), stack overflows, and a killed process or lost power, none of which run any client code. The report carries the end of that run's log file. A run killed during a stall it already reported adds a line to that stall's report instead. |

Stall reports are capped at three of each kind a run.

Each running window leaves a small file in `crash-reports\.runs` and takes it
away as it ends; that is how the next launch tells a run that ended without a
word. Clients running side by side are told apart by process, so one never
reports another that is still running.

## Checking that reports work

The hidden switch `--crash-test panic|hang|abort` fails on purpose once the
window has drawn for ten seconds: a panic in a frame system, a frame held up
for 25 seconds, or an immediate end of the process (reported by
the next launch).

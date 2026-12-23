# Local script control

[Help home](README.md)
[Run controls](running.md)
[Command reference](reference.md)

Start the client with `--script-control DIRECTORY` to control its existing script
executor through local files. Use a new private directory; the client creates it
and refuses an existing path. Each launch needs its own directory. This option
works without an initial script and can run scenarios after you log in normally.

Runs proceed while you use another application. For a window that also does
not take focus as it opens, add `--script-background`: `--script-control new-control --script-background`.
No dummy initial script is needed. You may focus the client
or hover the physical pointer to watch read-only progress. Your own movement
keys end the run, as does keyboard, button or wheel input in the client during
held script input; other input there makes it wait, and status reports
`waiting_for_input` when it is waiting to take ownership. Background clicks and
holds use the script pointer while native hit testing is isolated; the physical
pointer is never moved and cannot create a second synthetic click target.
See Run controls for the full input handoff rules and the platform limits on
initial non-activation.

Use `--script-follow` to append actions during a healthy running scenario. The
control inbox lets you explicitly start another scenario after completion, Stop,
an error, a session ending or the runtime limit. It does not resume or retry a
failed scenario automatically. Every run uses the same parser, input ownership,
local-only commands and limits as the workbench.

## Submit a request

Read `status.json` and copy its `instance` into a request. Write a temporary file
beside `request.json`, then atomically rename/replace it as `request.json`. Do not
edit the inbox in place or append requests. Submit one request at a time and wait
for its receipt before replacing the inbox.

For a test session that needs empty hands, set `EQ_TEST_EMPTY_CURSOR=1`
before launching the client. Each start then requires a connected character,
known inventory and cursor money, no unsettled cursor operation, and no held
or queued item or coins. A rejected request sends no input. The client checks
again after the first receive pass before running any steps. A change during
that pass fails the run. Later steps can pick up items normally.

Status includes `cursor_setup` with `required_by_default`, the observed
`queued` count (null when unavailable) and `state`. A ready state is
`empty`. Rejections use `cursor_unavailable`, `cursor_inventory_unknown`,
`cursor_pending`, `cursor_item`, `cursor_queued`, `cursor_coins_unknown`
or `cursor_coins`. Wait for missing data or explicitly prepare the character,
then use a new request ID. The check-only mode reads the local view and leaves items in place. It cannot predict future server updates.

To put items away automatically, launch with `EQ_TEST_EMPTY_CURSOR=store`
instead. With that mode enabled, an accepted guarded start can **move real
items** before its first script step. Status reports `cursor_setup.store_items`.
Each move fills a compatible stack or uses a free general or bag slot. Setup
never equips, swaps, drops or destroys an item, and leaves coins alone.
The next move waits for the worker's settled inventory to match the expected
slots and queue. The normal refusal window can settle moves by silence on
some servers. This does not prove server acceptance.

If space runs out, setup fails with `cursor_no_room`. Already stored items
stay in place and the remainder stays on the cursor. A refusal, a changed
inventory, an unexpected confirmation, a session change or a timeout also
stops setup. There is no replay or rollback of submitted moves. Storage is
bounded to 60 seconds from its first attempt, including time spent paused,
and at most 128 moves. If storage is needed, a script with only function
definitions is rejected before anything moves. Check the run result as well
as the start receipt.

**For the script that logs in**, include `"require_empty_cursor": false`
in its start request. With either `1` or `store` enabled, a guarded start
before world entry is rejected with `cursor_unavailable`. Omit the override
on subsequent starts to use the session setting again.

Use `false` for cleanup or an intentional preloaded cursor too. A start can
set `"require_empty_cursor": true` for a single check. Without the environment
setting or a request override, starts work as before.

To start an immutable source snapshot:

```json
{"version":1,"instance":"copy-from-status","id":1,"op":"start","source":"report(\"ready\")\nscreenshot(\"ready.png\")\n"}
```

`source` is inline UTF-8 script text. Screenshot filenames are relative to the
control directory. Source paths, shell commands and remote requests are not
accepted by this interface. Unknown fields are rejected. The JSON file is capped
at 256 KiB; decoded script text retains the 128 KiB source, 500-action and
15-minute limits from Run controls. Request files must be ordinary files; links,
reparse points and directories are refused.

For actions that must stay in one observed world, copy both identifiers from
`status.world` into the optional `expected_world` field on a start request:

```json
{"version":1,"instance":"copy-from-status","id":10,"op":"start","expected_world":{"admission_id":42,"zone":"samplezone"},"source":"wait(1000)\npress(\"W\")\n"}
```

The executor checks both values together before dispatching input or an action,
and again after receiving world updates before input handlers run. Zone names
match the server-reported short name exactly, including case; copy the value
from status. A transfer, disconnect, different admission, or different zone
fails the scoped run, releases held input, cancels pending clicks and discards
remaining actions. The check stays active during waits, loops and pauses.
Re-entering the same zone under a new admission also fails. A `walk_exit`,
`cross_zone` or `travel_to` leaves the zone on purpose, so its crossing does not
fail the run. After `walk_exit` only a run with nothing left to do ends well;
after the other two the run is for the zone the player arrived in. The failed run
retains `expected_world` and `scope_refused: true` in status; its message gives
the expected and observed world. A start receipt only queues the run, so a stale
scope can receive `start_queued` followed by a failed result before any action.

This is a caller-selected local precondition, not server permission or proof of
an action's outcome. It cannot undo commands already submitted in the matching
admission. Scoped chat and GM messages carry their originating admission through
the worker queue, with ordinary chat timing; an old admission is refused before
features can observe or send it. Deferred target, guild, sharing and follow
requests also retain their script world stamp until their local handler runs.
A native replacement clears that request's script stamp. Other gameplay uses
its existing admission-bound command paths. Unscoped starts retain
their usual behavior, including login and cleanup scenarios across zones. Status
and Stop requests remain available independently of the scope. A separate
`zone.name` condition in script source does not bind a later action to that zone.

An active run, including a paused or followed run, rejects another start. There
is no gameplay queue or automatic replacement. To stop, use the run ID actually
reported by status:

```json
{"version":1,"instance":"copy-from-status","id":2,"op":"stop","run_id":1}
```

Stop requests the workbench's normal immediate Stop: release synthetic input,
cancel a pending click and discard remaining actions. It does not camp or close
the client. A delayed stop for an older run is rejected. Wait for that run's
`stopped` outcome, then use a new request ID to start another scenario.

IDs are positive unsigned integers and must increase. An exact repeat of the
last processed request returns its cached receipt and never executes again.
Changing a request while reusing its ID gives `id_conflict`; an older ID gives
`stale_id`. A rejected valid new request also consumes its ID. Correct a rejected
scenario and submit it with a higher ID, rather than retrying its old request.

## Observe the result

Poll `status.json`. It is replaced as a complete JSON document about four times
per second while file work can proceed. Reading it does not need a request;
`{"version":1,"instance":"copy-from-status","id":3,"op":"status"}` also
requests an observation.

| Field | Meaning |
| --- | --- |
| `version`, `instance` | Protocol version and this client launch's identity |
| `client_state`, `revision` | `open` or `closed`, and the publication heartbeat |
| `last_processed_id` | Highest consumed request ID |
| `last_request` | Last receipt: `id`, `outcome`, `code`, `run_id`, `line`, `message` |
| `run` | Current/latest run: `id`, `origin`, `phase`, `line`, `completed_steps`, `total_steps`, `elapsed_ms`, `message` |
| `recent_runs` | At most 16 terminal run snapshots, oldest first |
| `admission_id` | Current connected online admission outside a zone transfer, or null |
| `world` | The same admission plus its server-reported zone short name, or null; copy both into `expected_world` |
| `control_health` | State of the local file exchange. See [Control health](#control-health) |
| `runbook` | Current test checklist or null. See [Runbook checklist](#runbook-checklist) |
| `runbook_export`, `runbook_ui_export` | Latest harness and window export attempts, respectively, or null. See [Export a checklist](#export-a-checklist) |
| `protocol_error`, `io_error` | Malformed-request or file-channel failure, otherwise null |

For a linear run, `total_steps` is the accepted action count. For a structured
run, `total_steps` is null because branches and loops determine how many
actions will run. Structured snapshots also report `authored_actions` for the
accepted action lines and `executed_statements` for structured interpreter
steps, including condition checks and repeated action lines. `completed_steps`
counts actions that finished in the executor. Use `phase` to determine the
run's outcome.

Every run snapshot also includes `expected_world` (null for an unscoped run)
and `scope_refused` (whether a mismatched world stopped this run).

`last_request.outcome` is `accepted`, `rejected`, `stop_requested` or `observed`.
Start acceptance means only that a validated local run was queued. It does not
mean an action ran or a server accepted it. A stop receipt also precedes the
executor's terminal result. Check the matching request ID and then the matching
run ID; CLI and workbench runs have their own run IDs with origin `other`.

Run phases are `queued`, `running`, `waiting_for_input`, `pausing`, `paused`, `following`, `completed`, `stopped` and `failed`. The source
line and bounded final message identify an error without copying the script into
status. A terminal result remains available after the active executor is removed.

On shutdown the client tries to publish `client_state: "closed"` and marks an
unfinished run as failed. With script control enabled, the client exits with a
nonzero code if it cannot confirm this write within one second. A crash, file
error or timeout can leave the last status at `open` or leave no file at all.

After the process exits, stop polling. Check the exit code and require a closed
status for the same instance. Treat a missing or stale final status as an
unconfirmed shutdown. Check the requested run's result separately. A closed
client does not guarantee a clean logout, script completion or server acceptance.

## Control health

The Runbook window and `status.json` show the client's last observation of the
local file channel. It is `waiting` before the first successful exchange,
`ready` after an exchange (displayed as **Control files exchanged**),
`request_error` for malformed input, or `io_error` for
a file error. The client shows `stalled` when two seconds have elapsed since
the last successful exchange without a newer one. Normal shutdown publishes
`closed`. Monitor advancement of `revision` separately because a file error
or a stalled exchange can prevent a new status from reaching disk. This health
field describes the file channel. The script and checklist have their own states.

## Runbook checklist

When launched with `--script-control`, open **EQ → Runbook** while in the
world to watch the harness's current checklist. The window also opens by
itself when a checklist starts. **Pause** holds the running script between
statements, with or without a checklist, and then reads **Resume**.
You can move, resize, minimize or close it without losing the checklist.
Drag an edge or corner to resize it. The rows wrap to fit, and the client
remembers the size with the character's window layout. The local harness
can submit new checklists and results while a gameplay script is running.

Start a checklist through the same private request file and request ID
sequence. Supply the title and ordered items inline.

```json
{"version":1,"instance":"copy-from-status","id":4,"op":"runbook_start","runbook":{"title":"Spellbook search","items":[{"id":"search","label":"Search filters the spell list"},{"id":"clear","label":"Clear restores the full list"}]}}
```

The `runbook_started` receipt accompanies the new `runbook` snapshot. Its
`id` is the start request ID in this client instance. Every item begins
`pending`. To reset, send another `runbook_start` with a fresh request ID.
The new checklist replaces the old one and clears all results and notes,
even if you reuse the title and item IDs.

The harness can report progress or an outcome for each item independently.

```json
{"version":1,"instance":"copy-from-status","id":5,"op":"runbook_result","result":{"runbook_id":4,"item_id":"search","status":"running"}}
```

```json
{"version":1,"instance":"copy-from-status","id":6,"op":"runbook_result","result":{"runbook_id":4,"item_id":"search","status":"passed","after_request_id":5,"note":"Only matching spells were visible.","evidence":{"kind":"manual_witness","reference":"witness-search-1"}}}
```

The result must target the current `runbook.id` and an item in that
checklist. The client rejects stale checklist IDs with `runbook_changed`
and unknown items with `unknown_runbook_item`.

- `pending` means the harness has submitted no report for the item. Submit the
  first report without `after_request_id`. Existing direct `passed` and
  `failed` reports are still supported.
- `running` and `blocked` describe active work or a missing prerequisite.
  To change either report, supply its `report_request_id` as
  `after_request_id`. Capture that ID with the observation. A report based on
  an older row gives `runbook_item_changed`.
- `passed`, `failed` and `skipped` are final in the current checklist. A
  conflicting report gives `runbook_item_already_reported`. An identical
  report is idempotent and keeps the original row and checklist revision
  even after the admission changes or ends.

Check for `runbook_result_recorded` and read the item back in
`status.json`. The `runbook` object includes `id`, `title`, `revision`,
`reported_by: "producer"`, `health` and ordered `items`. The revision is zero
until the first report and then takes the ID of the last request that
changed a row. Each item includes `id`, `label`, `status`, `note`, `evidence`,
`admission_id` and `report_request_id`. Optional values and the request ID for
a pending row are null. The receipt's `run_id` is reserved for the gameplay
executor.

`health` contains the count for each row state. The overall `state` is
`complete` when every row is final (displayed as **All rows reported**),
`running` when any row is running,
`blocked` when work is blocked and no row is running, `pending` when all rows
are pending, or `incomplete` when final and pending rows coexist. Read the
individual counts to distinguish passes, failures and skips.

The optional `evidence` object has a `kind` of `scripted_observation`,
`manual_witness` or `received_data` and a `reference` of 1–96 ASCII letters,
digits, hyphens or underscores. Use a private artifact ID. The client displays
the producer's category and reference literally. It keeps them separate from
the client-observed script phase and online admission. A category describes
what the producer cites. A row pass means the harness reported a pass, and
server confirmation needs its own evidence. The client treats the reference
as opaque text. Omitted or null `note` and `evidence` represent absence.

Use 1–64 items with unique, case-sensitive IDs of 1–48 ASCII letters,
digits, hyphens or underscores. Titles, labels and optional notes are
nonblank single-line UTF-8 text, limited to 96, 120 and 180 bytes
respectively. Control characters, line separators and bidirectional formatting
controls are rejected. Use brief evidence summaries and keep credentials and
raw captures out of the request. Malformed payloads appear in `protocol_error`.

The checklist represents the harness's test run and can span login, zoning
and logout within this client instance. For a zone-specific observation, copy
the positive `admission_id` from status when collecting the evidence and
include it in the report. The client rejects new or changed reports scoped to a
different or no longer active admission with `runbook_admission_changed`.
Leave it absent for checklist
reports that intentionally span admissions or describe an offline case.
Previously recorded rows retain their original scope across zoning and
logout. Script progress, server traffic and window visibility leave row
state to the harness.

### Export a checklist

Select **Export JSON** in the window, or submit a control request naming
the current checklist.

```json
{"version":1,"instance":"copy-from-status","id":7,"op":"runbook_export","runbook_id":4}
```

Both entry points capture the checklist at its current revision and write to
the private control directory. A control request writes `runbook-export.json`;
**Export JSON** writes `runbook-ui-export.json`. Each successful export
atomically replaces the previous file from the same entry point. The export
contains the control version, instance, request ID (null for the window),
admission at capture time and the captured `runbook`. Keep it private
alongside any cited evidence.

A control receipt of `runbook_export_queued` records acceptance. Wait for
`runbook_export.state` to become `written` with the matching `request_id`,
`runbook_id` and `revision`, then read back the matching export before starting
another export. The attempt can also be `writing`, `failed` with an error,
or `unconfirmed` if the client closed before observing the write result. A
failed attempt can leave an earlier file in place. A request for a replaced
checklist gives `runbook_changed`, and a second harness export while its
previous one is writing gives `runbook_export_busy`. Window attempts appear
independently in `runbook_ui_export` and in the window's export label. Changes
to the checklist after capture appear in a subsequent export.

## Explicit recovery

After a terminal error you can inspect its line and submit a different small
scenario without restarting the client or rewriting an earlier script. For an
ordinary camp request, use the normal commands and wait for the character list:

```eqscript
slash("camp")
wait_select()
report("after_camp")
```

Failure remains an error requiring attention. The bridge adds no automatic
retry, resume, quit or forced disconnect. Keep scripts, status, screenshots and
controller files private; a request file grants the same script actions as Run
in the workbench.

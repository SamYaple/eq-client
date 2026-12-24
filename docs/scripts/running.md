# Run controls and troubleshooting

[Help home](README.md)
[Examples](examples.md)
[Command reference](reference.md)
[Variables, conditions and loops](language.md)

## Check syntax before running

Use `eq-client --check-script --script scenario.eqscript` to parse the complete
file and exit before settings, assets, network or graphics setup. It prints a
statement count on success or an error line on failure, without printing source
text. The option requires `--script` and cannot be combined with `--script-follow`.
It executes no steps; session permissions and world conditions are checked when
a script runs.

## Workbench opening at launch

Scripts starts closed unless the launch includes `--script-editor`. Supplying
`--script`, `--script-control` or `--script-background` does not open it. If a
test shortcut opens the workbench unexpectedly, check its launch options for
`--script-editor` and leave that option out when the window is not wanted.
The sample in a new editor buffer does not run until you choose Run.

## Saved script hotbuttons

While playing a character, save an `.eqscript` in the installation's `Scripts`
folder. Clear the item cursor, choose **Hotbutton** beside Save, then click
the hotbar slot where you want the script. Placing it over an existing
shortcut puts that shortcut on the hotkey cursor. Bindings are saved with
the character's hotbar.

Click the slot or press its assigned hotbar key to start the saved file. The
button stays latched with a green outline and says **Running** while its run is
active. Press it again to request a pause at the next statement boundary. **Pausing** means the
current action is finishing; **Paused** has an amber outline and distinct label.
Ordinary buttons also use an amber fill. Press a paused slot to resume the same
run at that point. The usual held-input cleanup applies to pause and stop.

Right-click the slot to stop its playing or paused run immediately. The file
binding stays in place. Completion, an error or Stop elsewhere clears the
latched state. Starting again reads the saved file anew; resuming keeps the
existing run's source snapshot. A shortcut never replaces or controls an
unrelated run. Missing files and parse errors are reported without starting.

## Execution view

The current line is highlighted in the running source snapshot. Linear scripts show completed and total actions. Structured scripts show how many statements ran and how many actions finished, since the path depends on observations and loop counts. The Execution state panel shows the last branch result, current loop iterations and initialized variables. Scroll that panel for more bindings. Recent events and the final outcome remain after execution, including the source line that failed. The event list retains the most recent 64 entries.

Pause waits for a statement boundary. A long wait, held key or navigation action finishes before the pause takes effect. Stop is immediate and releases synthetic input. Step over runs one complete action, assignment, condition or loop header before pausing again. Explicit pause time does not count toward the overall run limit.

## Breakpoints and stepping

Click a line number in the editor to put a breakpoint dot on that line, and click again to remove it. A dot on a comment, a blank line or `pass` moves to the next statement below. A run pauses before a statement with a dot every time it reaches it: on each pass of a loop, at an `elif` or `else` only when the branches before it were false, and on a `def` line at every call of that function. Dots stay on their lines while you edit and when you reload the file; opening another file clears them. The Execution view shows the same dots; scroll its source with the mouse wheel, and it returns to the next line when the run moves on. During a run the Editor tab shows the script read-only. While the run is paused you can move the caret there for Run to cursor and add or remove dots, and the run uses the new dots when it continues.

The controls at the top right of the editor and of the Execution view, from left to right:

- **Run** starts the script.
- **Run to cursor** starts the script and pauses once before the statement at the caret's line. While a run is paused, click a line in the Execution view's source to choose where it stops instead; the chosen line is shaded until Run to cursor resumes to it. On the line the run is paused at, it runs until that line comes round again.
- **Pause** and **Resume** pause between statements and continue.
- **Step over** runs one statement and pauses before the next; a call runs to its end first.
- **Step into** runs one statement and pauses before the next, stepping into a function it calls.
- **Step out** runs to the end of the current function call, or out of the innermost loop or branch at the top level, and pauses there. Inside a function it leaves the call even from inside a loop or branch.
- **Stop** ends the run.

A breakpoint met on the way still pauses there and ends a Step over or Step out; Run to cursor still pauses at its line when the run gets there.

If the connection ends after a run has entered the world, the run fails with `Session ended` and releases its synthetic input. A normal zone handoff does not end the run; use `wait_zone` before actions that require the destination zone.

## Focus and pointer ownership

Scripts run without the client window's focus on every server. You can use another application, or watch the client, while a run goes on. A run ends early when your own movement keys or mouse steering take the character, or when you press a key or button in the client while the script is holding one of its own. Other keyboard, button or wheel input in the client only makes the run wait until it stops. Input in other applications never reaches the run.

Typing in the workbench belongs to the editor, not movement or chat. While a script runs, the editor gives up keyboard focus so script-generated keystrokes reach the intended controls.

### Starting without taking focus

Add `--script-background`, as in `--script scenario.eqscript --script-background`, to also ask for a window that does not take focus as it opens. Control-only startup also works: `--script-control new-control --script-background`. The option requires a script or control inbox; both can be supplied together. It works with every server provider and with `--script-follow`. It never changes the focus of an existing window. The platform controls whether that request is honored.

You may focus the client and hover the physical pointer to watch a run. While the script owns input, its own pointer routes UI actions and the physical pointer cannot create a second target. Named-control visibility, clipping and coverage checks still apply. The physical pointer is never moved.

Genuine keyboard, button or wheel activity in the client gives the player the input at once, and the run waits. A bound movement key, or mouse steering that turns the character, ends the run and releases the script's controls. So does native input while the script holds a key or movement action, or has a press or gesture in progress, so a real press and a scripted one never mix. Start a new run to continue after that.

When the script holds no controls, waits use their normal deadlines. Observations, reports and the direct `gm("push …")` test fixture can also run while a physical key is held. When a step needs input, it stays first in line until the first frame clear of native activity. Later steps wait behind it. This applies to clicks, scripted keys, slash commands and social activation.

A chat line you have open is yours. A click by the script leaves it open, and a `press`, `hold` or `key_down` waits in the same way until you send or close it, so a script's keys never add to your words or send them. Keys go into a line the script opened itself, until you add words to it, which makes it yours. It opens empty: words you left in a closed line move to the lines Shift+Up brings back. The chat's Send button does nothing for a script with a line of yours. The same goes for an item link a script puts in the line: a step waits, and a click on a control that writes in the line, such as an item link or Link All, writes nothing in yours. A script's keys do go into any other box you leave open.

During a routed destination walk, you can type chat, click UI controls, orbit the camera and zoom while the character keeps walking. The right mouse button turns only the view then, until you let go of it. A bound movement input, or both mouse buttons together, interrupts the walk. Detaching Free Camera pauses travel. Reattaching it replans the route from the character’s current position.

A run can minimize, restore, drag and resize the Runbook through its ordinary window controls.

Bounded `wheel("world", …)` and `look("world", …)` gestures use the script's drawn pointer
and the ordinary world camera path. Moving the mouse alone never stops a run
or changes a scripted look. See the [command reference](reference.md).

Running without focus does not enable `gm` or `chat`, change the selected server, or imply an online launch. Network restrictions, gameplay validation, named-control visibility and geometry checks, source and runtime limits, and Stop remain in effect.

## Limits and errors

- Source: at most 128 KiB of UTF-8 text.
- Source statements may occupy up to 500 nonblank, noncomment lines, including block delimiters and accepted follow appends.
- Structured snapshots can execute up to 5,000 statements and 500 actions under the default run length. Structured actions start at least 100 ms apart when handed to the driver, at every run length. Scripts without variables or blocks keep their usual cadence.
- Run: at most 15 minutes under the default run length, excluding explicit pauses.
- Key holds and traces: at most 10 seconds each.
- Ordinary waits and pointer waits: at most 2 minutes each.
- Walks: at most 30 minutes each. Time spent waiting for the zone's floors and mesh is not counted; that wait ends after 5 minutes. Searching for a reachable zone line counts toward the time limit for the walk. A walk that gets no nearer ends within seconds, however long it was given.
- World-entry waits: at most 3 minutes.

### Run length

How long a run may go is your choice, on every server. The dropdown beside the run controls in both the Editor and Execution tabs names the length the next Run uses. Open it and choose default (15 minutes), 30 minutes, 1, 2, 4, 8 or 24 hours, or no limit. Opening or dismissing the list does not change the length. Both tabs show the same choice; it cannot change during a run. It starts at the default on each launch, or at what `--script-run-length` gives: `default`, a number of minutes from 1 to 1440, or `none`. A custom number of minutes from the flag remains in the dropdown. Runs started from `--script` and the control inbox use the flag. No statement or line in a script can set or raise its own length.

The dropdown choice lasts for the current session and is not saved between
launches. A new session starts at the default 15 minutes unless its command line
supplies a different length.

- **Default** keeps the bounds above: 15 minutes, 5,000 statements, 500 actions and loops of at most 100.
- **Minutes** caps the run's time at that many minutes and lifts the counts of statements, actions and loop iterations.
- **No limit** has neither: the run goes until it ends or you press Stop.

Every length keeps the same paces (100 ms between structured actions, the chat and server paces), the per-step waits and holds above, the input and focus rules, and the local-only `gm` fixtures. A logic-only loop runs one statement a frame, so it never freezes the client, and Stop always ends the run on the next frame and releases held keys and buttons. The Execution tab shows the time so far and the length chosen. What a server's rules say about unattended play is for you to know and follow.

Use `--script` with a complete UTF-8 file to run control flow from an external editor. `--script-follow` can load that initial snapshot. A snapshot without control flow then accepts appended ordinary action lines. A snapshot with control flow takes no appended lines, because they would run ahead of the program's next statement: any append stops follow mode with a line error before it runs, as an appended control-flow or assignment line does. Run a fresh snapshot to add more structured code.

A parse error prevents a run from starting. Runtime failure retains its explanation and source line. A file error leaves the editor buffer intact. If Save reports an external change, save to a new path to preserve both versions, or explicitly reload the disk version.

The opt-in [local file control](control.md) inbox can submit a distinct new run
after a terminal outcome without restarting the client. It uses this executor's
same limits and controls, and requires an explicit request for every new run.

Inventory clicks use the ordinary item controller and current inventory revision. Valid moves apply to the local projection and enqueue in order, with no wait between moves for worker or server replies. Scribing still requires preceding moves to be submitted locally. A local rejection or intervening inventory update discards speculative descendants; queued results drain before another selection can start. The displayed placement remains a prediction until server evidence resolves it. A correction can require a fresh inventory snapshot. An explicit `wait` step still pauses for the requested duration.

## Privacy

Use fake names in shared examples. Keep credentials, private character names, screenshots, packet captures and live-test scripts in your own private files. The workbench saves only when asked and does not publish scripts.

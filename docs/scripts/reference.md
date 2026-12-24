# Language and command reference

[Help home](README.md)
[Examples](examples.md)
[Run controls](running.md)
[UI target reference](targets.md)
[Variables, conditions and loops](language.md)

## Language

One statement per line. Blank lines are ignored. `#` begins a comment, including after an action. Every action is a call with literal arguments separated by commas, such as `hold("CTRL+I", 500)`: quote text and leave numbers bare. The forms below name each argument; a quoted word must be written as shown, square brackets mark an optional argument, and `target...` stands for the words of a [UI target](targets.md), each quoted. Commands that carry free text, such as `report`, `slash` and `gm`, take one quoted string. See [Variables, conditions and loops](language.md) for variables, blocks and the rest of the syntax.

Durations are milliseconds. Headings use EQ's 0 to 512 units; positions and distances use EQ world units unless described as screen pixels. The first invalid line prevents the entire buffer from running.

## Boat acquire/release

`boat("acquire")` and `boat("release")` use the same deferred actions as `/boat acquire`
and `/boat release`. EQEmu offers this first slice for a supported race-141
vessel under the player's current accepted floor link. There is no steering
command. P99 and EQMac are unverified gaps. Script step completion means input
submission; inspect `report([label])`'s movement `boat_control` for correlated state and
`boat_control_notice` for the separate raw received packet. An unresolved acquisition needs an observed release echo before a same-ID
retry; a completed ordered release permits ordinary reacquisition. Walk-off, camp and admission changes withdraw local control. An unanswered
floor-link withdrawal is retried until the worker reports changed state; queue
acceptance alone does not settle it.

## Alternate advancement

These three steps are this client's own words, not the official client's. The official `/alternateadv` subwords haven't been read yet (R49-40b), so no slash form is offered for them.

- `train_aa(rank_id)`: buys the AA rank with this definition id, as the window's Train button does, without its question. It spends points, which nothing gives back. The window's rules apply: the rank must be the next one, with the points and the level for it, and no other purchase waiting. Otherwise the reason is said in chat and nothing is sent.
- `activate_aa(rank_id)`: asks to use an owned rank's ability. It takes no target.
- `aa_split(percent)`: asks to send this share of experience, from 0 (off) to 100, to AAs.

Each step posts one request for the current admission and moves on. It never waits for the server and never tries again. `activate_aa` and `aa_split` check nothing themselves: no window of the client asks for them yet, so the session alone decides, and when it refuses, the reason is said in chat. Only a local EQEmu or local TAKP session takes them until the AA live rows pass (checklist 6.581). Every other server type refuses them as not offered, and on the Mac-era client only `aa_split` goes for now. The steps need a character in the world.

`report([label])` also logs a "Script alternate advancement report" line with an `alternate_advancement` object (checklist 6.582). It holds numbers only, as the server sent them:

- `titanium`: the count of `definitions`; the `selections` ids; the `trainable` ranks as `{id, cost}`; the `activatable` rank ids; the profile's `points`; the latest `progress`; `unspent`; and the `timers` as `{ability, begin, end}`.
- `mac`: the `ranks` from `OP_RespondAA` as `{id, value}` with `spent`; the profile's `selections`; `points`; `progress`; and `timers`.

A fact not yet received is `null`. Each list is `{count, listed}`, with at most 64 entries listed. Trainable and activatable are for reading only: the session judges every request again.

## Tasks

- `accept_task(task_id)`: takes the task with this id from the offer the task window shows.
- `decline_tasks()`: declines the whole offer.
- `remove_task(task_id)`: removes this task from the Quest Journal at once, without the window's question. Its progress is lost.
- `task_history(task_id)`: chooses this finished task in the Quest Journal, which asks the server for its steps, as a click on its row does. The server is asked once every 1.5 seconds, and only for the one chosen last, so leave that long between two. Where the task was finished more than once, it chooses the last in the list.

Each step acts on the offer or the journal as it stands when the step runs, as the windows' own controls do, and never waits for the server. The script stops when the offer, the journal or the finished list doesn't have that id, or when the session takes no task requests. Only an EQEmu session takes them.

## Your current session

Run a script from the workbench while logged in to act on your current character. Commands use your existing target and UI state. Login and character-selection commands are unnecessary for this workflow.

- `wait_zone(shortname)`: wait for admission to the named zone.
- `wait_dead(milliseconds)`: wait for the targeted NPC to die or leave.
- `wait(milliseconds)`: wait without sending input.
- `wait_text(words, milliseconds)`: wait for a chat line holding the words,
  ignoring case, that arrived since the run started or since the last
  `forget_text()`. The time running out ends the step without stopping the
  run; `seen_text(words)` tells which ended it.
- `forget_text()`: from here on, only chat lines that arrive after this step
  count for `wait_text` and `seen_text`.

## Keys and UI

- `press(keys)`: press a key or chord for one frame, such as `I` or `CTRL+I`.
  In the world, `press("compass")` toggles the skinned compass (default key Alt+D). It shows the character’s true facing, including while the camera looks elsewhere. It stays steady at every Sense Heading skill level.
  `press("combat-abilities")` toggles the Combat Abilities window through its named shortcut.
- `hold(keys, milliseconds)`: hold a key or chord, then release it.
- `key_down(keys)` holds a key or chord across later steps.
  `key_up(keys)` releases the named explicit holds. Repeating `key_down`
  on an already held key creates no new press. Ordinary `press` and
  timed `hold` steps preserve any explicit hold of the same key.
  Completion, stop, error, pause, or native input takeover releases all
  script-owned holds. A genuine native hold remains owned by the user.
  In background mode, native input during a wait with no script-owned controls
  lets the timer and subsequent observations continue. The next step needing
  input waits in order until native activity clears.
  Resume does not press released latches again; issue `key_down` again after a pause.
  These steps use the ordinary keyboard path and current bindings.

  To overlap a mapped movement key with a world RMB turn, for example,
  `key_down("A")`, `look("world", 120, 0, 500)`, then `key_up("A")`.
  Choose the key from the current movement bindings. The world-look step
  still applies its ordinary focus, viewport, admission and camera checks.
- `click(target...)`: left-click a named control.
  For `click("answer", "no")`, wait for a fresh question to appear. Named
  confirmation buttons use the skin's `ScreenID`. The stock No button has
  `ScreenID` `No_Button` and XML item name `CD_No_Button`.
  A scripted left click on a Yes or No control checks the current question
  and the same visible control from press through release. Changing the
  question, covering the button or losing the tracked click fails the run.
  The execution history records `Confirmation click delivered: Yes` or
  `Confirmation click delivered: No` when the UI registers the click. Verify
  the action separately. For No on a ground drop the next frame also requires
  the drop handler to have accepted No, the confirmation to have closed
  and the original cursor item and revision to remain. An expired prompt
  cannot satisfy that check. The history records a separate result,
  `Drop declined and cursor retained`.
- `right_click(target...)`: right-click a named control.
- `click_with(keys, target...)` and `right_click_with(keys, target...)`: click a named control with modifier keys held, as a person holds them. `keys` is `"shift"`, `"ctrl"`, `"alt"` or a chord of them such as `"ctrl+shift"`. The keys go down with the button and come up the frame after it, so each window reads them as it reads yours. For example:
  - `right_click("slot", 22)` uses the item on release;
  - `click_with("shift", "slot", 23)` moves the whole stack, and `click_with("ctrl", "slot", 23)` moves one;
  - `click_with("shift", "coins", "purse", "platinum")` takes all of that coin;
  - `right_click_with("ctrl", "slot", 22)` puts the item's link in the chat line.

  A run that stops mid-click lets the keys go.
- `hover(target...)`: rest the synthetic pointer over a control.
- `click("world", admission, x, y)` points at logical window coordinates
  through normal scene input. Visible UI, the 3D viewport and current
  admission still gate it. An ordinary cursor drop uses the existing
  confirmation and saved drop preference.
- `click("spawn", admission, id, revision)`, `click("object", admission, drop_id)` and `click("door", admission, id)`, with `right_click` and `click_with` for a spawn: click a thing in the world, by the ids a fresh `report()` gives. The click obeys what is on screen: it acts only where the scene's own pick names that thing right now, so a thing a person couldn't click from here refuses the step and nothing is sent. A door takes a person's two clicks. See [World](targets.md#world).
- `hold_click(milliseconds, target...)`: hold the left button on a control. Holding a gem, a worn or carried item with a click effect, an Actions button or a hotbutton for more than 750 ms puts its hotkey on the cursor, and a click on a hotbutton puts it down there: `hold_click(1000, "slot", 22)`, then `click("hot_button", 1)`. An item picked up onto the cursor is not a hotkey.
- `drag(window, x, y)` drags a visible window by a reachable handle to the requested logical top-left position, within the screen. Locked or inaccessible windows fail the step.
- `resize("chat", "bottom_right", 48, 24)` drags a visible, resizable window's
  edge or corner. Choose `left`, `right`, `top`, `bottom`, `top_left`, `top_right`,
  `bottom_left` or `bottom_right`. The last two numbers are signed horizontal
  and vertical distances in the frame's logical pixels (each from -10000 to
  10000). Use zero for an unused axis. At least one distance must move an edge.
  For example, `resize("chat", "left", -20, 0)` widens the window to the left.
  The pointer needs an exposed handle and an on-screen destination. Normal size
  and position limits apply. The step fails if the size stays unchanged or
  capture is lost. Canceling can leave the window partially resized.
- `wheel("world", lines)`: turn the wheel over visible world space, from -64 to
  64 lines; positive zooms inward, negative outward.
- `look("world", dx, dy, milliseconds)`: hold right over visible world space and
  spread this relative mouse displacement over 1 to 10000 milliseconds, then
  release after the final input frame. Each axis is limited to +/-4096 physical
  pixels. `look("world", 0, 0, 500)` holds the view still for half a second.

World gestures require a player present, and the wheel an attached camera; a
look also turns the free camera. The drawn
script pointer chooses an uncovered world point; the step refuses when no
sampled point is clear. Wheel Zoom, Mouse Sensitivity,
Invert Y, attached camera limits and Look Spring retain their ordinary effects.
The wheel uses the normal chase/first-person transition; `camera` sets a chase
frame directly and therefore cannot test that transition. The look gesture
uses the right-button look ownership and ordinary character/camera turn path.
It never presses the OS mouse button or moves the physical cursor.

Stop, failed scope checks and session/zone changes release world gestures.
Pause finishes the bounded gesture before pausing. Genuine keyboard, button or
wheel input cancels an active gesture. Moving the mouse does not, and adds
nothing to a scripted look. A gesture
binds the admission it starts in even when the caller omits `expected_world`;
controllers should still supply the current `expected_world` for the whole run.
Script gesture results establish semantic input behavior; physical mouse
hit-testing, capture and feel need their own attended observation.

Click targets include `click("slot", 22)`, `click("spell_gem", 1)`, `click("hot_button", 1)` and `click("character", 1)`. They refer to controls, not arbitrary desktop coordinates. An invalid target produces a source-line error.

`click("destroy")` selects the whole cursor item or stack for destruction on P99
and Titanium EQEmu. It opens the ordinary confirmation; `click("answer", "yes")`
confirms that exact admission, item and quantity, while
`click("answer", "no")` cancels. Any change to that item cancels consent. This first
slice refuses populated containers and queued cursor items. While the last move may
still be refused, the question opens only once it has settled, up to a few
seconds later. A sent destruction remains a local prediction until received
inventory evidence arrives; scripts must not repeat it on an uncertain result.
Coin destruction has no script action.

`click("drop")` selects an eligible whole cursor item or stack with the plain
Inventory's **Drop cursor item** button. An installed skin's Inventory has no
such button, so there use `click("world", admission, x, y)` on open ground, with
the coordinates in the 3D view and clear of every window. The saved drop preference applies. The default
asks for confirmation, `/fastdrop on` submits without a question, and
`/fastdrop never` refuses drops. `/fastdrop off` restores the question.
A bag drops with everything in it. A no-drop item, or a bag that holds one,
stays on the cursor and says so in chat.
Mac-era providers do not offer ground dropping.

Check `cursor_queued` in `report()` before `click("drop")`. If the count is
positive, more items are waiting behind the visible cursor item. The click
says so in chat without opening a question or sending a drop, even with
`/fastdrop on`. Resolve the cursor queue first, then check that the intended
item is on the cursor and `cursor_queued` is zero before trying again.

When asked, `click("answer", "yes")` requests that exact submission once.
`click("answer", "no")`, Escape or the 20-second timeout cancels without
submitting it. Closing Inventory cancels a question started by this button.
Changes to inventory, carried coins or admission also cancel the selection.

The cursor attachment hides while the queued request awaits the worker result.
A definite refusal before submission restores the unsent cursor presentation.
After successful submission, local removal releases the cursor action hold.
Ordinary inventory use can continue without re-entering the zone. This is a
local projection, separate from received inventory confirmation or a ground object
appearing. Incoming inventory records can correct the projected placement;
a complete snapshot supplies a fresh baseline. Movement and fall weight may
retain the submitted item's mass until matching received records or a complete
snapshot replace that bound. An uncertain submission keeps the local removal
and withdraws inventory readiness, without automatic restoration or retry.
Do not retry an uncertain result.

The map's controls are targets too (see [Map controls](targets.md#map-controls)). Watches and landmarks are saved per character, and the map's presentation beside the window placements, so a script's clicks on them change saved settings, as a person's do. The script does not put them back.

Key names are case-insensitive. Combine them with `+`, such as `alt+1`. Supported names include letters, digits, `f1` to `f12`, `space`, `escape`, `enter`, `backspace`, `delete`, `tab`, `slash`, `up`, `down`, `left`, `right`, `shift`, `ctrl`, `alt`, `numlock`, `insert`, `home`, `end`, `pageup`, `pagedown`, `numpad0` to `numpad9`, `numpad_add`, `numpad_subtract`, `numpad_multiply`, `numpad_divide`, `numpad_decimal` and `numpad_enter`.

## Camera and movement

- `camera(heading, pitch[, distance])`: position the camera; pitch is -89 (straight down) to 89 (straight up) degrees in the chase view. Use `camera("player", offset, pitch[, distance])` for an offset from the player's heading.
- `face()`: turn the camera toward the target immediately; this helper does not turn the character.
- `face(heading)`: turn the character to an absolute heading through the normal keyboard turn and ramp, waiting up to 5 seconds for the admitted movement state to reach it.
  The turn keys' rate is at most 240 heading units a second after a short ramp, with the existing lower caps for affected races. The helper takes the shorter arc, so a half turn takes over a second. An autorunning character keeps running along the arc meanwhile. `look("world", x, 0, milliseconds)` keeps the ordinary mouse-look policy.
- A run that fails takes the autorun latch off with the keys it held, so the character stops, even when the player latched autorun themselves before or during the run. A run the player stops, or one that completes, leaves autorun as it is.
- `move(command, milliseconds)`: hold `forward`, `back`, `camera_forward`,
  `camera_back`, `strafe_left`, `strafe_right`, `turn_left` or `turn_right`,
  independent of key bindings. In mapped water on Titanium, strokes follow
  the character's look pitch, not the camera's: hold the Look Up or Look Down
  key (`PageUp`, `PageDown`, such as `hold("PageUp", 500)`) to tilt it, and
  Center View in first person levels it. Holding `space` strokes up. The `camera` command's
  pitch moves only the camera.
- `approach(range, milliseconds)`: approach the current target.
- `approach("object", kind, range, milliseconds)`: approach a tradeskill container type.
- `keep_away(range, milliseconds)`: back away from the current target, turning
  to face it, until it is at least the range away (flat, as `approach`
  measures). The step ends at the range, when the target is gone, or when the
  time runs out. Backing up moves at the slower backward pace, about 11 units a
  second for a running character, so 60 units from melee range takes about six
  seconds; it does not search for a route: check what is behind first.
- `walk(range, milliseconds)`: follow a searched path toward the target.
- `walk("object", kind, range, milliseconds)`: path toward a tradeskill container type.
- `walk_to(x, y, z, range, milliseconds)`: path to EQ coordinates at the requested floor (feet), without selecting a target. A coordinate with no floor at the requested height refuses before travel; known swimming destinations remain eligible. If the grid gets across a gap in the navigation mesh, the planner can use the mesh again to finish the walk, including a climb up a ladder. A partial route or timeout fails unless the place is reached.
- `walk_to(x, y, range, milliseconds)` follows connected floors uphill or downhill to the requested EQ X/Y. When several connected floors overlap there, it selects the one closest to the player's starting elevation. To select a particular level, use the five-argument form with its floor Z. A floor the zone's teleporter pads or lifts lead to is taken when no connected one is there. The four-argument form requires a mesh. With neither, a player who swims goes to the nearest floor there, or to the top of the water; it refuses a destination that has none of these. Where nobody can stand, such as inside a tree's trunk, it goes to the nearest place that does within the range given, and ends within the range all the same. Where that place is further off, the walk is refused and the script's log says how far it is.
- Every routed walk but a chase swims where no dry way leads to its goal, or to the place nearest a goal nobody gets to. It keeps the head out of the water where it can, and goes under only as far as six tenths of a full breath lasts in one go. The camera stays yours while it swims. It comes ashore where the bottom rises to a bank, or hops out onto a dock or a pool's rim up to 4 units over the water; a higher one it only goes in by.
- Every routed walk but a chase takes a running jump over a gap where nothing else leads on, water, doors, pads and lifts included. It jumps only what the player's own jump carries them over at their speed, so one who is slowed or overloaded may be refused where another gets across. A miss may cost up to a tenth of the player's present health, and there has to be a way out of the gap on foot. `with_drops(True)` lets it jump over any gap, however deep. It never jumps over lava.
- Every routed walk ducks through passages too low to stand in and stands up beyond them, whatever **Auto Duck** says. It takes a way with room to stand where one is about as short.
- `right_click("map_spot", x, y)` starts the walk your own right-click on the map does, and waits for it. See [Map controls](targets.md#map-controls).
- `cross_zone("shortname", milliseconds)` releases held script input and waits for a fresh admission to the named zone on the same connection. To let the script approach a zone line first, use `cross_zone("shortname", source_reference, range, milliseconds)`. This runs the ordinary source exit walk. When transfer starts, it discards that walk. A different destination, reconnect or timeout stops the script. Only subsequent statements can act after the destination loads.
- `abort_if("hp_below", percent)`, `abort_if("height_rise", distance)`, `abort_if("disconnect")` and `abort_if("popup")` arm continuing guards during a run in the world. They observe the player's reported HP, a short upward change in EQ Z, session loss and visible server popup respectively. A triggered guard releases script input and fails the run.
- The HP guard arms after an explicit own-health observation. On a zone crossing it remains armed and waits for a health report from the destination admission.
- `height_rise` compares the observed player Z with the lowest finite Z observed in the preceding 500 ms on the same admission, starting when the guard is armed. It fires when the difference reaches the specified distance, including a rise spread over several movement reports. Gradual climbs age out of the window. Transfers discard the old samples and an explicit successful `cross_zone` starts a fresh window on arrival. A jump, a rapid climb, a rising lift or a teleporter pad can reach the threshold because the guard uses the player's position directly.
- `runbook_mark(runbook_id, "item_id")` records a script checkpoint against a defined item in the currently active Runbook. Marks are visible in the window and in exported `script_marks`; producer/manual checklist outcomes stay separately recorded. A stale ID, unknown item or full mark list fails the script.
- `walk_exit(reference, range, milliseconds)`: path to reachable floor inside an authored current-zone line with this reference number.
- `walk_exit("zone", zone_id, range, milliseconds)`: choose an authored current-zone line embedding this destination zone ID. The embedded arrival coordinates belong to the next zone and are never used as a current-zone goal. When a line spans several possible exits, `walk_exit` and `travel_to` use the navigation mesh to try cheaper walking routes first. Each candidate still has to pass the route checks. Missing or unreachable lines fail. The walk goes on into the line, whatever its range, and is done when the server takes the player on; if the server does not answer within 15 seconds there, it fails. Use `cross_zone` when the run should resume after a new admission.
- `travel_to("shortname", milliseconds)` walks to another zone, through as many zones as it takes, and `travel_to("shortname", x, y, z, range, milliseconds)` goes on to a place there as `walk_to` does. In each zone it walks to a line the server lists there as leading to the next one, and looks for the way again from where the player comes out. A crossing that can't be walked is left out and another way is taken, and so is one that comes out in another zone than expected twice. It stops when none is left, on a reconnect, on death or when the time runs out. The time may be up to three hours. As with a walk, the player can chat and use windows meanwhile, and only their own movement ends it. It takes the ways between zones from the lines the server listed in the zones visited before, which each world keeps in its own file, and from the labels of the installed maps, such as "to North Karana". It boards no boats and asks nobody for a teleport.
- `chase(range, milliseconds)`: follow the target until it dies, leaves or times out.
- `with_drops(True)` / `with_drops(False)`: allow or refuse known damaging
  descents for this run, and jumps over gaps of any depth. With `False` a walk
  steps down only as far as does no harm with what the player carries, about 30
  units for one who carries nothing and less with a load; where the ground slopes
  and a ledge turns out deeper than that, it looks for another way. A missed
  jump may still cost up to a tenth of the player's present health. The default
  is `False`, restored on stop or replacement. The choice applies to every
  leg of `travel_to`, including walks to zone lines and after a crossing.
  Unknown landings or damage still refuse, and normal collision and session
  checks still apply. Walk checks each route leg and next movement input; chase
  stays direct on safe ground and searches for a safe route when needed.

Walk, approach and chase guidance use the same keyboard turn owner. Forward
travel follows the facing reached during each turn. A grounded route keeps
its corner waypoint until reached or crossed, and waits for the body to face
the next leg before moving forward. Explicit
`camera(...)` and camera-only `face()` remain view controls. These script
helpers are client features, not claims of native slash-command equivalents.
- `give()`: queue an offer of the cursor item or coins to the current NPC or
  player target. The run stops at this line if the offer cannot be queued,
  including when the cursor is empty, the target is unsuitable, or an exchange
  is already pending or open. The script result carries the local refusal.
  The step completes when the local queue accepts the offer. The server's
  answer separately determines whether an exchange opens.
- `interact(admission, spawn, revision)` opens the service of the exact selected
  merchant, banker, guildmaster or corpse. Copy the `target_interaction` tuple from a fresh
  `report`. A stale target, a known reach or capability refusal, or another
  open or pending transaction stops the run. The bank opens locally. For
  merchants and corpses, check a subsequent economy report for the matching
  received shop or loot listing before using its controls.

When comparing a shortcut with a route around a bend, the planner measures both walks along the ground. It also checks short steps through thin walls, including steps off ledges.

Movement uses the client's ordinary movement and collision behavior. It is not a teleport. Zone entry loads or builds its cached navigation mesh in the background by default. A walk can wait up to five minutes for that build without spending its own time. Both forms of `walk_exit` include the search for a reachable zone line in the time you give the walk. A failed build stops the walk; a disabled mesh (`--no-navmesh`) or unsupported character size explicitly uses grid search. Reports include mesh phase, generation and coverage; a partial mesh is not reported ready. Zoning or a new admission cancels an active walk. A reachable destination and the session's movement grant are still required. Keep the camera attached when using movement scripts; free-camera mode consumes movement input for the camera.

Approach, walk and chase hold the camera-relative forward command, independent of key bindings. Object commands choose the nearest matching tradeskill container when they start. Missing targets, unreachable routes and timeouts stop the run. `wait_dead` only recognizes NPC corpses or a target leaving the zone; a player's death does not satisfy it while their corpse remains.

After walking through a server-driven pad, `wait_relocation(1500)` waits for
a received same-zone movement instruction. Each observation is consumed once.
It distinguishes this instruction from ordinary position samples, and
the report labels its source `same_zone_relocation`. The instruction does not
identify which server trigger produced it.

Walk stall logs use `waiting` for an outstanding Move or crossing. For a
Move, the worker's local result releases that wait. Server placement is
reported separately.

`wheel("preview", lines)` zooms the loaded character-select preview using
background input ownership and the normal preview wheel option and bounds.
It finds uncovered preview space and rechecks UI geometry before applying
the gesture. A highlight/list change, model still loading, or full UI cover
refuses the gesture. `wheel("world", lines)` still requires world space.

## Diagnostics and commands

Use `popup(admission, serial, "ok"|"yes"|"no"|"close")` for the matching server
dialog and `inspect_player(admission, spawn, target_revision)` to request
the selected player's equipment report. Use the values from `report([label])`.
`popup` clicks that button on the dialog, so the dialog must be showing and
nothing may cover the button. A dialog that has been replaced, or that never had
that button, stops the script.
A queued step records submission to the client queue. A later report
includes the inspection spawn and slot count when received.

`inspect_note(admission, "text")` changes the editable message on your own
open inspection. Close the report to save the change. The message accepts up
to 255 UTF-8 bytes. An empty string clears it.

The projectile line from `report([label])` includes the current admission, the
number of received flight records since the last world reset, the flights still
tracked, the number of scene spawns queued, and the scene instances from the
latest completed projectile update, normally the preceding frame. Missing assets or unsupported flight
types can produce a receipt without a model. Scene instances may be off-camera
or occluded. The counters are independent of damage and inventory.

- `report([label])` logs a state summary with an optional label. Its `option_levels` field includes slider settings, with `run_boost` in hundredths of ordinary running speed. For a selected target, `considered` shows the decoded received color and `display_con_color` shows the presentation color. The report includes `selected_target_level` and `own_level` when known. A `Script report windows` event follows with `report_windows`: whether the bug report and feedback windows are open, the bug report's category, its Dup, Crash, Flags and Target boxes (in that order), its place and target name as the labels show them, the words in each box, which box has the keyboard, and `question_up`, whether the bug report's question is waiting for an answer (answer it with `click("button", "confirmation", "Yes_Button")` or `No_Button`).
  `guild_state` is a read-only JSON snapshot of the known guild ID/name/rank
  and last-received member fields. `members: null` means no retained list;
  `members: []` means a received empty list. A member's `note: null` remains
  unknown after an add without a note field; `note: ""` is a received empty
  note. At most 80 rows are included, with the total in `member_count` and
  explicit `members_truncated`. Current admission/connection fields describe
  report context, without establishing when the list was received or refreshed.
  Opt-in debug logging also records actual `GuildUpdate` events as
  `Guild update received`. Use these events to distinguish a newly received
  full list from retained history.
  `chat_input` is a read-only JSON observation of local chat composition:
  `composing`, `composition_window` (main/detached or null), and
  `other_text_input_active`. Missing input state is null, not false. It never
  includes the draft or typed keys. See [observation limits](observations.md)
  for ownership, timing and settled breathing checks.
  `air_remaining` gives the local air reserve and capacity in ticks while
  Air Remaining is active.
  `breath_probe` reports the last sampled head medium, when resolved, and the
  local breath sample or its first unavailable input. The companion model
  fields give race, gender and raw size, and `breath_zone_scale` gives the
  received classic model scale flag.
  For buffs, `buff_slot_records` is the server's own slot list (the buffs
  held at zone entry and any slot it writes since), `modelled_slots` the
  slots the client estimates for landings, `effects_without_server_slot`
  the landings without a received slot record (including modelled ones),
  `unslotted_effects` the subset with no modelled slot either, and
  `held_spells` every spell the
  player holds, slotted or not, which is what speed and the other buff
  effects are read from. A buff held at zone entry shows in
  `buff_slot_records` and `held_spells`, not in `unslotted_effects`.
  The additive `buff_slot_durations` field is JSON: null before a received
  snapshot, otherwise an array of objects with `slot`, `spell_id`, signed
  `duration_ticks`, `duration_kind`, `observation_age_ms` and
  `estimated_remaining_ms`. Existing buff identity fields keep their format.
  `duration_ticks` is the unchanged value in the last received record; one tick
  is six seconds. `duration_kind` is `finite` for nonnegative ticks and
  `negative_special` for negative values, which have no finite estimate.
  The age measures time since the core applied the record, excluding unknown
  transport, queue and pre-admission staging delays. Reading a report does not
  renew that age; a newly received snapshot or applicable update does.
  `estimated_remaining_ms` subtracts that age from the finite tick duration,
  saturating at zero. It is a local elapsed estimate, can differ from the
  server's tick phase, and is never current authoritative remaining ticks.
  Missing age or estimate is null. Modelled and unslotted effects supply no
  received-duration evidence; spell metadata is not used by this report.
  Bind the records to the same report's current admission and connection state;
  retained records during a transfer or disconnection are not current evidence.
  `MovementPending` and `MovementUnconfirmed` defer the due liquid check
  until the worker returns a usable position. After 250 ms the air gauge
  is hidden while the result is outstanding. `Effects` means a relevant spell
  or worn input could not be evaluated from the available mechanics. An
  affecting instrument modifier or unsupported scaling formula can withhold
  the meter.
  `pet_ownership` reports the current pet and owner IDs, zone admission ID and
  pet identity revision as JSON. It is null when the session has no resolved
  pet identity.
  `cooldowns` gives, for each spell gem, the milliseconds until it can be cast
  again, with the shared recovery, linked timers and the hold after a press
  counted. It is empty for a gem that is empty or whose recovery isn't known.
  `waits` lists the kinds of request the server hasn't answered yet:
  `Waiting` while the session still waits, `Late` once it stopped waiting
  but the server may yet act on the request. An empty list means that none is
  open.
  The companion `Script economy report` event contains versioned JSON with
  the admission, merchant identity and catalog revision, up to 80 stock rows, the current
  selection and displayed single-unit quote, and up to 32 corpse rows.
  `merchant_opening_unconfirmed` identifies a locally queued shop opening
  still awaiting a matching answer. Wait for an answer or a new admission
  before attempting another scripted interaction. Check `loot.listed` for a
  received corpse listing.
  `busy` says whether a corpse, a shop, a purchase or sale, an exchange, a
  container, training or a moving item is still open or unsettled. While it
  is true, `/loot` does nothing and `interact` is refused; `interact` is also
  refused while a shop asked for has not answered or the bank window is open.
  `requests` lists
  what still waits for an answer, in the order asked: `asked` is `corpse`,
  `loot`, `shop`, `trade` or `purchase`, and `stage` is `queued`, `submitted`,
  `arriving` (an item the server granted that is not in the inventory yet) or
  `unanswered`. An unanswered trade may still have happened.
  Total row counts reveal truncation. The report also shows the coins offered
  on each side of an open exchange. Check the ordinary report's item and
  purse fields for delivery and final balances.
  The `Script movement report` logs a small `movement_state` object. Its
  `session_position` is the stored working position (including local proposals)
  before the next carrier displacement; `rendered_position` is the drawn avatar;
  `last_server_placement` is the last admission or received placement in
  the current admission. None of these identifies a server acknowledgement
  for a particular proposal. `settings` reports the requested, applied and
  usable movement policy, along with any pending request and last settlement.
  Its ages describe renderer observations. `camera_detached` reports whether
  the orbit camera is detached when the renderer can identify it.
  `controller_carrier_floor` records the controller's last carrier floor sweep,
  with its query feet, age, retained carrier and support result. That query uses
  carried feet for an idle rider or the resolved movement endpoint. A null
  observation means unavailable; an observation with null `support` means the
  actual sweep found no eligible carrier. The retained `carrier_support` is the
  accepted carrying basis. The legacy `carrier_floor` remains a separate narrow
  probe at stored session feet, labelled by `carrier_floor_basis`.
  `liquid_contact_at_session_position` is local
  geometry: `unknown`, `unmarked`, `wading`, `surface`, `submerged` or
  `lava`. `unmarked` means no liquid at the sampled points, and
  `submerged` is not a breath report.
  `mapped_liquid_at_session_origin` reports water or lava at the character
  origin. `mapped_liquid_surface_at_session_feet` reports a mapped liquid
  top at standing height in the feet's center column. Both fields use local
  geometry and are null when their query finds no mapped liquid.
  `local_geometry` shows the reported admission size when supplied, the loaded
  body's resolved size and feet offset, and whether collision is ready.
  `support_z_at_session_feet` is the EQ Z returned by the local movement
  support probe, or null when it finds no support or cannot run.
  `selected_target_los` is null when the ray cannot be evaluated. Otherwise it
  identifies the selected spawn and its incarnation revision and says whether
  solid client collision leaves the segment from the session origin to the
  spawn's reported origin clear. Server spell range, line of sight, and
  acceptance require separate evidence.
- `trace(milliseconds)`: log movement and frame timing for a bounded duration.
- `screenshot("filename.png")`: capture beside the script; the argument must be a filename.
- `sound("filename.wav")` or `sound("filename.mp3")` plays a named cue from the installed game assets. Use the basename with its extension.
- `inspect_link(admission, message, ordinal)` opens an item link using the
  `admission` and `(message, ordinal, label)` from the current `Script item
  links` report. Ordinals start at zero. The report lists up to 32 links
  from 16 recent received messages in the admission. The run stops if the
  link is unavailable or another inspection is pending. The `inspection`
  tuple gives the selected item ID and whether a received definition is
  available, including a definition already cached in the admission.
- `slash("command [arguments]")`: run any line the player could type, without its leading slash,
  exactly as the chat line runs it: the same abbreviations, handlers, paces and refusals,
  stamped with the script's admission. Chat words (`say`, `tell`, `ooc`, `shout`, `gsay`,
  `auction`), `reply`, `friend`, `ignore`, `quit` and `exit` work as typed. The line is at
  most 512 bytes counting the slash, as the chat line is, and takes no control characters.
  A social goes through the named `social` step instead. `petition`, `guidehelp`,
  `bugreport` (`bug`) and `feedback` run as typed, with the same lines and the Typed
  Reports setting: on Titanium they open their windows unless that setting is on (see
  `report` and `button bug-report ...` in [targets](targets.md)). A person on the staff
  reads each report.
  `slash("viewport 100 80 800 600")` changes the local world view, and
  `slash("viewport reset")` restores it. These use the typed local handler,
  leave the HUD full-window and send no server command. World gestures choose
  an uncovered point inside the resulting view.
  `slash("follow")` queues the ordinary local follow request for the targeted group
  member. Its deferred request keeps the script's expected admission and zone;
  a changed world withdraws it before movement handles it. Completion of the
  step does not establish movement. The ordinary standing, movement and group
  checks still apply, and a movement key ends following.
  `slash("cast 1")` through `slash("cast 8")` press an ordinary spell gem.
  `slash("loot")` opens the selected corpse; it does not choose a nearby corpse,
  take all items or close the current loot window. These share the typed slash
  handlers and retain the originating admission.
  `slash("ranged")` requests one shot or throw against the current target on Titanium.
  `slash("layonhands")` and `slash("harmtouch")` request the class ability against the
  settled selection. Select yourself before using Lay on Hands on yourself.
  `slash("discipline evasive")` and `slash("discipline defensive")` use the learned
  Warrior discipline on yourself, with the same reuse checks as its button.
  Watch the server's combat and inventory updates for the result.
  `slash("pet target")` selects your visible pet. Pet orders complete the script
  step when queued. Read subsequent server observations to check their effects.
  `slash("camp desktop")` uses the ordinary camp destination and current QoL exit choice.
  `slash("language")` says the language the active chat window speaks, `slash("language help")` lists the languages your character knows, and `slash("language N")` chooses the Nth of them for that window, as the typed `/language` does; other words get the same line as typed.
  `slash("guildinvite [Name] [o]")`, `slash("guildremove [Name]")`,
  `slash("guildmotd [text]")` and `slash("getguildmotd")` use the typed guild
  handlers. Omit a name to use the current target; `o` offers officer rank.
  An empty MOTD requests clearing it. Membership, rank and listed-member checks
  remain with the ordinary handlers and session. Queueing a step proves no
  invitation acceptance, roster change or MOTD update; check received evidence.
  `slash("stopsong")` queues the Bard's stop request on Titanium EQEmu.
  `slash("surname Name")` runs the typed `/surname`: its checks, then the same
  timed question, which the script answers with the confirmation window's Yes
  or No.
  `slash("quit")` and `slash("exit")` leave as typing them does, by the same route;
  `quit()` closes the client.
  `slash("emote")` and `slash("random")` reach everyone nearby, and run on any
  server, as the player's own would.
- `gm("line")`: any line a player could type after `#`, sent as that typed `#`
  line is, on any server and under the same chat pace as `chat`. The step
  checks only what the chat line itself takes: no control characters, the
  chat line's length counting the `#`, and no `#` of its own. The server
  decides what the line does, for a GM and for anyone else: on most servers a
  player who is not a GM gets the server's own refusal, or nothing. Sending
  the line proves nothing about its effect; check what the server answers or
  what changes.
  One local test helper remains: on a network-constrained local Titanium
  EQEmu session, `gm("depop")` with a current NPC selected removes that NPC's
  current incarnation through the zone worker, which rechecks the same
  admission and target revision before sending. Keep that NPC selected until
  its removal is observed. Anywhere else, and without a current NPC, it goes as
  the typed `#depop` line.
  What a `#` line prints can name characters, items and places; it shows in
  the chat and the run log as the player's own chat does.
- `chat("channel message")`: chat on any server, under the session's chat pace,
  with a character in the world.
  The session paces all chat (10 lines in any 5 seconds, 12 far-reaching ones
  in any minute): a line it holds fails the run at that `chat`, `gm` or
  `social` step's line, with the session's wait. `chat("say #line")` sends
  what typing `#line` in say does.
- `quit()`: close the client.

The typed parser and normal client capability checks decide which commands and controls are available. A valid action can still fail at runtime when its target, session or expected result is unavailable.

- `compose_link(admission, message, ordinal)` inserts a recent received item link
  using the IDs from the item-link report. It edits the normal draft without
  changing keyboard focus. Use the usual chat input to edit or send the
  draft. An expired, mismatched or unknown link stops the script.
- `compose_owned_link(admission, slot)` inserts a link for the displayed Titanium
  item at the given protocol slot. Use the current admission
  and slot from a report. The action edits the draft without changing focus
  or sending chat. A stale admission, empty slot or incomplete item metadata
  stops the script.

- Open the Socials tab with `click("actions", "socials")`. On its visible page,
  `click("button", "actions", "Social_1")` through `Social_12` press the
  corresponding social. `Social_Left` and `Social_Right` press the page arrows.
- `right_click("button", "actions", "Social_1")` opens the visible slot in the
  social editor. Click `SEW_NameInput` or `SEW_Line0Input` through
  `SEW_Line4Input` with `click("button", "social-edit", "SEW_NameInput")`
  and type into that field. Color buttons run from `SEW_TC0Button` through
  `SEW_TC19Button`. Use `SEW_Clear_Button` to clear the draft,
  `SEW_Accept_Button` to save, or `click("close_box", "social-edit")`
  to close and discard it.
- `social("set Name | /command | /pause 10,/command")`, `social("bind 1 Name")`,
  `social("play Name")` and `social("cancel")` use the same social controls as
  chat, on any server. `social("list")`, `social("show Name")` and
  `social("delete Name")` also use the ordinary editor. Use the named step
  for scripts. Synthetic chat submission and hotbar activation refuse socials.
  A step queues the control request. Keep the script running with a wait if
  the social has more lines to dispatch. Stop, failure, completion, pause,
  or loss of script input ownership cancels its unsent lines. The controller's
  single-step action applies a named social control once. A single-stepped play
  processes its first line and retires the rest. A manually started social
  has independent ownership. Use a later `report([label])`
  to observe the social
  runner's current admission, definition ID, progress and remaining delay.
  The report describes dispatch and scheduling, independently of server results.

## Optional login automation

These commands support scripts that deliberately start before world entry. They are separate from the usual workflow of editing and running scripts while playing.

- `login()`: use the configured environment credentials at the login screen. On Project 1999 the launch must name the login server ([login presets](../login.md#login-presets)).
- `wait_servers()`: wait for the world-server list.
- `server("name")`: choose a listed server by its full name.
- `wait_select()`: wait for character selection.
- `select(name)`: choose a character and enter the world.
- `create(name, race, class, gender, deity, start_zone, primary_stat)`: request character creation from selection where the server policy supports it, using numeric identifiers; the final stat receives the free stat points. `start_zone` is the city's Titanium choice number (1 Qeynos, 2 Halas, and so on); a generation that sends its own value for the same city, such as the Mac-era start-zone IDs, has it translated before sending. This command is not restricted to local servers by the script parser.
- `create_refused(name, race, class, gender, deity, start_zone, primary_stat)`: the same request where the server is expected to refuse it (a name already taken, for one); the step passes on the refusal and ends the script if the character is created.
- `delete(name, "confirm", name)`: request deletion of the exact listed character,
  repeating its spelling and case. It uses the ordinary named confirmation/sender
  and never chooses a character by row position. The step waits for an explicit
  absence observation in the current connection's refreshed list. A refusal,
  unconfirmed outcome, session change or bounded timeout stops the script before
  following actions, including `quit()`; it never retries or disconnects by itself.
  Ordinary Back / Disconnect remains available. Absence is not a server deletion
  acknowledgment or proof of database purge.
- `wait_online()`: wait for a zone admission and player before continuing.

## Recovery consent reports

On a server that offers resurrection or translocate, including P99 for
supported offers, wait for
`consent_presented` to match the current offer before using
`click("answer", "yes")` or `click("answer", "no")`. These actions use the ordinary
confirmation buttons. `resurrection_consent` reports the offer token and
milliseconds remaining. `translocate_consent` also reports the spell and
offered zone IDs. Each token includes the admission, kind and sequence.

`consent_closure` reports the last token and worker disposition. An
`AnswerSent` records the submitted Yes or No. An `Expired` records a local
deadline and submitted decline. An `Interrupted` records a lifecycle
boundary. `consent_refusal` identifies the last refused answer in the current
admission. Compare tokens when reading these fields after a replacement or
zone admission. Read the ordinary position, zone, admission and state reports
for server movement or recovery.

Sacrifice answers name the exact question from `report`'s `sacrifice_consent`:
`answer_sacrifice(admission, sequence, True)` chooses Yes and `False` chooses No.
Both IDs and the explicit boolean are required. A replaced question, even with
the same caster, cannot inherit an earlier answer; observe its new sequence.
The step clicks the confirmation dialog's button, so that question must be the
one it shows.
Queue acceptance records the choice, while the server decides the outcome.

## Character-deletion report

The `character_deletion` field in `Script report` and `Character deletion
observation` log events is JSON, version 1:

```json
{"version":1,"current_scope":{"connection_id":7,"selection_id":12},"update":{"request":{"scope":{"connection_id":7,"selection_id":11},"request_id":3,"name":"Disposable"},"progress":{"ObservedAbsent":{"scope":{"connection_id":7,"selection_id":12}}}}}
```

`current_scope` and `update` can be null. The request scope is the confirmed
original list. `progress` is the ordinary typed enum: `{"NotSent":"Reason"}`,
`{"Pending":null}` or `{"Pending":{"scope":{...},"presence":"Present"}}`,
`{"Unconfirmed":{"reason":"TimedOut","observation":null}}`
(with a scoped observation when available), or `{"ObservedAbsent":{"scope":{...}}}`.
Other unconfirmed reason labels are `ConnectionEnded` and `SendFailed`.
Local refusal labels are `Unsupported`, `StaleList`, `StaleConnection`, `NotListed`,
`Busy`, `Duplicate`, `NotAtSelection`, and `QueueUnavailable`.

Consumers must match the complete original request and require the observed scope
to equal `current_scope` on the same connection. An older absence remains a
historical snapshot. There is no deleted/success boolean, and prose is not a
machine contract. These reports may contain character identities; retain them as
private evidence.

## Character-lifecycle report

Opt-in `Script report` events add `character_lifecycle`, JSON version 1. It is a
bounded snapshot of existing model facts; it does not establish disposable
ownership or causal creation/deletion success. Reports and fixture identities
belong in private evidence.

| Field | Meaning |
| --- | --- |
| `complete`, `incomplete_reason`, `consumer_reliance`, `limits` | Completeness of this field; incomplete output forbids reliance. |
| `lifecycle` | Online-enabled, connected, ended, admission ID, has-player, in-world, dead and transfer-pending facts. The model does not retain active world scope or last Link; both are null. |
| `selection` | Separate selection-view scope/entering flag and full received `snapshot`: scope, all entries (slot, exact name, source level/zone ID), actual creation/deletion rules, policy capacity and free slots. |
| `creation_answer` | Last count/name/outcome, labeled `history_unscoped`; request ID and scope are null because the model provides no correlation. |
| `player` | Exact admitted name, spawn/admission IDs, level/race/gender/class and zone, labeled `current_admission` or `retained_admission`. |

Selection states are `selection_view`, `entering_view`, `cached_snapshot`,
`view_without_snapshot` and `absent`. View matching does not prove a currently
connected world socket. Nonterminal progress can retain an older list; terminal
loss/entry/camp clears it. Creation history can survive those resets and a new
world connection; restart clears it. Unknown source levels/zones stay null;
reported zero values stay zero. An absent creation offer has null capacity/free slots,
not zero capacity. Capacity comes only from the offered creation rules and is
not a promise of server acceptance. Empty admitted-zone text is unknown/null.

The field permits at most 16 entries, 63 ASCII bytes per nonempty name, 128 ASCII
zone bytes and 8,192 serialized JSON bytes. Control characters, ambiguous names
or slots, policy-capacity mismatch and exceeded bounds yield `complete:false`,
`consumer_reliance:"forbidden"`, a static reason and null data sections. No partial
list is labeled complete. Otherwise reliance still requires exclusive runner/log
binding and fresh-observation provenance; no account identity, transport generation
or creation-request correlation is invented from cached facts. The existing
`character_deletion` field and its observation-only contract remain separate.

### Raid controls (Titanium EQEmu)

Open the normal Raid window with `slash("raidwindow")`. Its existing invite,
accept/decline, lock, group and leader controls keep their usual script clicks.
Choose a member with `click("raid_row", "grouped", 1)` or the ungrouped list
before `click("raid", "addlooter")` or `click("raid", "removelooter")`.
On the already visible Notes page, `click("raid_row", "notes", 1)` presses its
first member row in current received roster order. It uses the ordinary pointer,
scrolls the real list when needed, and requests the normal target action;
`right_click("raid_row", "notes", 1)` selects the row without that target action.
No selector opens or switches a page, and unavailable rows refuse the step.
These positions are not member handles across roster changes.
`slash("addraidlooter")` and `slash("removeraidlooter")` use that same Raid-window
selection, as Titanium does; they do not use the world target or a name argument.

`slash("setloottype 1")`, `2` or `3` requests a native loot rule. Alternatively,
`click("raid", "options")` opens the installed Raid Options window;
`click("button", "raid-options", "RAIDOPTIONS_SetLootTypeCombo")` opens its
native dropdown, and `click("choice", 3)` selects its third rule. The dropdown
shows the queued selection; Current Loot Type and the early-looter list show
only received state. Some EQEmu servers do not send those updates.

`raid_motd(admission, "text")` fills the open Raid MOTD editor.
`raid_note(admission, "SelectedName", "text")` fills the selected member's
editor; the name and current admission must still match. These operations
change drafts. Send them with the actual buttons:
`click("button", "raid", "UpdateMOTDButton")` or
`click("button", "raid", "NoteUpdateButton")`.
MOTD is at most 1023 encoded bytes and notes at most 63; neither accepts NUL.
A roster replacement, changed selected member, closed window or lost leadership
invalidates an old editor. Received text remains separate from a queued update.
The local server may ignore empty clears or omit their updates.

The authored Dump button uses the same local writer as `slash("outputfile raid")`:
`click("button", "raid", "RAID_DumpButton")`. Its roster file includes received
member notes; unknown notes stay blank. Queued editor drafts are not exported.

Raid Options class colors use the normal color dialog. For example,
`click("button", "raid-options", "RAIDOPTIONS_ClassColor13")` opens the Warrior
swatch. Use its normal preset controls, such as
`click("button", "color-picker", "CPW_TC0Button")`, then
`click("button", "color-picker", "CPW_Accept_Button")` to save that class color.
Closing the dialog cancels the draft. The sixteen swatches keep the skin's
order; preferences are saved in this client's character profile and recolor
only the roster's class column. No original game configuration is written.

Raid changes and class editing require the session to offer raids. P99 raid
interaction stays held. Local roster exports do not send a game request.
This client does not infer server success from chat or queue acceptance.

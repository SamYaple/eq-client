# Quick start and examples

[Help home](README.md)
[Command reference](reference.md)
[Run controls](running.md)

## Skin controls

With a granted corpse open, `click("button", "loot", "BroadcastButton")` inserts the available item links at the active chat editor’s caret. Press Enter when you want to send the draft.

With Tracking open, a Ranger can click `click("button", "tracking", "TRW_FilterRedButton")` to toggle red NPCs. Open `TRW_TrackSortCombobox` the same way and use `click("choice", 2)` for distance order. The player-list menu uses `TRW_TrackPlayersCombobox`. In the Inventory window, `click("button", "inventory", "IW_AltAdvBtn")` toggles the AA window.

## Start while playing

Log in and enter the world normally. Open Scripts, stay on Editor, and enter this example. Choose Run to toggle inventory twice using its default key. A remapped key has its normal remapped behavior. Execution shows the action in progress; return to Editor when it finishes to change the script and run it again.

```eqscript
# Run in your current game session
# I uses your current key bindings
press("I")
wait(1000)
press("I")
```

You can enter a file path and Save to reuse the script, or Open an existing file. Neither action runs it. Editing externally works too: save in your external editor, then Reload in the workbench.

## Sit briefly, then stand

This acts on the character you are already playing. Durations are milliseconds. Pause waits for the current action to finish; Stop ends the script immediately. If you stop during the wait, stand up yourself or run the final action separately.

```eqscript
slash("sit")
wait(5000)
slash("stand")
```

## Capture your current view

Save the script first to give the screenshot an explicit destination folder. This captures your current character's view and writes a state summary to the client log. An unsaved document uses the client's working directory.

```eqscript
report("current character")
screenshot("current-view.png")
```

## Search the open spellbook

With the spellbook open, focus its Search field and type through the usual key
input. This example filters for `ward`, then restores the ordinary page.

```eqscript
click("button", "spellbook", "Spellbook_Search")
press("W")
press("A")
press("R")
press("D")
press("Enter")
wait(1000)
click("button", "spellbook", "Spellbook_SearchClear")
```

## Open a service or inspect a received link

Run `report("before action")` with the intended service selected or after the
item link arrives. Copy that report's current identities into a short next
run. For example, a `target_interaction` tuple of `(6, 42, 12)` supplies
`interact(6, 42, 12)`. A link reported under admission `6` with message `70`
and ordinal `0` supplies `inspect_link(6, 70, 0)`. Run another report after the
action to see any received result.

## A camera and key sequence

The camera heading uses EQ's 0 to 512 units. The next values are pitch in degrees and optional camera distance. Key chords use `+` with no spaces. This example does not move the character.

```eqscript
camera(128, -55, 50)
wait(500)
press("I")
wait(500)
press("I")
report("camera check complete")
```

## Spread a stack across a bag

Packs and bag cells are numbered from 1. This takes one gem at a time from the stack in bag 1's fifth cell and puts one in each empty cell of bag 2, checking each place first. Open Inventory and both bags before you run it; with an empty cursor, Ctrl+click takes one item off a stack, as it does for a person.

```eqscript
if is_bag(1) and is_bag(2) and bag_open(1) and bag_open(2) and cursor.count == 0:
    for i in range(bag_size(2)):
        if item_count(2, i + 1) == 0 and item_count(1, 5) > 0:
            click_with("ctrl", "bag", 1, 5)
            click("bag", 2, i + 1)
else:
    report("open both bags and empty the cursor first")
```

## Root, keep away and nuke

Gem 1 holds a root and gem 2 a nuke; target the NPC first. A target that still moves isn't rooted, so the loop casts the root, waits for the cast to finish and looks again. It gives up after five roots that didn't hold, such as on a target that wandered out of range. It backs off when the target is close, giving the slow backward walk six seconds to open 60 units, and nukes when gem 2 lights.

The target can die or leave between any two lines, so each reading is guarded with `known()` before it is compared. Backing up is slower than a running NPC and doesn't search for a route: root first, and look behind you.

```eqscript
tries: int = 0
moving: bool = False
near: bool = False
while known(target.kind) and target.kind == "npc" and tries < 5:
    moving = known(target.moving) and target.moving
    near = known(target.distance) and target.distance < 40
    if moving and gem1.ready:
        tries = tries + 1
        slash("cast 1")
        wait(500)
        while player.casting, limit=40:
            wait(250)
    elif near:
        keep_away(60, 6000)
    elif gem2.ready:
        slash("cast 2")
    else:
        wait(250)
if tries >= 5:
    report("the root did not hold")
```

The line a root prints when it lands on an NPC, such as `A decaying skeleton's feet adhere to the ground.`, doesn't always reach the caster's chat on local `EQEmu`, so the loop watches the target instead. To react to a line that may come, such as a spell wearing off, `forget_text()` before the cast and `wait_text("worn off", 8000)` after it; then `seen_text("worn off")` says whether the line came.

## Optional offline and startup use

For a bounded attached-camera check, enable Wheel Zoom. The generation's verified default Look Up key is Page Up
(also Numpad 9), and Center View is Home (also Numpad 5); check Keys if these
were remapped. Reports show `attached_camera_mode` and `camera_pitch`.

```eqscript
wheel("world", 64)
wait(100)
report("wheel inward")
look("world", 0, -80, 500)
wait(500)
report("look released")
press("Home")
wheel("world", -1)
wait(100)
report("wheel outward")
```

With Look Spring enabled, a held right look retains its pitch until release,
then levels. Disable it to check retained pitch, then restore the saved setting.
Debug logs named `Script held world look trace` sample the actual previous
camera frame while the gesture remains held. This sequence exercises the
semantic world-input path and leaves physical mouse behavior for an attended
check.

The same inventory and camera examples also work in an offline preview. That is useful for trying a script without connecting, but normal in-game use needs no special launch arguments.

The existing runner accepts `--script path/to/scenario.eqscript`. Add `--script-editor` to watch it execute in the client. `--script-follow` continues reading complete lines appended to that file; it is an append-only workflow, separate from editing and rerunning a whole document.

For a script started before entering the world, `wait_online()` can wait for admission before the next action. Login and character-selection commands are optional startup automation; leave them out when running from an already logged-in character.

## Local test servers

Only local test runs may use the `gm` fixture forms (spawn, depop, guild, stun, setlanguage, traindisc); other `gm` lines and `chat` run on any server. Launch an EQEmu or TAKP preset with `--online --local-test --script-editor` to use these commands from the workbench without a CLI script. The networking layer then refuses servers outside the local network. P99 and Quarm presets cannot use `--local-test`.

Login scripts read credentials from the existing environment configuration, so account names and passwords do not belong in script files or examples. The existing CLI local test harness remains supported.

# Controls, maps and chat

[Documentation index](README.md)

## Keyboard

Options → Keyboard is the authority for your current bindings. Click a primary
or alternate cell, then press the new key/chord. Escape cancels; Delete clears.
Assigning an already-used chord moves it to the chosen action. Bindings are
saved per character; `keys.txt` seeds characters without their own file.

Under the UI filter, each configurable quality-of-life setting has a **QoL:**
action with two empty binding cells. Assign either cell to toggle the setting
with a keypress. **QoL: Free Camera** changes the setting that allows detached
camera use. **Toggle Free Camera** enters or leaves that camera view.

Supported commands start from the installed generation's built-in key table.
Offline startup without a generation uses the same Titanium table as a fallback.
Saved assignments in this client's shared or character key file take precedence,
including an explicitly cleared action. Updating defaults does not reset those
files. Titanium's numeric `[KeyMaps]` movement and posture assignments apply
over the built-in table. A legacy entry takes priority over a numeric entry
for the same slot. Legacy clears apply, and other legacy entries and modified
bindings for held movement leave the slot empty with a diagnostic. Other
actions and generations use their built-in table. These are the built-in
defaults:

| Action | Titanium / offline fallback | Mac-era |
| --- | --- | --- |
| Forward/back | Up/Down or keypad 8/2 | Up/Down or keypad 8/2 |
| Turn | Left/Right or keypad 4/6 | Left/Right or keypad 4/6 |
| Strafe | Unbound | Unbound |
| Camera-relative movement | Unbound | Unbound |
| Walk/run toggle | Ctrl+R | Ctrl+R |
| Autorun | Num Lock | Num Lock |
| Attack | Q | A |
| Consider | C | C |
| Duck | D | D |
| Sit/stand toggle | Ctrl+S | Ctrl+S |
| Use what is at the centre of the view | U | U |
| Inventory / spellbook | I / Ctrl+B | I / Ctrl+B |
| Target self | F1 | F1 |
| Swap between yourself and your last target | Tab | Unbound |
| Target next | Unbound | Tab |
| Spell gems / hotbuttons | Alt+1…8 / 1…0 | Alt+1…8 / 1…0 |
| Map / Options | Backspace or M / Alt+O | Backspace or M (map fallback) / Alt+O |
| Quest Journal | Alt+Q | Unbound |
| Bandolier, where the server has one | B | Unbound |
| Detached free camera / up / down | Unbound | Unbound |
| Keyboard hotbar bind / clear | Unbound | Unbound |

Direct loot, trade, separate sit/stand and previous-target shortcuts start
unbound. Use the normal pointer interaction or assign a shortcut in Options.
Unverified camera-relative movement defaults also stay unbound; W/A/S/D and
Q/E are not supplied as substitute gameplay keys. F12 is the original client's
mouse-look key, not its walk/run key.

The Actions window's first page also switches pace with Walk or Run, including
while seated. The button names the pace it will select. Its Invite slot uses
the selected player when you can invite them. Follow replaces Invite while
an invitation is waiting and accepts that invitation. Disband leaves your
group or declines a waiting invitation. Typing `/follow` still moves behind the
targeted group member. As an extension to the original client, `/follow` also
follows a targeted living NPC on every server, without an option. It uses
the same movement, collision, stop-distance and manual-cancellation rules.

The original Titanium Find window uses routes supplied by a supporting
server. This client currently leaves the stock Find button unavailable.

EqMac's added map uses Titanium's Backspace/M defaults as a fallback, after
checking all read native assignments for conflicts. Unsupported native commands
still reserve their chords: Ctrl+M, F9, Page Up/Down and Ctrl+1…8 cannot become
defaults for unrelated extensions. Detached-camera controls and keyboard hotbar
editing remain assignable in Options, with no starting keys. An explicit saved
assignment can reuse a native chord.

A binding does not grant an unavailable server action. Text entry
guards prevent gameplay keys from firing while composing chat, searching the
map, editing a script or changing a binding. Scripts using `press` use these
same assignments; their semantic `move` command is independent of the key map.

Switching to another application changes nothing in the client except the keys
and mouse buttons you hold down, which are let go. A walk on a held key ends and
a window you are dragging stays where it is. Autorun, `/follow`, scripts, open
questions, text you are typing and a hotbar button you carry go on.

Type `/find <name>` to draw a route on your map to a visible character the
client already knows about in the current zone. If several characters share
a displayed name, use the full spawn name. You walk the route yourself.
Choose **End Find** on the map or Actions window, or type `/find off`, to clear it.

This local guide works on every server, including Project 1999, where local
zone geometry can supply a walkable route. It sends no packets and uses no
server Find window or destination list.

Titanium sessions can combine forward or backward movement with a sidestep
while grounded. A sidestep goes on while you turn, by key or by mouse, where the
original client drops it until the turn ends. With mouse-look active,
the turn keys supply the sidestep. Each component has its own speed budget.
Collision that exceeds either component's budget and movement at jump or
fall transitions use the ordinary single-mode path.

Right-clicking a visible character uses its supported interaction, such as
looting a corpse or opening an in-reach merchant, bank or trainer. Other
characters, and NPCs beyond the generation's known interaction reach, are
considered through the normal session command. This keeps the current target.
The server still checks each requested action; an unread interaction radius
is left to its existing checks.

On Titanium, a right-click on another player then also inspects them, as the
original does (reads R49-16 and R49-16e, checklist 6.644). This happens when
[Inspect Others](settings.md#inspect-others) is on and nothing is on your
cursor. A player 20 or more away is not inspected; the original's line names
them instead. Right-clicking yourself inspects you, with no consider. The
Mac-era and RoF2 programs are unread there, so on them a right-click only
considers, as before.

Double-click a visible door with the left button to use it within reach.
Two clicks must land on the same door. The double-click itself, its 500 ms
window and its 4-pixel slop are inferred (recording checklist 6.385).

The Use key casts the program's ray through the centre of the 3D view (read
R49-19): it targets the first character there, and uses an NPC as a right
click does; with no character there, it clicks a door on that ray at the
point it meets it; otherwise it does nothing. It never reaches an item on
the ground or a world container, which open by their own click. The quality-of-life
setting Use Picks Nearest, off by default, keeps the older rule instead: the
nearest door or object within reach, wherever you face. EQMac keeps the
nearest rule until its key is read.

### Keep moving while you type

Opening the chat line while you hold a movement key keeps you going that way
after you let go, as in the original client. It works for forward, back, the
turn keys and the camera-relative moves, and however the line opens: Enter, `/`,
Shift+Up, Shift+Down, a reply, a tell or a click on it. Closing the line changes
nothing. To stop, press forward or back; for a turn, press a turn key. The
autorun key, sitting, ducking and anything else that ends autorun end it too.

The strafe keys do not carry on, but a turn key that strafes while you hold the
right mouse button does.

## Pets

On Project 1999 and Titanium EQEmu, `/consider` requests an assessment of your
selected target. With no target it shows the installed client's Consider prompt.
A selected target's assessment appears when the server replies.

On Project 1999 and Titanium EQEmu, `/pet target` selects your visible pet
through ordinary targeting. Select an opponent before using `/pet attack`.
The Pet Info window and `/pet` also offer back off, follow, guard, sit,
stand, taunt and get lost. Use `/pet health` for a health report or
`/pet leader` to ask who owns the selected pet. Project 1999 sessions
refuse hold, feign, spellhold and focus.

Pet Info follows ownership reports for summoned and charmed pets. Its
health, posture and buffs come from server updates. Its key (Alt+F1 by
default) and its selector button show and close it with or without a pet, as
the official client's do (Titanium eqgame.exe 0x4619cd, command 0xa8). While
Options → Pet Window Popup is on, gaining a pet shows it and losing the pet
closes it (0x5422b5); with the option off it only follows the player.

## Camera and windows

The **EQ menu** at the bottom right opens and hides windows, laid out like the
original's. Rows with an arrow open a submenu when you point at or click them:
Navigation, Players, Actions, Character, and Tools, which holds the windows only
this client has, such as Scripts. A tick marks each window currently shown. A
row's tooltip gives its assigned shortcut. **Camp & Quit** does what
`/camp desktop` does. Choose an entry, click outside, or press Escape to close
the menu. Escape closes this menu before another window. The button shows once
you are in a world, not on the login or character screens.

The menu's frame and pictures come from your installed skin, or from the default
skin where yours names none. So does the EQ button's picture; a text button is
used if neither has one. The button is semi-transparent and stays behind movable
windows, so a window dragged over it receives the pointer instead. Its popup
opens above the windows.

While Stay in Melee Range has locked a target, hold the right mouse button to
rotate the camera independently. The character keeps facing the target. The
[settings guide](settings.md) lists the inputs that release the lock. The right
button turns only the camera while your character
[walks by itself](#walking-from-the-map), too.

Outside these two, in an attached Titanium or RoF2 session, pressing the right button over the
world faces the character along the camera's existing horizontal sightline,
even without a drag; dragging then turns both together. The view keeps its
pitch, and the completed turn uses the ordinary movement sample opportunity.
This acquisition rule is inferred [I], following the requested control behavior.
EqMac keeps its existing rate-based turning. Offline, right-drag rotates the
orbit without changing the character's heading. The wheel zooms along the
current sightline unless a UI surface owns the wheel.
Zooming close enters first person and hides the local body and gear. Zooming out
returns to the chase view. Death, zone/session changes and character previews
restore third person. The chase camera can look almost straight up or down
(89°; the limit and the first-person snap and return distances are inferred,
recording checklist 6.386). It pulls in when terrain, roofs or walls obstruct the view and returns to the
chosen zoom as the way clears. `--camera orthographic` selects the
isometric-style projection with its own zoom range.

Assign **Toggle Free Camera** in Options to detach the camera; press the assigned
key again to return to the character's current position. Movement keys fly
through the loaded scene, turn keys/right-drag change direction, and Jump raises
the camera. Free Camera Up/Down accept separate user assignments. The view
shows a return-key hint. Detaching stops character input, autorun and queued
movement/jump requests; character gravity and server updates still run. Zone or
session changes restore the attached view. Detaching does not turn camera
coordinates into character movement packets.

`/viewport x y width height` sets the 3D view in physical window pixels.
Widths and heights are capped to the window first, then the origin is moved
inside it. The HUD, windows and cursor keep the full window; world labels,
outlines and scripted world gestures follow the view. `/viewport reset`
restores the whole world view. Bare `/viewport` or invalid input reports the
current `x=... y=... w=... h=...` and usage; successful changes are silent.
Choices are saved per character and resolution in this client's settings.
A zero width or height hides the world while leaving the HUD usable.

Drag a framed window's titlebar to move it; use its minimize/restore button when
present. Passive panels move by dragging their surface. Layouts are constrained
to the full window and saved per character. A newly opened window uses saved
positions, compatible installed-client positions, or its default layout.
Chat, Options, Bazaar search and the long Effects window resize from their
edges and corners where the installed skin explicitly enables `Style_Sizable`.
Their frames, contents and scrollbars follow the size while keeping the existing
controls. The outer six pixels of such a window belong to the resize, even where
a scrollbar or another control reaches the edge; the title bar's buttons keep
their presses. A plain interior drag still moves the window. Minimized or locked
frames do not resize. Inventory and spellbook retain their fixed authored sizes.

Resizing Options is the labelled departure `options-resizes`: Titanium's Options window has one fixed size.
Options and Bazaar search can't be made smaller than the skin made them, so no
control is cut off. That least size is this client's own choice. Chat wraps its
lines and Effects restacks its buffs, so those two go down to 160 by 100 logical
pixels, which is this client's usability policy; native numeric sizing limits
have not been established. No numeric maximum is imposed. Oversized frames retain the existing viewport reachability behavior.
The Scripts window has a Close button instead of minimize/restore. Closing it
preserves the document and any running script; use Stop to end execution.

## Spellbook search

Click **Search spells** to type, or paste with **Ctrl+V**. **Enter** and
**Escape** leave the results on screen and return keyboard control.
Search takes over keys already held when the field gains focus. Release them
and press them again after leaving the field to use them for gameplay.
**Delete** while typing or **Clear** restores the normal book. Use the
book's page controls to browse more results.

## Choose packs for this installation

Scroll down in **Options → General** to **Map and graphics packs**.
Choose **Maps** or **Graphics**, then use **Previous** and **Next** to
browse packs. **Active** shows the priority for this run. **Draft** shows
the proposed order, with enabled packs first. Use **Enable** to give a
pack the highest priority, **Lower** or **Higher** to move it, **Disable**
to remove it from the order, or **Clear** to disable the whole group.
Higher numbers take priority where packs overlap.

With **Graphics** selected and a zone loaded, **Apply** tries the draft
for this run. You can apply the same order again after updating a pack,
or use **Clear** then **Apply** to return to installed models and textures. Keep
playing while the files load. If the scene changes or a read fails, check
the status and the **Active** column before trying again. Equipment may
take longer to update than the zone.

**Save** keeps the displayed group's choices for the next start. Applying
a graphics draft does not save it. Map changes take effect on restart.
**Revert** restores that group's saved order. **Rescan** checks for new
folders without changing your draft. Installing a pack never enables it.
Missing packs and duplicate entries stay in the saved list but are skipped
at startup. Restore the missing folders or disable the affected rows before
saving. None of these controls changes installed files or your map edits.

Command-line selections override the saved order for that group for one
run. You can still edit the saved order while an override is active.

## Graphics packs

Use `--graphics-pack ID` once per graphics pack, for example
`--graphics-pack Landscape --graphics-pack Armor`. Each ID must match a
folder in `graphics/packs/`. For the same archive and texture path, the last
matching pack wins. Missing textures use the installed image. An explicit missing or
duplicate command-line selection stops startup. If a selected replacement cannot be read,
the client warns and retries the affected asset using installed textures.
A texture over 16,384 pixels a side, or 512 MiB as a file or once decoded, counts as one
that cannot be read.
A pack can also supply character and equipment models. Place complete
S3D archives such as `global_chr.s3d` or `gequip.s3d` directly in
`graphics/packs/ID/`, using the same filenames as in the game directory.
The client looks in the usual zone and global character archives in their
normal order. Within each archive, it tries the highest-priority pack
first. If a model is missing, it looks in lower-priority packs and then
the installation. Each model uses its own archive's materials and images.
To override just the images, put a texture-only pack above the model pack.

**Apply** reloads the models and their animation sources. This also works
for the supporting S3D files used by Luclin characters. A new model in a
pack only appears where the client already requests that model. Packs
can change zone textures, but zone geometry, transitions and collision
still come from the installation. UI skins and map packs have separate
controls.

Packs layer over the files currently installed, including texture changes
you made for the original game. Clear and save the graphics order
and omit the flags to use those files alone.
You can keep custom textures without repairing them. Close the client
before switching the original game's files in the launcher.

## Map

**Backspace** or **M** opens the map on every server, including P99 and Quarm,
unless changed in saved bindings. EqMac uses these as a Titanium-aligned fallback.
It uses the
installed map window when usable and a movable, minimizable fallback otherwise.
Local map files add lines and labels; entity positions work without them.

To override the saved map order, start the client with one `--map-pack ID` per
folder, for example `--map-pack Atlas --map-pack Trails`. Use the exact
directory names from `maps/packs/`. Each folder can contain `gfaydark.txt`,
`gfaydark_1.txt`, `gfaydark_10.txt` and other numbered zone files. Missing
numbers are fine. A missing or duplicate pack named on the command line
stops startup.

The client draws packs in the selected order and layers in numeric order.
Later lines paint over earlier ones. Clicking overlapping labels still picks
the first visible label. The three layer switches affect the matching
numbers across all packs. Base files and higher layers ignore those switches.

Open **Packs + Tracked** to hide or show an entire pack in the current zone.
The change affects lines, labels and picking, including the base file and
layers above three. Your own labels keep their layer settings. Loading a
zone again restores all selected packs.

If none of the selected packs supplies a zone, the client reads that zone
from `maps/`. Ambiguous aliases like `_04` and `_4` in the same folder
prevent loading that zone's map in pack mode.

In pack mode the installed and fallback files are read-only. Add your own
labels on layers 1–3. The client saves them under `maps/player/` and loads
them after the installed layers, even if you switch packs next time.
Omit all pack flags to use conventional map loading and saving again.

Drag a map edge or corner to resize it. The border takes the drag before map
panning, while the interior keeps its usual pan, zoom and marker controls.
The plain fallback and installed map skins remember their
size with the character's window placements. Lock prevents movement and resizing.
The map's minimum is 400 by 340 logical pixels to leave room for its controls.
The initial view covers a 1,200-unit neighborhood around your character, so a
distant invisible server helper cannot squeeze the playable area into a corner.
**Nearby** recenters that view. **Fit all** deliberately includes every reported
position and all local map geometry, including outliers.

The map shows all server-reported entities with known positions, independently
of 3D render distance. Purple arrows are players and point in their facing
direction, including while stopped. NPCs are circles with level-relative con
colors, with received consider results preferred over estimates. Corpses and
unknown entities
are gray. Small gold squares show ground items within 240
units of your reported position; hover to see
their model and position. World fixtures such as forges are excluded, and map
item markers do not pick up or target anything.
Your larger arrow follows the displayed character and its facing and appears
above other markers and map labels. A short black line with a colored tip shows
the direction you or an NPC are moving. It disappears when movement stops or
the report goes stale. Remote positions remain the last ones reported by the
server.

Hover for details or click to pin an inspector; repeated clicks cycle overlapping
markers. Search matches part of a displayed name. **Track** saves an exact name;
**Track name** saves the search text even when no such entity is present. Watches
are per character and world. A newly reported match adds a System message, map
banner and background attention request even with the map closed. Initial zone
list matches also count as spotted; they cannot be distinguished from new spawns.

**Outline tracked: On** outlines the matching character models in amber in the main view,
including through walls. Seeing models through scenery departs from the
official client, so the setting starts off and works only where the server
type lists gameplay departures. It follows the saved watch list independently
of map search. **Options > QoL > Map > Outline tracked names** changes the same
per-character setting. **Outline tracked: Off** hides the outlines. Scene
distance, model availability, and ordinary targeting checks still apply.

Open **Landmarks** to save a named location. Enter a name to save your current
position, or enter `Name | X Y Z` to supply coordinates in world units.
`/loc` displays Y first, so swap its first two numbers when entering them.
**Save landmark** updates an existing landmark with the same name. Select
a saved row to center the map and read the horizontal range and bearing from
your character. **Remove selected** deletes that landmark. Landmarks are
stored by world, character, and zone, and appear as teal diamonds on the map.
The map refuses to load or replace landmark files found above 64 KiB.

Hover, pin, search and track are local. Only **Target** asks to change the gameplay
target, through the same visibility, range and capability checks as scene
targeting. It does not attack, cast or move. **Unpin** closes the inspector without
clearing the gameplay target. Drag the map to pan; the wheel zooms around the
pointer without changing the game camera. Toolbar pan/zoom buttons also work.
Dragging a marker pans rather than selecting it.

**Skin / Plain** switches to a dark overlay without the parchment artwork, with
lighter lines and labels for contrast over the world.
**BG − / +** adjusts background opacity, including a fully transparent background;
map lines, text and markers remain readable. **Lock** prevents moving the window
by its frame; it does not disable map panning, zooming or controls. Use **Unlock**
to reposition it. Appearance and lock settings persist per character and world,
alongside the existing saved window placement. Search supports **Ctrl+V** paste;
**Delete** clears it and **Enter** finishes editing.
The map cannot reveal entities the server has not sent. An old false
`map_where_off` setting no longer disables this local feature.

### Walking from the map

Turn on **Options > QoL > Dangerous > Walk From the Map** first. It starts off
for every character, and it works on every server type that lists gameplay
departures. Then **right-click** a spot on the map, or a character's marker, and
your character walks there. **Walk** beside **Target** goes to the pinned
character, and **Walk to selected** in **Landmarks** goes to the selected one.

The walk takes the same way a script's `walk_to` does: around walls, through
doors, and by lifts and teleporter pads. Where no dry way leads there your
character swims, no longer under water than their breath lasts. The map draws it as a yellow line. A
right-click on a place with several floors picks one you can walk to, nearest
your own height. On a spot where nobody can stand, such as a tree or a wall, the
walk ends at the nearest place beside it, up to 20 units away. A character is walked up to where they stood as the walk
began; it does not follow them.

**Travel to...** on the map's toolbar walks to another zone. It lists the zones
your character can walk to from here, and typing part of a name also finds the
others you have installed. Select one to see which zones the way goes through, then click
**Walk there**. You stop just inside the zone, at whichever entrance the way
came through; from there, right-click the map to walk on to an exact spot. If no
way is known, the panel says so before you set out. The client knows a way from the
exits the server listed in zones you visited before, and from the labels of your
installed maps, such as "to North Karana". A label counts only if the other zone's
map does not contradict it, and one that notes a boat, a translocator or something to
click does not count. It boards no boats and uses no other
player's teleport. Should a zone line on the way turn out to be out of reach, your
character looks for another way, and chat says so if there is none.

Any movement key or **Stop Walking** on the map ends the walk, even between
zones. Chat says "You stop walking." Leaving the zone ends a walk within one
zone. A trip to another zone continues with a fresh route when you arrive.
Chat, windows, the camera and switching to another application don't stop the
walk. Hold the right mouse button to look around you as you walk;
let go and the view comes back behind you. Both mouse buttons together run your
character along the view, so they end the walk too. Chat says when you arrive, or why you stopped. You must be
standing to begin, and a running script must end first. A script can walk from
the map too; see [Map controls](scripts/targets.md#map-controls). Nothing fights, casts
or avoids enemies for you.

Your character turns at the pace of the turn keys on the way. If something is
chasing you, turn on **Options > QoL > Dangerous > Efficient Pathing**: the walk
then faces each new direction at once and doesn't stop at corners. You can turn
it on or off in the middle of a walk, or give it a key.

## Chat and links

Chat has All/channel tabs, unread counts and independent scrolling, retaining up
to 200 messages per channel group. Drag a tab to reorder it, drop it on the game
view to open a separate chat window, or drop it on another tab strip to dock it;
see [detachable chat tabs](chat-tabs.md). Scroll within chat to read history; **Latest**
resumes following. Installed string tables format game messages, and installed
color settings apply where their message types are known.

Enter or the input line starts composition. Enter/Send submits; plain text uses
the selected channel. `/say`, `/tell`, `/auction`, `/ooc`, `/guild`, `/group`,
`/shout` and `/raid` select channels explicitly, subject to server support.
Closing composition does not send its unfinished text.

`/ex`, `/exi`, and `/exit` disconnect immediately and close the client.
`/q`, `/qu`, `/qui`, and `/quit` disconnect immediately and return to the
login screen (or close an offline preview). These commands take no arguments
and skip the camp and logout sequence. That the official client's aliases
leave at once, and what they send first, is inferred (recording checklist
6.384). Use `/camp` to camp to character
select or `/camp desktop` to camp and then close the client.

Item links stay purple and retain their structured payload. Clicking one requests
item details where item inspection is offered; received definitions are cached
for the session and shown read-only. Inspection does not equip/use an item.

Explicit `http://` and `https://` URLs appear underlined and open the default
system browser on release over the pressed link. Bare domains and other schemes
stay plain text. Browser startup runs outside rendering; a launch failure appears
in System chat. Item links keep their own inspection behavior.

## Inventory mouse controls

Tap and release the right mouse button over the same slot to open a bag, read a book or use a worn or top-level carried item. Hold it over the item for more than 750 ms to show its details. Release over the slot to close the display. Shift, Ctrl and Alt suppress item use. Ctrl+right-tap is the client shortcut for inserting an owned item link into chat.

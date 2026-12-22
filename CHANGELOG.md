# Changelog

For a user-facing change, add a [Reno note](releasenotes/README.md) to your
pull request. See [pending notes](releasenotes/notes/) for changes awaiting
the next changelog update.

## Unreleased

## 0.1.1

### Maps and textures

- Select multiple map packs with repeated `--map-pack` options. The client reads overlapping layers and gaps in layer numbering, and still loads the conventional maps folder.
- Show or hide individual packs in Packs + Tracked. Personal labels stay separate. Scripts can click a pack’s visibility switch by its exact ID.
- Use repeated `--graphics-pack` options to layer classic textures over the files already installed, including custom replacements. Later packs take priority. Restart the client to change the selection.
- If an equipment archive fails to open, the client falls back to the installed textures for that archive and keeps the other replacements.
- Equipped, dropped and flying items use the same texture selection while keeping their meshes and placement. A zero RGB armor tint preserves the original texture.
- Equipment without particle effects, including the Simple Leather Whip, can now appear in a character’s hands.
- Preview classic faces and compare graphics packs offline with `--demo-character-creation [FACE]`. The demo opens on Appearance with the selected face visible.

### Gameplay and scripting

- Keep the inventory available when an item has a negative recast group.
- Keep mouse, follow and keyboard turns in range when crossing north.
- Restored windows keep their order when a panel loads late. A scripted click brings the control’s window forward.
- When script control is enabled, the client exits with an error if it cannot confirm the final status write within one second.

### Downloads

- Windows file properties now show the client version. The release workflow checks both the file and product versions before preparing the draft.
- The Linux x86-64 AppImage is experimental and unsupported. The workflow tests the same package on four distributions.
- Version tags start the release checks. Drafts include checksums, build provenance and machine-readable sizes and hashes for downloads and installed executables.

## 0.1.0

- Keep turns toward north within the accepted heading range when rounding would otherwise produce a full turn.
- Require the full Windows and Linux CI suite before building Windows release candidates from reviewed main with source identifiers, checksums and GitHub provenance.
- Make script control tests process in-memory requests in one frame even when other tests occupy the worker pool.
Scripts can open the map toolbar, set layer visibility, choose the active layer and click a visible label by name.
The map now displays extra numbered layers such as _4 and _10 even across gaps, while keeping those files read-only.
- `--demo-weather` takes an optional kind, `light-rain`, `heavy-rain` or
  `snow`, and holds it for the whole run; with no kind it still runs the
  rain, snow and clearing sequence. `eq-visual-check` scenes name their
  weather the same way, and a scene that names none has no weather.
New profiles start with target click help and general channels enabled, sound realism at 5%, and sound and music volume at 50% unless settings override them.
Scripted window drags now use the pointer and respect window locks and covered controls.
- Place skinned minimize and close buttons at opposite ends of the centered title and keep the running-script hint on Scripts alone.
A late Hide success message no longer causes a second cancellation notice when you move again.
- The Effects window now resizes when the skin allows it and fits buff icons into columns as you drag.
On Project 1999, anonymity and roleplay requests now leave chat to the server response.
Targeting yourself shows the same negative-HP reserve bar as the player window.
A warning now shows how long the current zone connection has gone without incoming data and clears when traffic resumes.
Titanium shows when you begin hiding and when movement cancels Hide, with the usual exception for sneaking Rogues.
Chasing NPCs in Titanium now show their run animation even when the last movement update reports little or no horizontal speed.
- Actions button labels can recover their contrast when the window is rebuilt after the artwork becomes readable.
- Scripts now click the Decline button in the Group window when declining an invitation.
- Scripts can focus Alarm and Notes fields by their skin IDs and type into them.
- Scripts can drag an exposed window edge or corner with `resize` and check that the size changed on release.
- The FPS meter now stays behind windows, including the Player title bar, Effects, and the login and character selection screens.
Transparent corners and strips in skinned title bars now show the scene behind the window.
- Scripted Invite and Disband clicks once again reach the Group window, even with Actions open.
Actions captions use light text on dark buttons and dark text on light buttons.
- Development: the 3D world's foundations (a zone's entry prepared off the
  frame, the zone's collision, terrain, weather cover and navigation mesh,
  the player's body and head models, the doors and lifts, the chase
  camera's orbit, the character models and their animation, item models, ground items and projectiles, the zone's batched objects and per-vertex lighting, day and night, the sky, Rich Lighting and Better Water, the Find Person path, the upload of
  zone meshes and textures, and how large a model is drawn) are
  now their own crate, `eq-client-world`, beside `eq-client-state`. Nothing
  changes in play.
- Development: the session-wide state every part of the renderer reads (its
  stages, the viewer settings, the real clock, the generation table, the
  settings profile files, the installed client's string tables and spell
  names, the outbox, the event log, the options, and the online state: the
  world model with the character list and deletion) is now its own crate,
  `eq-client-state`, the first steps of splitting the renderer. Nothing
  changes in play.
- Bind Wound can target a nearby player on Project 1999. Anonymous and Roleplay toggles now follow received listing changes. Titanium players with racial Hide can request it at a received skill rank of zero. Local scripts accept shared IPv4 addresses and report refused session endpoints. Connection diagnostics include the opcode and size of unread world messages. Titanium players can eat or drink immediately after moving the item or its bag.
Off-screen tracked compass arrows now have a contrasting dark stroke for clearer directions.
Options retains its Map heading and tracked-name checkbox, and sizes the added Spell Effects checkbox to its actual parent tab client area.
The Group window disables Invite and Disband when those actions are unavailable.
The client logs cursor drop requests and keeps per-spawn and model details at debug level.
Skinned window backgrounds leave the transparent edges of their frames clear.
Single-line skinned edit fields now use their full inner height so text stays readable.
Actions button labels are now centered and use darker text for better contrast.
- Development builds compile the client's own crates unoptimised with line
  tables only (dependencies stay optimised). A one-line renderer edit rebuilds
  in about 20 s instead of about 180 s, and a cold workspace test build takes
  less than half as long. Release builds are unchanged; play with `--release`.
The shared action progress display can now be dragged and remembers its position.
New Titanium character hotbars use class and race defaults while preserving saved layouts and showing Find as unavailable.
Unassigned Actions Abilities buttons show their slot numbers and stay empty until the player chooses a skill.
The Titanium ability chooser lists supported skills using the installed Skills-window rules, including eligible zero-value skills, in skill-number order.
Corpses whose death pose sank into the ground now rest on the floor so you can see and click them.
- Add `eq-visual-check`, which draws a fixed list of offline scenes with the
  client's screenshot mode, compares each picture with an approved baseline and
  reports the scenes whose look changed, with diff pictures. Baselines change
  only through its `approve` step.
- A `--screenshot` of offline character selection waits for the character to
  stand in view and keeps the framed view instead of circling, so repeated
  captures match. The offline viewer logs where it starts as `Offline start`.
`--bench FILE` measures the offline viewer's frame times over one camera turn without vsync or a frame cap and writes them as JSON (mean, median, 95th and 99th percentile, slowest frame, hitches) for the nightly performance run.
- Write a local crash or hang report, ready to file as a bead, when the client
  panics, its window stops drawing for 15 seconds, its network thread stops
  in a zone for 3 minutes, or a run ends without a word (reported by the next
  launch): `report.md`, the last 30 seconds of log and, on Windows, a
  minidump, in the settings folder's `crash-reports`. Nothing is uploaded.
- Project 1999 now offers more Titanium features, including raids, boat
  control, surname requests and individual consent preferences.
Remember solicited item-shaped object clicks so a matching SDK-authorized ordinary container answer can open without replacing explicit station intent.
- Show Titanium food and drink chat lines after a manual consume request is validated and sent, without implying server confirmation.
- List, load and restore UI skins whose folder names contain periods.
The Options window’s Autosplit checkbox now uses the same coin-sharing command as typing `/autosplit`.
The Advanced button in Options now opens Advanced Display settings.
Tracked Compass Markers now appears with the safe quality-of-life options and uses slightly thicker marks.
- Log spawn, corpse, loot and world-object activity at INFO level with separate local intent and received-state evidence.
Titanium creatures seen dying now lose inherited flight so their corpses can settle normally.
- Allow eligible cursor items to be dropped on P99 with the existing confirmation and Fast Drop settings.
- Remove the Options minimize button and move its close button slightly inward.
Stackable items now show their count even when only one remains.
Walking and chasing now keep a route that finishes just as the client checks for it.
A scripted click can now be followed immediately by a keyboard shortcut without the shortcut's modifiers changing the click.
Bard melodies now repeat a single gem on refresh and stop when you use `/stopsong` or press a gem manually, even between songs.
A gem press while singing now waits for the session to say whether it stopped the song or started a cast before allowing other actions such as looting.
Confirming a NO DROP loot prompt now keeps the original click destination even if you start casting before answering Yes.
On orderly exit, the client makes one final save attempt for pending profile changes, including options, spell sets and guild notes.
A pending spell gem now holds manual actions until the client receives an answer for that exact press, even after a delay or another press of the same spell.
Item clicks, disciplines and knight abilities now keep other actions held until their pending cast is answered.
- Avoid hard links when importing Socials on Windows and make one final save attempt for pending edits on exit.
With Act While Casting on, memorizing or scribing during a cast now waits if it would make you sit down.
Occupied own buff slots with a missing spell in a readable, ready spell index now show Unknown Spell with their duration and the skin's unknown buff icon and red normal frame. Unavailable or unresolved spell data stays neutral; cancellation permissions are unchanged.
Untouched windows keep their latest settled arrangement when the UI scale returns to its original value.
Untouched windows wait for the EQ button's layout before arranging around it.
Targeting your full character name or choosing your own Raid row now selects your character even without a separate nearby spawn entry.
Opening a corpse and taking loot with either mouse button now wait for an unanswered gem cast, even with Act While Casting enabled.
When there is room, the default Effects window now moves clear of the main chat and target windows.
The compass now moves clear of the spell gems when space is available and you have left it in its default position.
Untouched Actions windows now stay clear of Group windows after screen fitting.
- Buff frames now show beneficial or detrimental colors consistently as effects change slots.
Manual corpse opening and right-click looting now respect Act While Casting, while automatic looting waits for casting to finish.
- Scripts can select the visible part of an oversized list row and stop when scrolling cannot reach it.
- Escape now clears the target when it closes an ordinary window, while preserving input and safety guards.
- Open the Titanium AA window with V or the EQ menu when the current profile
  includes Luclin or the received player is a GM, while keeping training and
  other AA commands subject to their separate session permissions.
- Keep hotbuttons and bound social macros usable during casting, including a
  pending cast, with either Act While Casting setting as an intentional
  departure from Titanium; command-specific hard restrictions and the unrelated
  ability-reply guard still apply, without queuing refused actions for later.
- On Titanium, Bind Wound now makes a standing character kneel. The
  Move While Bandaging option has been removed.
- Keep Titanium Bind Wound's direct skill button, hotbutton and slash input
  casting rules distinct, using verified installed spell metadata for its
  class-8 exception and preserving inventory and admission checks; hotbuttons
  have no cast or pending-cast hold.
- Run bare `/attack` through the ordinary combat toggle owner for typed input
  and social macros, retaining request order, admission checks and refusals;
  explicit `/attack on` and `/attack off` remain idempotent.
- Add the off-by-default Dangerous Act While Casting option for supported manual
  actions after worker acknowledgement, preserving command-specific pending,
  Bard and item/gem casting safeguards; allow ordinary spellbook-slot swaps and
  deletion during a cast without adding a cast hold to gem Forget.
- Keep confirmed ground movement time out of the next ordinary movement step
  when a speed change hands control between the two movement paths.
Short effects now appear in the Songs window even when their exact slot is unknown, and stay unavailable for cancellation until a slot is known.
When spell data lacks short-window flags, beneficial Bard pulses such as Chant of Battle appear in Songs while travel and invulnerability stay in Effects.
- Keep a newly chosen merchant ware available for an explicit purchase after unrelated stock or settled inventory updates.
With Open Windows Apart enabled, the default Effects window moves clear of the EQ button and Group panel when space permits, preserving positions you chose.
A /camp typed while following now camps: the seated follower sends the stop that ends its travel, where it used to sit silently with no countdown.
Scripted spawn clicks can use an uncovered point on the drawn model when its midpoint is blocked.
Unplaced bags keep pack slots visible and the default Actions window moves clear of the Player gauges when space permits.
Titanium `/target` now prefers a full name over a nearer prefix even when the capitalization differs.
Pressing either turn key ends follow immediately, even while seated or waiting for the previous movement update.
- Keep the rule for remembering the Actions window position alongside its other layout settings.
Tracked entities now have optional compass markers and turn hints for bearings outside the visible strip.
Outline Tracked now shows distant tracked creatures and corpses through fog and beyond the normal viewing distance.
- Start pickup at the full stack and honor Shift for all or Ctrl for one on both the item and its count.
- Keep the initial automatic Actions position when returning to the same UI scale.
- Guard Windows physical window sizes against the current render-device limit
  before input, camera setup and the client's explicit size writes, recovering a
  safe prior size or bounded default. Preserve ordinary resizing and minimized
  zero sizes. Other backends and arbitrary later field writes retain their
  existing behavior pending separate synchronization review.
Resolved stamina bonuses from selected alternate advancement abilities now contribute to Titanium air reserves without disabling drowning checks.
The Map window now clearly says when installed zone map data is missing or empty while keeping known positions visible.
- Preserve intended window positions through temporary UI-scale fitting, and
  refresh untouched automatic skin positions after a physical window resize
  without rebuilding their contents or replacing saved placements.
A seated player's facing is now held like the original's: the turn keys, a mouse turn and a follow no longer turn the body while it sits, camping or not, and a mouse look turns the view round it instead.
A camp's countdown now holds a seated player's facing like the original: the turn keys, a mouse turn and a follow no longer turn the body while it runs, and the camera stays free.
The two Dangerous options now read the other way round as Stay Sitting When Hit and Ignore Environmental Damage, with saved behavior unchanged.
The navmesh batch leaves out only the newer EQG zones the reader refuses; a classic zone that won't load, or an archive that won't open, shows as failed again.
- The test suite now limits slow tests and uses fewer timed waits, with no change to what players see.
The login screen's navmesh batch no longer counts a zone whose files this client can't read as a failure: such a zone leaves the count, since it can't be entered either.
A planned walk down a ledge no taller than one grounded step now stands whatever the walk's length; it used to be refused for most lengths when the step that crossed the ledge ended early.
Routes over the navmesh no longer depend on where its tiles fall: a route opens a door only when that beats the straightened way round, keeps its room at wall ends, and the last stretch to a goal now pays or refuses a door like any other.
- Songs and Actions now share one placement pass with no change to where either window appears.
The navmesh library is upgraded to rerecast 1.0.0, which fixes a few refused tiles that made large outdoor zones fail the navmesh prebuild; saved navmeshes rebuild once.
Removed lint allowances that no longer applied, replaced the per-system pass-by-value allowances with one for the renderer crate, added a test that keeps the remaining allowances from growing, and moved two feature notes out of the architecture contracts; nothing a player sees changes.
Every decision that differs between client generations is now a named rule in one table for each crate, in place of about 150 separate checks; nothing a player sees changes.
The boxes that can hold the keyboard are now one list in one place, with one Escape marker, in place of a flag per window; nothing a player sees changes.
A zone's archive format is now chosen from the installed files by one rule for every zone (the classic archive when installed, otherwise the EQG) in place of a rule that named Bazaar; installations that work today load the same worlds.
The script executor's one long frame function is now split into modules by what a step does (walking, clicking, waiting, saying, pressing, the front end); scripts run as before.
The skin toolkit's five files no longer name windows for item slots, and a test now fails when one of them names a window or reaches into a new feature module; nothing a player sees changes.
Each window's module now says what its skin's labels, sliders, drop-downs, lists, text boxes, pictures, tabs, frame size, title and close box are, in place of shared tables in the skin toolkit; nothing a player sees changes.
Each window's module now says what its skin's buttons are, in place of one shared list in the skin toolkit; nothing a player sees changes.
A seated character who only turns on a sailing ship stays seated and keeps a camp: the session now judges a rider's move by its place on the ship.
A collision world keeps its body model in one value with named questions, and a move that walks as the capsule now says why; nothing a player sees changes.
A seated character on a ship who only turns keeps the point the ship carried them to, so the turn no longer stands them.
A seated turn is now sent as a turn for a character that can fall too: standing on the floor with gravity no longer counts as being in the air.
A seated character's turn, and the still updates after it, are sent as a step of their own that names no point, so nothing the floor code does can stand them up or abandon a camp.
Turning while seated never moves the character off their own point, with held keys or a script's, so it no longer stands them up and abandons a camp.
Turning with the keys while seated no longer nudges the character by a hair's height, which stood them up and abandoned a camp on some floors.
- Add `raid_row notes N` to explicitly select a member on the visible Raid Notes
  page through ordinary script pointer input, scrolling and target checks.
  - **Breaking Rust API:** exhaustive `ClickTarget` hosts must handle
    `RaidNotesRow` and rebuild against the same client revision. The unreleased
    path workspace keeps its shared version; independent distribution requires
    a new compatible version line. Existing grouped and ungrouped selectors
    and their Rust tuple variant remain unchanged.
A character the server places a little above a floor, as a `#goto` can, now settles onto it at once instead of floating there until the first step.
- Restore Bazaar price and level defaults when the hidden search window opens,
  preserving the item name and other filters. The upper price remains unbounded
  by default; reopening sends no request and keeps the existing request pacing.
- Keep a Bazaar editor's Escape, Enter and typed slash out of chat, without
  retaining its Escape claim on later frames.
- Keep a tight authored Bazaar Query button aligned with its frame at fractional UI scales, including its text and pointer geometry, without changing the window's saved size or placement.
- Keep untouched Actions defaults clear of the EQ menu launcher when space is
  available, using measured window bounds at small sizes and scaled UI. Preserve
  saved and user-placed layouts.
In a zone with no water or lava, such as Greater Faydark, the Titanium body now collides at its real width, and a character who enters the world a little above the ground no longer stays unable to move.
- Request the ordinary target when deliberately left-clicking a current Raid member in Members or Notes, preserving roster selection, Disband and Find PC controls. Stale or blocked row input does not replay after a roster, actor or admission change.
- Give Bazaar search fields caret-aware single-line editing and horizontal scrolling, with bounded numeric input.
- Draw the skin's background inside framed text boxes, including the Bazaar search fields on Velious.
- Preserve a window's untouched logical dimension when resizing at scaled UI,
  keeping Bazaar's Query fully inside its client area after a horizontal drag.
- Resize the Bazaar search window when its skin explicitly permits sizing,
  retaining its anchors, Query height minimum and own saved size for that layout.
- Tip of the Day now stays closed by default on world entry. Saved choices still apply.
A seated turn on sloped ground no longer ends a camp: the turn only rotates the body, as the program's does, and sends the same point.
Scripts run without the client window's focus on every server. A run ends early when the player's own movement keys or mouse steering take the character, or on a real key or button press in the client while the script holds one of its own; other input in the client only makes the run wait. `--script-background` now only asks for a window that does not take focus as it opens.
Stepping off a ship onto a dock that stands above its deck now leaves the ship: standing by the dock's edge kept the rider linked, and the ship carried them off as it sailed.
- Turning while seated no longer ends a camp: sitting down kept the body a
  sliver above the floor and the first seated turn sent that sliver as a move.
A script's walk no longer stops with "drop has no verified landing" on a steep slope or stair the player's body stands and walks on.
A script's click on a control that another window partly covers lands on the part of it that shows, as a player's click does, instead of stopping as covered.
A player the server places with the body's origin just under a floor now stands back up on it: the origin there is in no zone region, which had kept the placement rule from running.
Stand a player the server places just under a floor back on it instead of letting them fall through the world.
Show local Titanium slash-command help by category through typed and scripted input, using installed labels and preserving command execution permissions.
- The Fly tooltip now recommends levitating first so other players do not see you fall and snap back.
- Keep the Bazaar's numeric search fields on one visible line within their authored borders.
- Make Raid-window Disband leave your own raid when you are a member, even
  with someone else selected; retain leader removal and cancel stale presses.
- Load the installed Bazaar through the ordinary scene, collision, region and
  navigation paths using a bounded EQGZ1 profile. Keep complete static geometry
  and catalog-only models separate, refuse unsupported mandatory data, and
  retain classic loading elsewhere. This first local view uses reduced
  materials and omits packed baked light; it is not complete graphics support.
- Keep the Bazaar search skin's authored controls clear of the fallback-only status footer and fit its Query button within the real client area; detailed progress remains available in script reports.
- Keep untouched Songs clear of Group when arranging windows, using the displayed window sizes and available on-screen space while preserving saved and explicit placements.
- Add the read-only Titanium Bazaar search form through `/bazaar`, its window key, installed skins and normal scripted UI input where the session offers it. Search and Welcome are explicit; opening sends nothing. Keep safe integer price bounds, received completion, pacing, admission resets and explicit timeout recovery separate from any transaction.
- Correct Raid window control states for members and leaders, including hiding
  the MOTD Update button for members and showing their disabled Lock button.
- Populate the explicit EQGZ1 reader's static point lights with their descriptor positions, colors and radii, preserving repeated records and refusing unsupported or invalid light forms. Ordinary zone admission and external baked lighting samples are unchanged.
- Preserve native plane orientation and paired corner attributes for static
  models in the explicit EQG zone reader, keeping item and rig order separate.
- Show short Bard regeneration pulses in Songs from the first landing when
  the installed Titanium table has no short-window flags. A received slot wins.
- Script reports now reserve `unslotted_effects` for landings with neither
  a received nor a modelled slot. Use `effects_without_server_slot` for
  the previous list, which includes modelled buffs.
- Keep a Titanium player at the height set by the server while flight mode is active. Spell levitation still settles toward the floor.
- Preserve ordered EQGZ1 ATP boundary volumes in the explicit zone reader,
  including signed transforms, inclusive faces and native route references.
  Unsupported regions now fail explicitly; ordinary zone admission is unchanged.
- Show Titanium buffs in explicitly received server slot order and retain overwrite slots across a bounded receive-frame fade/landing association. Conflicting occupant evidence blocks click-off until resolved.
- Draw weather in zones whose header marks no sky (snow in Everfrost, for one), and draw the hail, ice, blood, slime and fire types a server can send, from the installation's own precipitation settings.
- Show one Raid MOTD control for the current role and align Raid notes with the skin's group, player name and note columns.
- Correct floor and ceiling winding in the explicit EQGT terrain reader,
  preserving the existing zone-format admission policy.
- Correct placed-model rotation order in the explicit EQGZ1 zone reader,
  retaining the separate root-terrain and missing-model handling.
- Use a separately scaled candidate-floor probe and bounded three-dimensional body
  contact response when all supported model inputs are known.

- Bind the combined dry Titanium movement query to the selected supported player
  model, received scale and current posture. Keep the native raised candidate
  for room refusal, retain its floor cache until the next physics step, and
  preserve automatic duck/stand trials without changing the body radius.

- Keep descent active inside the support band until the cached floor clamps the
  supported dry body, including after a ceiling contact.
- Add selected-hierarchy collision-radius and lifted-sphere query rules with
  explicit missing-state handling. Keep existing movement pending verified model
  selection and instance inputs; do not substitute unscaled race constants.
- Resolve supported own-player bound-mode2 radius from the scaled model reference and collision factor; keep definition-mode geometry distinct and unavailable classes explicit.
- Log, at debug level, why precipitation is or is not drawn each time that
  decision changes, and which definitions were read.
- Draw rain and snow sprites from their particle as the Titanium program
  does: camera-facing ones right and down from it, streaks up from it, flat
  ones from a corner, and never thinner than a pixel once they would fall
  under three quarters of one. Distant snow and thin rain no longer vanish
  between pixels.
### Fixed

- A ship now turns between its reports by the heading rate the report carries, as in the Titanium client, so its riders are no longer swung to a new heading in one frame. A missing Titanium ferry is waited for until more than 60 seconds have passed, and a tradeskill station can be turned to in place (eq-network dcfeb55c).
- Read rain and snow definition files as the Titanium program does: an
  unopenable zone file uses the default file, integers keep their signed
  decimal prefix, and one bad number no longer turns the weather off.
- Draw other riders with their ship's deck by the floor under their feet
  alone, without this client's former 600-unit bound from the ship's origin.
- Restore ferry arrivals onto a contacted deck more than thirty units
  below the saved point or retry point, keeping the existing loading wait.
- Keep idle Titanium ship riders synchronized with the ship.
- Keep a rider linked to a carrier floor beyond the nearby actor update
  radius, preserving deck-relative carry between received reports.
- Use signed weather strength, the native emission ramp and bounded shared
  particle pool, angular spawning, one active rain/snow type, per-drop shelter
  stops and finite contact effects. Remove box wrapping, rain/snow crossfades,
  and distance alpha fades; retain explicit limits for unresolved camera/color
  inputs and the SDK's kind-less clear report.
- Read rain and snow definitions and DDS images from the selected local
  installation, including zone/default selection, configured animation,
  orientation, acceleration, terminal speed and contact effects. Keep absent
  assets and unresolved color/projection choices explicit; bundle no game data.
- Spell effect stages preserve signed minimum levels and run every eligible
  row in file order using the first actor's effective level, including equality.
- Show numeric carried weight during pending stack merges. Keep provisional
  status available in script reports and preserve the existing capacity,
  movement and inventory confirmation checks.
- When the server enables the Customer Service window, /petition opens Knowledge Base and /viewpetition opens Open Tickets even after the window has been closed. /deletepetition keeps the selected tab.
- Find PC in the Raid window uses the selected living member in the current zone when the raid has the required leadership ability. End Find clears the display locally. The route does not move the character.
- Read Find Person path shapes, colors and animation timing from the installed SpellEffects/Path.ini file.
- Draw received Find PC routes in 3D with installed textures and terrain height checks. Clear the route on zone changes and End Find.
- Raid Options class-color swatches now open the standard color picker. Accept saves the color per character. Closing cancels the change. The roster updates the class column and preserves names, ranks and selection.
- The Raid window Dump button now exports the roster and received member notes. Unknown notes stay blank and drafts stay local. Raid interaction on Project 1999 remains disabled.
- Restore the Raid Options window when opened by its button or script, and
  build both authored Raid pages so leaders can edit MOTD and member notes.
  Keep installed skin hiding, current-admission checks and existing leader
  and server capability restrictions.
- Raid Options now uses loot-rule names from the skin and shows the current mode number separately. Missing looter selections and malformed loot commands use installed feedback. Invalid or stale editor updates stay local and silent.
- A raid disband or the removal of your character now clears a pending invitation and old join notices even before a roster arrives. Removing another member preserves the invitation.
- Raid leaders with the required effective leadership rank can use Main Assist and Mark NPC on a selected member. The roster shows A and M only for assignments received from the server.
- Spell effects use their authored origin and named model points, with distinct
  missing-point fallbacks and skip rules instead of an estimated body midpoint.
- Rich Lighting with glow now uses the same outdoor color-grading features as
  ordinary rendering, removing an extra dusk/night color cast while retaining
  night darkness, saturation and display gamma.
- Titanium keeps inventory weight and known carrying capacity visible when an item effect prevents an exact movement calculation.
- Route typed and scripted Titanium `/spellscribe` requests through the
  received world and profile settings. A disabled command stays silent.
  A profile transition blocks requests until a new profile arrives.
  This utility leaves cursor items alone. Server acceptance is unverified.
  The separate `/gems` game window remains unsupported.
- On Titanium EQEmu, raid leaders can use Raid Options, selected-looter
  commands and the message of the day and note editors. Scripts use the
  same controls. Changing the roster, selection or session invalidates
  stale drafts. Requested choices stay separate from server confirmations.
  Raids remain unavailable on P99.
When the server selects petition window mode, `/petition` now toggles the existing customer service window and opens Knowledge Base. Its words are ignored rather than sent as a text petition. Ticket form submission remains unsupported; text mode and `/guidehelp` retain their existing behavior.
- Ask for confirmation by item name when the installed Destroy prompt is missing.
Fix Titanium environmental particles appearing away from their authored zone locations by interpreting their placement list in the zone mesh coordinate frame. Preserve emitter selection, height and lifespan; ordinary world positions and spell effects keep their existing conversions.
Added a working `/viewport x y width height` command and `/viewport reset`. The world view can shrink independently of the full-window HUD; projected labels and scripted world clicks follow its rectangle. View choices are saved per character and resolution in this client's own settings. Bare or invalid requests report the current rectangle and usage; successful changes are silent.
- Apply the existing scene white balance in the HDR outdoor-glow path, preserving the night exposure and saturation correction.
- Route Titanium petition view/delete commands by the world's petition-window
  setting. Draw the authored Help/Ticket tabs through the existing skin page
  system, select the named Open Tickets page
  when View opens it, and keep Delete's current page without sending text-mode
  requests or inventing ticket-management outcomes.
- Keep the three named service pages out of text mode, and refresh the Help
  frame only when that received mode changes; ordinary Quick Help remains usable.
- Preserve deferred report wording by report kind so silent petition queue
  requests and unrelated local dispatch results cannot consume another report's
  line. Refusals keep their kind, and admission reset clears pending wording.
- Cover player petition view/delete commands through normal typed and script
  input, preserving admission stamps and silent local dispatch while server
  outcomes remain authoritative.
- Match queued report wording to local results in submission order per kind,
  including silent submissions. Bound retained wording and resume attribution
  after an unretained burst drains, without changing dispatch or server outcomes.
- Keep a timed server popup available through its exact deadline. The network session sends the timeout response once the deadline has passed.
- Include known self-cast buff records in Stamina before re-entry, and show its estimate help across the full value field.
- Keep empty or in-process Destroy presses quiet, without saving intent for a later cursor item. Use installed string 2043 for item confirmation. Consecutive whole-item pickups can be explicitly destroyed before earlier removals settle; unresolved removed mass never falls back to the lighter visible-only fall estimate.
- Test that summoned items appear in cursor order and that confirming Destroy applies only to the item shown when the question opened.
Print the installed Titanium no-target Consider prompt for every fresh key
press, matching the typed command even with Quiet Repeats enabled. Holding the
key still acts only on its press edge; other refusals retain their repeat policy.
- Let the mouse wheel zoom the character-select preview and take over its
  automatic orbit, an approved departure from Titanium. Reuse the in-game
  wheel scale and zoom option; UI-owned scrolls keep their own wheel input.
  Bound zoom-out to twice each highlight's initial frame and restore framing
  and automatic orbit when another character is highlighted.
  Scripts can use `wheel("preview", lines)` through the same preview input
  path, scoped to the loaded highlighted character and uncovered UI space.
  Existing `wheel("world", lines)` remains world-only.
Look up first-run window defaults in logical UI dimensions on scaled displays,
accounting for desktop and interface scale once. Preserve saved placements and
the existing measured viewport constraint.
Color every AA row by whether its next rank is currently trainable, including
owned Class abilities in Velious. Refresh colors when eligibility or ownership
changes, using the same rule in the fallback window and authored skin lists.
Dim the AA Train caption while training is unavailable or confirmation is open,
and restore the skin's enabled text color when the selected rank is eligible.
Resolve database-string placeholders in received chat, so AA purchase messages
show installed ability names while retaining the server's rank, price and category.
Cache the AA ability catalog between received definition or ownership changes,
while continuing to check points and character eligibility from current facts.
Load environment particle images with the installed spell, environment and actor texture search order, including mixed-case filenames.
Fix malformed zone and object mesh attributes shifting the normals or texture coordinates of later merged primitives.
- Show Titanium's native Sacrifice Yes/No question and choice strings for
  supported sessions, above Entity Info. Bind mouse and explicit scripted
  answers (`answer_sacrifice(admission, sequence, True/False)`) to the exact
  observed question; replacements and ended admissions cannot inherit consent.
  Preserve the P99 policy hold and leave the server authoritative for outcomes.
- Other Titanium players choose walk, run and stand from their live motion and
  reported animation input, with the original model controller's playback rate
  and backwards walking (6.481).
- Show effective Stamina immediately from a proven native landed-buff record, without waiting for a numbered slot or re-entry. Keep unresolved inputs numeric as a UI-only estimate prefixed with `~`, retaining independently known contributions and explaining the marker on hover. Preserve record selection, fade, received-copy deduplication and HP authority.
Newly skinned windows now keep their effective opening location when replacing unplaced fallback chrome. Explicit saved player positions still win. Added regression coverage for skin artwork transparency, background opacity and installed default/Velious loot layout continuity.
New Titanium skin windows read first-run positions from the installation's top-level defaults.ini for the current resolution, with anchored fallback for unlisted sizes. Saved player layouts remain in control. Background look and position locks inherit installed defaults while honoring character overrides.
Added regression coverage for received pet-order replies, including nested installed text, reply colors, and replies arriving after a pet is gone. Existing no-pet and Consider feedback is preserved.
Inventory Stamina includes known equipped, spell and trained AA bonuses on
Titanium, with the native stat cap. It no longer presents raw profile Stamina
as the effective total; unresolved inputs leave the value unavailable.
### Fixed

- Titanium's AA window shows one row per ability, with the received current
  rank and maximum and the next rank's price. Train targets that next rank
  in both window styles. Selection stays on the ability when its ranks update.
### Fixed

- Titanium's AA Train button now checks current points, the offered rank's
  required level and class, known prerequisites and expansion access. Both
  window styles and script reports use the same eligibility, and confirmation
  checks it again before sending. The AA window remains accessible below level 51.
Draw the Alternate Advancement window using the selected skin’s tabs, ability lists, point counts and Train control. Skins without a usable purchase layout keep the standard window.
- eq-network repinned to cb0b436f: the transport logs each session
  statistics round trip in microseconds at debug level
  (`RUST_LOG=eq_network_transport=debug`).
- `/fontface` alone says the program's usage line (3378); with a name it
  does nothing, since the program writes the font to `eqclient.ini`, which
  this client never writes. `/viewport` alone says the view's place
  (`x 0 y 0 w <width> h <height>`, the whole window) then 15008; words that
  are not `reset` or four numbers say 15008; `reset` and four numbers don't
  shrink the view here (our windows draw through the 3D camera) and say
  nothing. `/mcicontrol` does nothing.
- `/netstats` shows 0s again when a new session starts, until that session
  measures its own round trips.
- `/netstats` prints the connection's round trip times as Titanium does:
  "Ping Times", then master, average, low, high, last and reliable avg in
  milliseconds, each indented by three non-breaking spaces, in the
  program's colours (0xf, 0xa), to the log as its own lines. The numbers
  come from the session's latest status (every 30 seconds in a zone) and
  are 0 until measured; nothing is sent.
- eq-network repinned to 5be8b122 (round trip times on the session's status).
- One Escape closes the Music Player's file window while its name box has
  the keyboard (it has it when the window opens); before, the first press
  only let the box go.
- Adding through the file window says what it added, as the program does:
  "File ... caused N files to be added to the playlist." for each chosen
  file (or "Could not find file ..." for one that adds nothing), then "In
  total, N files were added to the playlist.". A chosen name without an
  extension takes any, so a typed bare name finds its song.
- `/mp3 list`'s numbered song lines go to the log too, as the program
  writes them itself.
- The file window reads the drive list once each time it opens, not on every
  refresh, and a bare name typed at the top (the drive list) does nothing
  instead of naming a file in no folder.
- Repinned eq-network to 21153f43: a camp typed while a turn key is held no
  longer ends when the key is let go (#546), and `/movelog` and
  `/webupdate` are sent as Titanium sends them where the session offers
  them (stock EQEmu; #545). Elsewhere, as on P99 until an attended look,
  they do nothing and say nothing.
- The Music Player's Add and Save open the skin's file window
  (`FileSelectionWnd`), as Titanium does: it browses from the drives down,
  folders as `[name]` then files, no filter; a double click goes into a
  folder or accepts a file, Up and the folder box go back up, Ctrl chooses
  several files when adding (the box then says "Multiple Files Selected"),
  and OK or Enter accepts a typed name in the folder shown (a whole path
  when it has `:`). Save writes the list as `<name>.m3u` (any extension
  replaced): `#EXTM3U`, then `#EXTINF:-1,<title>` and the path for each
  song, CR LF line ends, overwriting silently and writing nothing for an
  empty list. While the window is open the player's buttons do nothing, and
  closing it any way cancels. Add no longer prefills `/mp3 add ` in the
  chat line.
- `/safelock` works as in Titanium: `/safelock <password>` (at most 31
  characters, kept in memory only) locks, and the same password unlocks.
  While locked, the key commands that need the player able to act (Tab's
  target swap, the Actions page keys, the who, invite, disband and camp
  keys, the screenshot key, clearing the target and the combat ability
  keys) do nothing, a `;` channel line is refused, and `/quit` and `/exit`
  stay, each with the program's line. The lock ends at the next zone entry.
### Added

- The Music Player's song timer bar (`SongTimer`) fills as the current song plays, and a click on it seeks the song to that point, as in the Titanium client. A song whose length cannot be read leaves it empty and doesn't seek.
### Fixed

- Repin eq-network f27cd5f6: the player's own guild and rank at zone entry come from the profile, as the Titanium client takes them, so a rank the server saved shows after the next zone; and `/camp` typed while only turning goes out at once, as the Titanium client sends it.
### Added

- On Titanium, a guild rank the server gives the player says the program's line for it (12883 to 12885), and one given to a member of the player's guild says theirs with the member's name (12886 to 12888), only when the rank is new, as the program does (0x452750).
### Changed

- The "Music node" log line names the combat song file (combattheme1.mp3 or combattheme2.mp3) when combat music starts.
### Added

- `/showgrass`, `/reversesound`, `/invwinlabels`, `/mixahead` and `/dopropertinting` answer with the Titanium client's lines (colour 0x111) and remember the value for the run, starting from `eqclient.ini`. The Titanium client only saves and reports `/reversesound` and `/invwinlabels`; this client has nothing to apply the other three to either (no grass in Project 1999 zones, no sound mix-ahead, armor tinting drawn one way). This client never writes `eqclient.ini`.

### Changed

- The screenshot key's notes say it never writes `eqclient.ini` (it does write into the game's Screenshots folder).

### Fixed

- `/invwinlabels`'s "Inventory Window Labels" line now reaches the log file too, as the program's own English words.
### Added

- The keypad's minus key takes a screenshot, as the Titanium client's key 143 does: it says its line at once and, on the next frame, writes the picture to `Screenshots\EQnnnnnn.bmp` in the game's folder. The type and the first number come from `ScreenshotType` and `ScreenshotNumber` in `eqclient.ini`; numbers already taken are skipped, and this client never writes the ini.
- Dropping the target with Escape or the Clear Target key now says the Titanium client's line 12375, only when there was a target to drop.
### Added

- The `;` key opens the chat line with `;` in it, ready for a chat-channel line, as the Titanium client's key 249 does. It does nothing while the chat line is already open.
### Fixed

- Turning in place while camping (a turn key held, no step) no longer ends the camp, as in the Titanium client, where only standing up, the sit toggle or a step does (eq-network 989de6da).
- `/guilddelete`, as Titanium runs it (0x49c472): anyone but the guild's
  leader hears its line 9059 and nothing is asked. The leader is asked
  9060 on the confirmation dialog for 20 seconds; only Yes sends the
  disband and says 9061 at once. No, the wait running out or the session
  ending sends nothing. Scripts get the same question and answer it as a
  player does. Only the whole word works: the program's shortest form for
  it is unread.

- A Yes given on the very frame the 20-second wait runs out no longer disbands the guild.
- The log has a "Music node" line each time the playing music changes (a
  zone region's song, combat music, or none), so a run's log shows when
  combat music started and stopped without anyone listening. Combat music
  itself was already wired like Titanium (auto attack on, CombatMusic on,
  music audible); with Music=0 or CombatMusic=0 in eqclient.ini none plays.
- Quantity window: the number box has the keyboard as soon as the window
  opens, with the number selected, so typing a digit replaces it and
  Backspace empties it; a click on the box puts the caret at the end.
  Escape closes the window and takes nothing. Titanium also focuses the box
  on open (0x54d976), but leaves the caret at the end with nothing
  selected; selecting it is Adam's call (12-09).
- Keys: while the chat line is open, Left Alt chords, Ctrl chords and the
  F-keys and Page Up/Down still run their commands (Alt+K, Ctrl+B, F1 ...),
  as Titanium's chat edit passes them on to the key map (0x5b9730). Ctrl
  with the line's own edit keys (Backspace, Delete, Enter, Home, End,
  arrows) and Ctrl+V (paste) stay the line's, a Right Alt chord is Alt Gr,
  and plain or Shift keys type. Toggle Target, Tell, Reply, the say and
  emote line keys and Reply Target do nothing while typing, as in the
  program (0x496aef). Other text fields still keep every key, and so do
  this client's hotbar bind and clear keys.
- Music Player window: the song drop-down lists the playlist in playing
  order, shows the current song, and plays the one chosen; the clock shows
  the current song's place and length (MP3 frames counted from their
  headers, WAV from its data size); the Volume slider sets the playlist's
  share of the music volume. The song timer gauge is not drawn yet.
- Scripts: `click window NAME` for a window the EQ menu doesn't list (such
  as the Alarm window or the map toolbar while it is closed) now ends the
  script before the menu is opened, instead of leaving the menu open after
  "click target is not visible".
- `/played` shows the real birthday, total played time and entitled time
  on Titanium servers (eq-network 0dd54376 reads the profile's fields past
  its leading checksum).
`/mp3` now works as it does in Titanium:
- `/mp3 add <file>` adds songs to a playlist, with `*` and `?` wildcards or an `.m3u` list. Paths are relative to the game folder.
- `/mp3 play`, `play #`, `pause`, `stop`, `count`, `list`, `clear`, `clear #`, `shuffle` and `ordered` control the playlist, with Titanium's replies.
- `.mp3` and `.wav` songs play at the music volume. While the playlist plays, the zone's music is silent; combat music is unaffected.
- The Music Player window opens with Alt+K or `/mp3` alone. Its Play, Pause, Stop, Back, Next, Random, Delete and Clear buttons work. Add puts `/mp3 add ` in the chat line for you to finish.
- Not built yet: the window's song list, timer and volume slider, Save, and remembering the list between sessions.
More fixes from the live check of the newest windows:
- Ctrl+I, or `/invite` typed alone, accepts a waiting group invitation, as Titanium does, instead of inviting your target.
- Inviting yourself says "You cannot invite yourself."
- `/played` now knows your played time; the server's figure was dropped at zone-in.
- Skin labels that the skin marks as wrapping now wrap their words. This fixes the Alarm window's reminder line, which was cut off.
- Save Map keeps a map file's comment lines at the top of the file instead of moving them to the end. Titanium drops them entirely; this client keeps them.
Fixes from a live check of the newest windows: Help pages show `&nbsp;` and other named characters as the characters themselves instead of the raw code. The EQ menu now names the Storyline and Help entries, which were blank. `/url` and `/www` with nothing after them print their usage on separate lines, as Titanium does, instead of showing `\n` in the text.
`/facepick` now answers as Titanium does. On a server that gives the account neither Luclin nor Planes of Power, such as P99, it does nothing at all unless you are a game master. Past that check, a character drawn with the old models hears "This command does not work for the pre-Luclin PC models." The face pick window itself is not built yet, so a character drawn with a Luclin model gets nothing for now.
The Notes window and `/note` now work as they do in Titanium. `/note` on its own opens the Notes window, a page you can type in freely; Enter starts a new line and Escape leaves the box. `/note` with words adds them as a new line stamped with the date and time, without opening the window. The notes hold up to 10,000 characters, and a note that would not fit is refused with the installation's message. Notes are saved when the window closes, after each `/note`, a few seconds after you stop typing, when you leave the world, and when the client exits. Like Titanium's, they are one set of notes for every character. They start from the installation's `notes.txt` and are then kept in this client's own `notes.txt`, so the installation's file is never changed.
The Tip of the Day window now works as it does in Titanium. It opens when you first enter a zone after the character list, but not on later zone changes, and shows one of the installation's tips at random. Show Another Tip picks a different one. "Don't show any tips" stops the window from opening, without closing it. A link in a tip opens the Help window on that page, and the Help window's Reset Tips turns the tips back on and shows a new one. The setting starts from `ShowTOTD` in `[Tips]` of your `eqclient.ini` and is then kept per character, so the installation's file is never changed. The context tips that Titanium shows the first time you open a window are not built yet.
More slash words now work as they do in Titanium. `/url` and `/www` open a web page in your browser and say so in the chat. `/fullscreen on`, `off` or `toggle` switches the window between full screen and a window. `/shadows` and `/dynamiclights` turn this client's scene shadows and advanced lighting on or off. `/reverb` and `/indicator` do nothing, as in Titanium. `/outputfile guild` writes your guild's member list to a file in the game folder: each member's level, class, rank, when they were last on, their zone, and the public and personal notes. Offline members are listed only while Show Offline is on. `/outputfile raid` writes your raid's members by raid group, then the members in no group.
The selector's Help button now opens Titanium's Help/Customer Service window on its Quick Help page, showing the installation's help pages from the `help` folder, starting at the contents page. Click a link to read its page in the same window. Back returns to the page you read before, and Contents goes back to the start. The title stays blank and the petition tabs do nothing, as on a server that doesn't offer them. Reset Tips does nothing yet, because the Tip of the Day window isn't built. The window's Show state is kept per character. Separately, ordinary windows no longer risk drawing above item and player inspectors once many of them exist: only windows that are drawn now take a place in the stack.
The Story window now works as it does in Titanium. Alt+N or the selector's Story button opens it. It lists the installation's storyline articles newest first, each with its date and title, and the chosen article shows in full below the list. Opening the window picks the oldest article you haven't read yet. At each world entry the chat tells you when an article is unread. If "Automatically display when new item exists." is checked and your character is past level 1, the window also opens itself. What you have read and the checkbox start from `[News]` in your `eqclient.ini` and are then kept in this client's own `news.txt`, so the installation's file is never changed.
The Alarm window now offers itself once each time the client starts, at your first entry into the world, as Titanium's does. Set Time warns you after the hours and minutes you give it (minutes past 59 carry into the hours, negative numbers count as 0): the quest chime plays and a box with only an OK button says "Your session (N hours and M minutes) has ended." Skip closes it without setting anything. Checking "Do not show this window again." keeps it from offering itself to that character again. The option starts from `ShowAlarmWindow` in your `eqclient.ini`, is kept per character, and never changes that file. `/played` now says its lines in Titanium's order and words: the birthdate, the total time played, how long this run has lasted, the time left until the alarm while one is set, and the entitled years, with times written out as "1 day, 2 hours, and 3 minutes".
While typing a line that starts with `/tell` or `/rtarget`, Tab steps it to the next older sender of a tell you received, and Shift+Tab to the next newer one, wrapping at either end, as Titanium's Cycle Reply keys do. The whole line is replaced with `/tell <name> ` or `/rtarget <name>`. A new tell puts you back on its sender, and R (Reply) answers whichever sender you stepped to. With no tells received, both "no one to reply to" lines show and the line stays as typed.
Save Map no longer changes what it did not edit in the map's layer files. Label words in another code page, such as accented letters from a community map pack, are read and written back byte for byte. A line the client cannot read is written back as it was, after the layer's lines and labels. A layer file that is there but could not be read is left alone. Labels on the base map can be changed on screen, but Save Map never writes the base file, as in Titanium, so those changes last only until the map is loaded again.
The map can now add, change, move and remove its labels, as Titanium's map toolbar does. The map's Toolbar button opens the Map Toolbar. With it open, a click within 3 pixels of a label selects it. Add Label opens the label dialog for a new label at your feet, on the layer chosen with the map's Active buttons (layer 1 when the map loads). Edit Label opens the dialog for the selected label. The dialog takes the label's words, its size (Small, Medium or Large) and its colour, from the colour picker that Choose Color opens. The picker has the skin's preset colours and red, green and blue sliders with number boxes. Move Label To Me moves the selected label to your feet, and Remove Label deletes it at once. Nothing is written until Save Map, which rewrites the zone's three layer files in the maps folder and says "<Zone> saved.". The base map file is never written. Leaving a zone's map with unsaved label changes saves it first. The toolbar's line tools, Auto Map and its Clear buttons are not built yet and show greyed.
More Titanium default keys now work:
- T opens the chat line with `/tell `, and R opens it with `/tell` and the name of whoever last sent you a tell. With no tells, R says there is no one to reply to.
- `'` opens the line with `'` and Shift+; opens it with `:`. A line starting with `'` says the rest, and one starting with `:` emotes it, as in the original.
- Ctrl+A, Ctrl+C, Ctrl+O and Ctrl+M show the Actions window on its Abilities, Combat, Socials or Main tab.
- Ctrl+1 to Ctrl+8 use the ability in that row of the Combat Abilities window.

A movement key whose chord was cut short, for example by losing focus, moves again on its next plain press.
Movement now defaults to W, A, S and D, with the arrow keys as second keys: W and S walk forward and back, and A and D turn. The keypad's movement keys are free to bind, and duck moves from D to Z. A key pressed as part of another command's chord now runs only that command: Ctrl+S sits without stepping back, and Ctrl+W lists who is in the zone without walking. A movement key that is already held keeps moving when Ctrl joins it, so Ctrl+R still switches to walking mid-stride. `/outputfile` files now end their lines with CR LF, as the original writes them.
Tab now acts as Titanium's does: it swaps between you and the target Tab last took you off, or targets you when nothing is targeted. Target Next and Target Previous stay in the Options key list without a default key.
`/rewind` now works on P99 as well as EQEmu (eq-network 92e8ebeb).
`/outputfile inventory` and `/outputfile spellbook` write the character's inventory and spellbook to `<name>-Inventory.txt` and `<name>-Spellbook.txt` in the game folder, or to the file named after the word, in the original's format. `/outputfile guildbank` says the original's Guild Hall line, and `/outputfile` alone says its usage line. `guild` and `raid` aren't written yet.
`/sheathe` and `/aggressive` now toggle the weapon stance on servers that take it, silently, like Titanium.
Seven Titanium default keys now act as the original's do: Ctrl+W runs `/who`, Ctrl+I invites the target or accepts a waiting invitation, Ctrl+D disbands, Ctrl+X camps, Ctrl+T targets whoever last sent a tell, Shift+S stops casting, and Alt+M opens or closes the Actions window. They appear in the Options key list under Commands and UI.
`/rewind`, `/guildwar`, `/guildpeace`, `/viewpetition` and `/deletepetition` now go to servers that take them, as Titanium sends them. A war goes at any rank and prints its line only for the leader. Peace goes only from the leader; anyone else gets the original's line and nothing is sent. The petition queue words print nothing.
The Loot window’s Link All button inserts received item links into the active chat draft. The Tracking window’s color buttons and sorting and player menus use the same settings as the tracking commands. The Inventory window’s alternate advancement button opens or closes the AA window.
- Other players' jump and fall poses follow the vertical speed this client carries for them, frame by frame, as the original picks every spawn's pose (Titanium read): a running jump now plays the running jump clip just after take-off and the fall clip once it drops fast, a standing jump plays its clip from half the jump strength, and a slow drop straight down stands idle instead of showing the jump pose.
- A jump now leaves the ground at the end of the movement sample that takes the press, and a jump's sample goes out 50 ms after the last instead of 100 ms. The position update that follows take-off now carries the take-off itself (feet near the floor, about the launch speed), as the original's next-frame update does, so other clients play the running jump pose for our player (Titanium read). Before, the jump left at the start of that sample, and its update carried the speed a tenth of a second into the rise, under the running jump's threshold.
- Ovens, brew barrels, pottery wheels and kilns are offered as world stations alongside the forge, including type-zero placements named after them, and whole stacks can be placed into and swapped within their slots (eq-network #535).
The selector's Guild and Combat Skills buttons open their windows and follow Titanium's expansion and class requirements. Scripts can also choose both by their skin button names.
The Guild window can edit members’ public notes, save personal notes for the viewing character, and show or hide offline members.
The Friends window now opens from the selector or Titanium's Alt+F shortcut. Manage per-character friends and ignored names, look up online friends, and start a tell from the installed skin.
Show Titanium’s localized bind refusal and personal GM kick and kill notices in their original chat colors. GM actions naming another player stay silent.
On Titanium, Alt-click a spell gem, spellbook entry or buff to read its information in the skin’s item display. Holding the right mouse button previews it until release. Item inspection also shows descriptions for received spell effects when the installation provides them.
Right-click a slot on the Actions Socials page to edit its name, color, and five command lines using the installed skin's social editor. Accept saves to the current character profile. Clear resets the draft, and closing discards changes.
Titanium now displays nearby casters’ spell and Bard song beginnings using installed text and the PC Spells, NPC Spells, Pet Spells and Bard Songs chat filters.
Show the skin’s compass and toggle it with Alt+D, the window menu or `press("compass")` in a script. The compass always follows the character’s true facing, even at low Sense Heading skill.
An opt-in particle trace shows decoded spell and actor effects, admission, attachment lookup, emitter definitions and mesh creation.
Titanium players answer inspections with an empty message by default. Inspect yourself to edit your message and close the report to save it for that character and server.
The Actions window displays ten pages of twelve named social buttons in the active skin's colors. Click to run, hold to put a social on the hotbar, or use the named script clicks.
Titanium plays positioned sounds for door, lift, bridge and trap transitions
using the installed sound bank, including supported local returns and stops.
Titanium plays spatial weapon swings, combat impacts, and installed creature
attack, pain, death and idle sounds. Sound Volume controls these voices.
Import a Titanium character's saved socials and their hotbar shortcuts on first use. Existing viewer settings take precedence.
Illusions and size changes now update visible characters in place, including your own. Face and equipment updates retain their existing model.
Titanium now draws received spell and level particle effects from the installed effect definitions and actor attachments.
Character selection shows the installed zone-unavailable message and keeps the refused character selected for another attempt.
Titanium holds spell, hotbutton, inventory, loot, merchant and coin-split actions while waiting for Begging or Pick Pockets replies.
Chat messages and the Options color picker use Titanium’s 86 built-in chat colors when no override is set. Saved colors continue to take precedence.
The Titanium Actions window releases Hide and Sneak when the server ends them. The chat shows the installed cancellation line for each active skill. Ability recovery and spell invisibility are preserved. If the server has already turned Sneak off when the cancellation arrives, only an active Hide produces a line.
Inventory right-click now uses the item on release. Hold the right button over the slot for more than 750 ms to inspect it. Alt+right-click no longer activates a click effect. Ctrl+right-click remains the client shortcut for linking an owned item in chat.
Titanium chat shows nearby fights and environmental damage with their installed wording and colors. The Others, Pet and Stun filters now control the corresponding local combat messages.
Titanium now shows camera shakes sent by the zone. Each shake briefly shifts the view without moving the character or changing the camera's aim.
On Titanium, corpses already present when you enter a zone can settle onto the floor when the server reports them above dry ground.
- Player corpses now use the coordinates the server reports at death, even
  when the dying player was moving between position updates. On Titanium,
  a grounded player's corpse placed in midair settles onto the floor below.
Titanium characters with an active Levitate effect settle slowly above the ground after an elevated placement. Ordinary falling resumes when levitation ends.
Fixed a Titanium movement issue where a character falling above a building could hang in midair on the back of a ceiling instead of landing on the roof below.
`/follow` can now follow a targeted living NPC on every server, using the normal follow movement and cancellation rules. This extends the original client's grouped-player-only command; player targets still require group membership.
Ordinary remote players on Titanium fall from rest when reported high above dry
ground with zero vertical speed. That zero no longer disables drawn gravity until
the next report. Flying, levitating and other explicit non-ground modes retain
their existing presentation, as do NPCs, carrier races and other client generations.
Flight appearance changes stop the new fall at its carried height even before
another position report; returning to ordinary gravity resumes from there.
Fixed Titanium autorun continuing after a locally submitted sit while the client waited for the posture update. Held movement input and received posture updates retain their existing behavior.
- Walking routes can cross short gaps in the navigation mesh where the ground
  supports the whole walk. Loading a distant door no longer restarts a completed route.
Every configurable QoL setting now has primary and alternate shortcuts under Options → Keyboard → UI. Both start unbound.
The window title now displays current and maximum mana using the same estimate and unknown markers as the HUD.
A scripted walk can step clear when the door it just opened swings into the character, then continue around the solid leaf.
The Load Skin window highlights the selected folder. Empty skinned hotbar slots use their matching slot backgrounds when the skin supplies them.
On Project 1999 and Titanium EQEmu, typed `/consider` and slash-bound buttons now request the selected target through the normal combat path. With no target, they show the installed client's local Consider prompt.
Correct trade accept addressing and peer-ready/reset handling. Titanium readiness appears on red/green names, keeps the Trade button's ordinary press behavior, clears on either side's content changes, and reports the partner's offered item in the installed wording. Preserve initial-offer and walked-away checks.
Bag windows show all ten places. Places past the bag's reported size have a red warning tint, changeable on the Colors tab, and work like the rest: on P99 and EQEmu items can be put in and taken out of them, as the original client allows with skins that name bag slots directly. TAKP and Quarm still keep to the bag's size. A bag the server sends with items past its size now shows instead of being dropped. Auto-inventory still uses only the bag's own places. Moving a bag keeps what its extra places hold on P99; EQEmu drops those items at the next zone, as with the original client, so empty them first there.
The scripted height-rise guard now measures upward movement over the preceding half-second on the current admission, so gradual climbs no longer accumulate from the point where the guard was armed.
A scripted walker stalled just before a short waypoint now checks whether an eligible door blocks the next part of the stride before replanning.
Named NPCs lose their leading server marker in Tracking and other displayed spawn names. Titanium reports when the six-minute Tracking timer expires.
Clicking the empty Titanium spell gem receiving an active memorization stays silent until the spell is installed.
Scripted walks seeking a detour around an open door now plan around its physical leaf, while later closed passages remain available.
- Scripted walks with an omitted height can follow a connected slope uphill or downhill.
Scripted walks follow grounded waypoint corners and finish turning toward the next leg before moving forward, keeping routes on narrow ramps and around low branches.
- Keep script HP guards armed across zones and check the destination's first
  real own-health update. The own-spawn entry placeholder is display data and
  no longer triggers a false low-HP abort after crossing a zone line.
- Keep an active Titanium memorization when an ordinary spell gem stands or
  starts a cast. A carried book spell stays on the cursor if a memorization is
  already active. Closing the spellbook cancels preparation before the next
  poll and preserves any already-submitted operation's server reply.
Titanium gem clicks report each locked attempt. The health percentage stays at zero below zero HP while the gauge draws its purple reserve, and current HP counts retain their sign.
Scripts can click the Main, Abilities, Combat and Socials tabs on the Actions window by name.
- Scripts can walk to a point on their current mesh floor, cross into a named zone, mark a Runbook item and stop on changes to HP, height, connection or popup state.
- Use `%Z` in a window title to show the full zone name.
Scripted walks wait for the turn before stepping onto a raised surface beside the route and replan when previously unloaded passage doors appear.
- Update the network library to avoid unnecessary retransmissions and keep the session open when canceling a Give.
- Customize the desktop window title with character, server, target and live character statistics.
Add an optional Walk Through Objects and Doors setting for player movement.
- Scripts can click End Find in the map and Actions windows. The window click target `actions` now opens or closes Actions, and `hotbar` selects the first hotbar.
- Type `/find <name>` to show a walkable route to a known, visible character in the current zone. End Find clears the map guide. This uses local zone geometry on every server.
Ordinary Titanium buttons show their tooltip after the pointer rests for half a second. A background script that waits or reports leaves physical hover in place, and skinned buttons show their held artwork during a press.
Standing still on a sloped dry floor now settles at one height, allowing a seated camp to finish after placement.
- The Actions window now switches between Invite and Follow using the waiting group invitation, disables unavailable group actions, and lets Walk and Run change the same pace as the keyboard toggle.
- On Titanium, walking on a ship no longer catches the lower edge of an exactly vertical panel during the headroom check. Downward-facing booms and sloping rigging can still block a stride.
Background script waits, observations and reports continue while the player holds a native key. Scripted input still waits its turn, and native takeover cancels active script-held controls.
A stationary character on dry ground keeps its accepted height when the floor calculation rounds to the adjacent float, avoiding repeated idle movement reports.
- Keep orbiting a melee target while turn or strafe is held after catching
  up to a target that moved farther away.
- Let automatic melee positioning face its target in a background window,
  including when a script holds a side key to orbit a moving target.
- Close the Titanium Give window when either participant moves out of range, while waiting for the server to return any offered items.
- Use the active skin's cursors for text and window controls, release mouse input on focus loss, and give pending loot priority when Escape is pressed.
- Let a flyer already intersecting an incline retrace its path while still blocking new solid contacts.
The login screen uses plain wording when the server disconnects the client. Logs retain the transport details.
Scripts can toggle the Combat Abilities window with `press("combat-abilities")`.
Add a per-character Keep Camping When Hit option for the normal camp countdown.
- Let Stay in Melee Range work under a running script and read a script's
  side keys in a background window. A script now stands positioning down
  only while it steers (holds a movement or turn key, faces the player,
  walks a route or holds a look), as a player's own input does; one that
  only attacks and waits leaves positioning be.
Titanium stops movement that would leave a known zone region. Players placed outside the region tree can fall from unsupported geometry. Crossing the zone’s lowest height triggers the admission’s underworld check and local safe-point return.

Movement resumes when the session refuses an underworld check. While the player remains below the same threshold, the client waits one second before checking again.
- Keep whether the player left the Raid, Map, Combat Abilities and Actions
  windows showing, per character, as the original does, and read it from
  the original's UI file for a character with nothing saved. The Actions
  window starts shown, as the original builds it.
- Keep the camera's glow, and with it its high dynamic range target, while
  Rich Lighting is on, through zone changes. Taking it away at each zone
  change switched the camera's target format under models still drawn,
  which could stop the client with a renderer error on zoning.
- Go back to the login screen, with the reason, when the server or the
  connection ends the session while the player is in the world, as the
  player's own disconnect does. The world view no longer stays frozen with
  a "Disconnected" badge. A run with no login screen keeps the badge.
Titanium riders can jump past NPC ship rigging and fall away from the underside of a sail. Decks and rigging still support landings from above.
- Outdoor scenes keep their nighttime darkening and reduced saturation with
  Rich Lighting glow enabled. The lights still glow at night.
- Split, count and log a zone's navigation mesh on its background task
  instead of on the frame that takes it, and free a zone's old mesh off the
  frame too. Splitting a large zone's mesh for the three walker sizes held
  one frame for about a quarter of a second after zoning, long enough for
  the session to refuse two movement requests as stale.
- Characters blend from one animation into the next instead of snapping to
  it, as the official client does: the new clip fades in over the old one
  in a straight line while the old one keeps playing, over 100 ms, or
  175 ms into standing (Titanium eqgame.exe 0x485eb7 and its table at
  0x692530; EQGraphicsDX9.dll 0x1003ac60). A change during a fade drops the
  older clip at once and fades the newer one out from where it had got to.
  Drawing only: which clip plays, and when, is unchanged. A character's
  first pose is drawn whole.
- The player's movement now runs as one function with no engine in it,
  `eq_client_movement::step(inputs, state, sender)` (architecture review
  2026-11-29, D1 step 4): the renderer's input system reads the engine,
  calls it and says what it hands back. The crate also takes the session
  worker's answer to a move (`Controls::answered`) and tracks the server's
  placements (`Placements`), which the renderer did before. No movement
  rule, log line or sent message changes.
- The first movement tests that run whole frames without the engine: a
  walk on a floor, a lift ride across a long frame, a walk off a boat that
  moved, auto-duck under a low ceiling, and melee positioning at a zone
  line.
- The root, keep away and nuke example checks its root by `target.moving` once the cast ends,
  instead of waiting for a landing line, and gives up after five roots that don't hold, so a
  target that wanders out of range no longer keeps it casting.
- The player's own movement decision now lives in a crate of its own,
  `eq-client-movement`, with no engine in it (architecture review 2026-11-29,
  D1 step 4). The renderer keeps the systems that read the engine and write
  back to it, and the movement tests that run through the engine. No movement
  rule, log line or sent message changes: the code moved as it was, the names
  the renderer reaches gained docs, and the switches only tests set sit behind
  the crate's `testing` feature. CI also builds and tests the crate alone,
  without the engine's derives.
- A jump animation that has started plays to its end. It was replaced by
  the run or the standing pose as soon as the upward speed fell under the
  picker's threshold, 0.1 s into a running jump and 0.17 s into a standing
  one. The original keeps a playing jump clip until it finishes and starts
  what the picker asks for after it, and does not start the clip again for
  a second jump inside it.
- The clips the original plays once (the two jumps, the crouch, sitting
  down, kneeling) end on their last frame, as the original's do. They ran
  one frame interval longer, 0.1 s for most models.
- `target.moving` now reads a target that walks or runs on servers that send no motion deltas,
  such as newer `EQEmu`: forward input counts as moving, as the drawn walk already does.
- The root, keep away and nuke example guards each reading with `known()`, so a kill between two
  lines ends the loop instead of stopping the run, and it waits for the target's root line
  rather than the caster's own.
- Another player's jump is drawn as a jump. The model goes on up and comes
  down under gravity from the vertical speed each report carries, where it
  dropped to the floor after one report, was put back up by the next and
  hung there until it was reported on the ground. Levitating, flying and
  swimming spawns are drawn as before.
- A spawn drawn falling between its reports stops where it comes into water
  or lava too deep to stand in. It used to be drawn falling on through to
  the bed, as when a player ran off a ledge into a pond.
- Scripts can follow a fight: `target.distance` is how far the target is and `target.moving`
  whether the server last reported it on the move, so a loop can tell a root has held.
- `seen_text("words")` and `wait_text("words", ms)` watch for a chat line, such as a spell
  landing or wearing off, that arrived since the run started or the last `forget_text()`;
  `chat.last` reads the newest line and stays private like the tell fields.
- `keep_away(range, ms)` backs away from the target while facing it.
- A jump or fall taken while running is drawn as an even arc. The physics
  move the height once every 50 ms step, and a running sample is walked in
  shorter pieces, so a piece with no step in it was drawn flat for two or
  three frames and the next one steep, several times a jump. Each step's
  height is now drawn over the 50 ms after the step, at the same times
  whatever the length of the samples, so the arc is drawn up to one step
  behind the simulation and never ahead of it. A sample that comes down
  through the air is also drawn when it is sent, like the rise before it,
  instead of a frame later when the local worker answers. Drawing only:
  the positions sent, their times and the physics are unchanged.
- The movement input system's fourteen phases no longer touch the engine.
  The system reads the engine once a frame into a plain record (keys,
  camera, clock, world, options, mouse), hands the phases a plain set of
  writes, and writes the lines they said to the chat after the last one.
  They send through `eq_client_core::outbox::Sender`, which the outbox
  implements, and read the keys as
  `eq_client_core::movement::keys::Keyboard`. No behavior change is
  intended.
- Scripts can name inventory places from 1: `click("pack", 1)` to `click("pack", 8)` for the
  carried pack slots, and `click("bag", pack, cell)` for cell 1 to 10 of the bag in a pack slot.
- Action arguments can be int expressions, such as `click("bag", 2, i + 1)` in a loop; they are
  put together and checked when the action runs.
- New script readings: `item_name(pack[, cell])`, `item_count(pack[, cell])`, `is_bag(pack)`,
  `bag_size(pack)`, `bag_open(pack)`, `cursor.name`, `cursor.count` and `inventory.open`.
- The last two phases of the movement input system are their own files
  of small functions: the sample a step proposes (`motion/propose.rs`)
  and building and sending it, with what a sent sample leaves behind
  (`motion/send.rs`). The system itself is now only the fourteen phase
  calls. No behavior change is intended.
- Four more phases of the movement input system are their own files of
  small functions: the surface run's plan and a swimmer's step
  (`motion/wet.rs`), the walk's physics and the sample with nothing to
  move (`motion/idle.rs`), the jump, the shoreline plan and a script's
  consent to a drop (`motion/launch.rs`), and where the step lands
  (`motion/land.rs`). No behavior change is intended.
- One more phase of the movement input system is its own file of small
  functions: what leads a sample in place of the keys, following and melee
  positioning, and what holds it still (`motion/lead.rs`). No behavior
  change is intended.
- Two more phases of the movement input system are their own files of
  small functions: the body a sample moves, the world it meets and where
  the carriers left it (`motion/place.rs`), and the time the sample covers,
  the mouse's part of its heading and what the keys ask (`motion/aim.rs`).
  The system now borrows its two parameter sets. No behavior change is
  intended.
- Three more phases of the movement input system are their own files of
  small functions: reading the keys and turning the player
  (`motion/steer.rs`), the swim and ground frame producers
  (`motion/frames.rs`), and the gates a sample passes (`motion/gate.rs`).
  No behavior change is intended. A test helper for the control files no
  longer lets two tests take the same temporary folder.
- The movement input system takes its parameters as two sets, what it reads
  and what it changes, and its first two phases are their own files of small
  functions: the gates a frame passes before any key is read
  (`motion/enter.rs`), and what it settles before it reads the keys for a
  move (`motion/ready.rs`). No behavior change is intended.
- Group the movement system's 88 state fields (`Controls`) into nine parts
  by what each serves: what the session grants, the player's choices, the
  turn in hand, jumping and falling, the water, the lift or boat, the samples
  sent, what is drawn between samples, and the tests' own switches. No
  behavior change is intended.
- Move the last four decisions the movement system made in place into
  `eq_client_core::movement::frame`, with tests: whether the body is in the
  air (`airborne`, with `unsupported`), whether a jump takes off
  (`launches`), whether a step refused for headroom arms the automatic duck
  (`arms_auto_duck`), and whether a script's step is refused for its drop
  (`script_drop_refusal`). The ducked trial and the drop forecast stay in
  the renderer, which hands them over to be run only when a rule needs
  them. No behavior change is intended.
- Add **Ignore Roots**, an opt-in setting in the QoL page's Dangerous section
  (off by default, only where the session offers gameplay departures). While
  it is on, the movement inputs leave a root out, so the player keeps moving
  at the speed their other effects give them; a snare still slows them and the
  Run a Little Faster cap still holds. The server still roots the player and
  may notice.
- Every system that holds the outbox now takes it as a writer, so Bevy
  knows the commands it queues and never runs two such systems at once,
  whatever order the schedule leaves open. A lock that an earlier panic
  poisoned is now handled one way everywhere: its value is used as it was
  left, with one warning in the log. Before, some places stopped working in
  silence (the session's news was no longer applied, refusals were no
  longer shown), some answered "Too many requests at once" and some
  stopped the client. Nothing changes in play unless a panic has happened.
- Read each WLD file once. libeq's model view is now made from the parsed
  document and returns an error where it used to panic, so zones, object
  models, boats, items and character models stop parsing every file twice,
  and the zone and actor reads no longer run inside a panic guard. A world
  file whose mesh names faces or a material it does not hold is refused with
  "could not parse WLD data" and the reader's reason, where the guard used
  to report that the zone reader stopped. The EQG zone reader keeps its
  guard. Pins libeq at `a789dd63`.
- Read the real clock in one place in the client's own systems: a system
  takes a clock parameter and hands the time on to what it calls, so a test
  can set the time instead of sleeping. Nothing changes in play. Pins
  eq-network at `19c39ce0`, whose session features take the time of the step
  they run in the same way.
- Keep the session when the server's client generation cannot carry a
  command: the command is refused in words and the next one goes on, where
  it used to end the session. Pins eq-network at `c4d96940`, which tells a
  refused command from the end of a session throughout, reads every decoder
  and encoder with bounds checks, and returns a typed error from a run. The
  client now matches on that error for the words it shows when a session
  ends, instead of asking the error what it once was.
- Fix the once-a-frame wake of the zone session, which never reached its
  connection, so a request still waited for a packet or up to 50 ms. Pins
  eq-network at `fcd8cf2b`: the boxed connection now passes the wake on, and
  a session that cannot be woken says so in its diagnostics. This is where
  position updates start to leave on the frame's cadence. The pin also
  brings record reads through the bounds-checked reader for the remaining
  decoders.
- Wake the zone session once a frame, after the frame's requests are queued
  (architecture review 2026-11-29, F1). The session used to look at its
  queue only when a packet arrived or 50 ms passed, so in a quiet zone a
  request, and the position the session sends on its own timers, could leave
  up to 50 ms late. This changes when position updates are sent, never what
  they hold. With no frames the session keeps its 50 ms pace. Pins eq-network
  at `94b22fa3`, which also keeps one receive buffer per connection, adds a
  "Zone loop" line to the 30-second diagnostic, and reads record fields
  through one bounds-checked reader.
- Move every inline test module of 300 lines or more to a file of its own
  beside its parent, as `<parent>/<name>.rs` (architecture review 2026-11-29,
  R3): 94 modules, about 78,900 lines. The tests themselves are unchanged.
- The local control exchange's request protocol, its fixed files and the
  checklist model join the script language in `eq-client-script`; the receiver
  and the checklist window stay in the renderer. The docs gain a crate map
  with what each crate may depend on. No behavior change is intended.
- The script language (parser and steps, compiler, expressions, the run loop,
  programs and run status) and the workbench's documents, breakpoints and
  syntax colors now live in a new crate, `eq-client-script`, which the
  renderer uses. It depends on `eq-client-core` and three small Bevy crates
  only. No behavior change is intended.
- The Leadership window buys like the Titanium one, so a double-click no longer
  buys twice (claude-492). Every leadership ability keeps a fixed row showing
  its rank as "rank/max" and the next cost, or "--" at the top rank; abilities
  you can't buy yet, including Delegate Mark NPC before Mark NPC, stay listed
  in grey. Clicking a row only selects it, and the Purchase button buys a rank
  of the selected row. The button is off while a purchase is out, so the
  second click of a double-click is dropped, with or without Fast Leadership
  Purchase. The points and status lines sit in a fixed area above the rows.
  The Alternate Advancement (Train) and Adventure Merchant (Purchase) windows
  select and buy the same way.
The script language no longer reaches into the renderer for its click names,
window names, text limits or queued steps, and it reads client fields through
one `Observe` trait that the renderer's reader implements. This prepares
moving the language to its own crate. No behavior change is intended.
- Fix movement freezing after a run speed change mid-session (Spirit of Wolf,
  snare, bard songs, root and its end), where every step snapped back until a
  relog. Repins eq-network to the fix, which measures a step across the change
  at each speed over its own span.
- Keep rain and snow out of buildings: a drop under a roof, or any other
  surface between it and the top of its fall, is not drawn, so precipitation
  stops on roofs and overhangs as the original's drops do.
- Keep which windows are showing per character between runs, as the
  official client keeps each window's `Show` (Titanium eqgame.exe 0x5a2660,
  0x5a1cd0): the player, target, group, pet, effects and short effects
  windows, the spell gems and the hotbar. A character new to this client
  starts as the installed client's `UI_<character>_<world>.ini` last left
  them. Before, a hidden window came back on the next run and one
  character's choices carried over to the next in the same run.
- Pet Info is the player's to show and close with or without a pet, as its
  key does in the official client (0x4619cd, command 0xa8). With Pet Window
  Popup on, a new pet shows it and the pet's loss closes it (0x5422b5); with
  it off neither does anything. Before, it could not be shown without a pet,
  and hiding it lasted through the next pet.
- Move more of a movement frame's decisions into
  `eq_client_core::movement::frame` as functions of plain facts, with tests:
  whether a guide's goal or the keys turn the facing (`follows_guidance`,
  `owns_key_turn`), whether the display catches up to a released key now
  (`released`, with `ordinary_ground`), whether the body is known to be out
  of swimming water (`out_of_swim`), whether the frame sends no move at all
  (`idles`), and whether a diagonal goes as one combined step
  (`combines_diagonal`). No behavior change is intended.
- Let ten more features register themselves as plugins: the buff windows,
  the chat log and trace lines, the window mode, character creation, the
  speed inputs' report, the logical arrow keys, the tooltip, the coins, the
  world's clicks, and the report windows' typing. Each keeps its systems in
  their order and names the systems it sits between, so the order of the
  frame is the same. No behavior change is intended.
  The arrow keys' plugin starts their state itself, and the test that runs
  every feature's plugin in one app now gives its app the keyboard's
  messages and the creation preview the program is always built with.
- Four more parts of the client's world own their fields: the offered
  transfer, the server's last placement in the same zone and the pads the
  client crossed by itself (`world::transfers::Transfers`); the session's
  motion grant, the speed inputs it asked for and took, and the movement
  worker's last word on the options (`world::moving::Moving`); the ability
  timers and the server type's offer (`world::abilities::Abilities`); and
  the spellbook, its change in flight and the memorization gauge
  (`world::spellbook::Spellbook`). The world's public readers are
  unchanged. No behavior change is intended.
- Move more of a movement frame's decisions into
  `eq_client_core::movement::frame` as functions of plain facts, with tests:
  whether the display may catch up to a released key (`release_safe`),
  whether the established swim frames go on without the keys
  (`passive_swim`), whether the swim frames run a frame (`swim_frame`), and
  whether a boat or a lift, liquid support or a door's release serves the
  player this frame (`follows_carriers`, `walks_on_liquid`,
  `releases_doors`). No behavior change is intended.
- Let eight more features register themselves as plugins: the server's
  dialogs, the animated textures, the daylight, Rich Lighting, the spell
  effects, the sounds, the zone's audio and the name tags. Each keeps its
  systems in their order and names the systems it sits between, so the
  order of the frame is the same. The scene's and the sound's plugins are
  registered together in `systems::scene`. No behavior change is intended.
  One order from the batch before is new and stays: typed casts and corpse
  openings (`cast_loot::run`) now always run before the melody
  (`hud::melody::melody`) in a frame, where the two had no order between
  them and only both followed `hud::actions`.
- Two more parts of the client's world own their fields: the world
  server's rules that stay across admissions (`world::ruleset::Ruleset`:
  the player-versus-player ruleset, language zero's name selector, the
  listener garble, the name generator, the petition window and the
  expansions), and the admission's zone with what its header said
  (`world::place::Place`: its name and number, the clips, gravity, heights
  and the classic model scale flag). The world's public readers are
  unchanged. No behavior change is intended.
- Six more features own their part of the client's world: the player's own
  stun and unconsciousness (`world::control::Control`), the chat server's
  channels and link (`world::channels::Channels`), the login server's
  worlds, the world server's characters and its answers to a creation or a
  name (`world::login::Login`), corpse auto-consent
  (`world::corpse_consent::AutoConsent`), the server's answers to an assist
  (`world::assist::Assist`), and the player's own death, its threshold and
  a bleed-out not yet reported (`world::dying::Dying`). The world's public
  readers are unchanged. No behavior change is intended.
- Move the decisions about the sample a movement frame sends into
  `eq_client_core::movement::frame` as functions of plain facts, with tests:
  whether a follow steps, ends or waits (`follow_turn`), whether the
  candidate's headroom is tested (`probes_headroom`), whether the sent
  heading takes the facing at once (`heading_snaps`), whether a boat's deck
  is looked for under the landing (`probes_carrier_floor`), where the
  sample's vertical speed comes from (`vertical_speed`), whether its path is
  kept as a dry pose (`dry_pose`), whether the swim's recorded controls go
  with it (`owned_swim`), where its budget starts (`budgets_from_now`),
  whether a ducked player's return to standing is asked for
  (`automatic_return`), what the water does to a fall and to the wet
  velocity (`water_ends_fall`, `wet_carry`), how its yaw was chosen
  (`sent_yaw`, with `SentYaw` now in core), whether it moved the player
  (`sample_moves`), and whether it is drawn before its answer (`previews`,
  `own_ground_step`). No behavior change is intended.
- Let six more features register themselves as plugins: the own-HP report,
  the poison wait's report, the emotes, the disciplines, the typed casts and
  corpse openings, and the precipitation. Each kept a place between two
  systems of the frame's listing, and its plugin names those two neighbours,
  so the order of the frame is the same. No behavior change is intended.
- Let four features own their part of the client's world (architecture
  review 2026-11-29, D2): the guild's names, members, refusal and
  invitations are `world::guild::Guild`, the raid with its invitation and
  news on the way is `world::raid::Raids`, the group with its invitation
  and join on the way is `world::group::Groups`, and the camp under way
  with where it ends and how the last one ended is
  `world::camping::Camping`. Each applies its own news
  (`self.guild.apply(update, player)`), and the world's fields for them are
  one each. The world's readers are unchanged. No behavior change.
- Let two more features own their part of the client's world (architecture
  review 2026-11-29, D2). The questions that wait for the player's consent
  are `world::consents::Consents`: the offered resurrection and translocate,
  the duel's challenge, the session's last closing and the last refusal.
  The server's open dialog and the last one's serial are
  `world::popup::Popup`. The offers' refused answers go through the
  reducer's one admission check like every other group (`offer_answer`); a
  refused sacrifice is still only counted in the gap file, whatever its
  admission. No behavior change.
- Check the admission once for every answer group in the client's reducer
  but the offers. The 15 groups whose answers each compared the session
  for themselves now go through the same check as the rest, and their
  helpers lose the session they compared; an answer that also asked for a
  connected world or a living player still asks for it. An answer to an
  earlier admission is marked ignored in every group: the liquid revision,
  a closed popup, a refused inspection, the boat's control state and
  arrival, and the sight of the invisible said nothing of one before, and
  changed nothing then as now.
- Read a settings file once more when Windows refuses the first read at the
  moment another running client replaces the file. Before, the refusal was
  taken for a missing or unreadable file, so a character could start from
  defaults and later save them over its own settings.
- Decide whether the turn keys are read and may turn the player, and
  whether melee positioning steers them, in
  `eq-client-core::movement::frame` as tested functions of plain facts
  (`turn_keys`, `melee_steering`). The player's state that holds
  positioning still is one set of facts (`MeleeStateFacts`,
  `melee_state_holds`) shared by both of its decisions. `motion::input`
  applies the verdicts. No behavior change.
- Decide who moves the player in a fight, whether a frame follows and tries
  clear surface motion, and whether the ground frame runs it, in
  `eq-client-core::movement::frame` as tested functions of plain facts
  (`breaks_hold`, `manual`, `melee_context_holds`, `melee_turn`,
  `orbit_input_paused`, `surface_input`, `surface_continues`,
  `surface_eligible`, `ground_frame`). `motion::input` applies the verdicts.
  No behavior change.
- Hand every other answer group to a function of its own
  (architecture review 2026-11-29, D2): the reducer's arms for 15 more
  groups move to `world::answers` as they were, each answer keeping the
  admission check it had, so the reducer's table is one call per group.
  `OfferAnswer` stays in the reducer, where one of its answers is not read.
  No behavior change.
- Check an answer group's admission once (architecture review 2026-11-29,
  D2): the reducer hands 21 groups whole to one function each in
  `world::answers`, which checks the admission and then reads the answer.
  These are the groups whose answers all applied the same rule, the current
  session's admission or the update is marked ignored, so no behavior
  changes. The other groups keep their per-answer checks for now.
- Read the session's admission-bound events through eq-network's admitted
  answer groups (architecture review 2026-11-29, D2): 92 events that each
  carried a session admission now arrive as one of 41 feature answers under
  one admission. Each event is still checked by the rule it had. No behavior
  change is intended.
- Send the last admission-bound commands through eq-network's stamped groups
  (architecture review 2026-11-29, D2): item use, inventory moves, cursor
  drops and destructions as inventory commands, the ranged attack as a combat
  command, buff cancellation as a buff command, and the three movement frames
  as step commands. A movement sample still carries the time it was taken,
  now on its stamp. No behavior change is intended.
- Send ten more families of commands through eq-network's stamped groups
  (architecture review 2026-11-29, D2): admission-bound chat, item links,
  reading and picking up, the client's own life reports, fall and liquid
  damage, abilities with tracking and training, the resurrection and popup
  answers, vessel control, pet orders, point purchases and dropping
  invisibility. A command built where the outbox hands out a stamp now uses
  that stamp as it is. No behavior change is intended.
- Send nine more families of commands through eq-network's stamped groups
  (architecture review 2026-11-29, D2): the character's server settings,
  fights, targets, posture and jumps, zone arrivals and boundaries, camping
  and leaving at once, food and drink, doors and the host's motion reports.
  A command built where the outbox hands out a stamp now uses that stamp as
  it is. No behavior change is intended.
- Send merchant, trade, coin, duel, inspect, who, title and surname,
  casting, tradeskill container, poison and consent commands through
  eq-network's stamped command groups, following the earlier families.
  `eq_client_core` re-exports `bazaar`, `CastCommand`, `names::NameCommand`
  and `who::WhoCommand`. A command made where a stamp is already in hand
  uses that stamp. No behavior change.
- Decide whether the player may swim and whether a wade at a shoreline goes
  on, whether a frame's moves are the player's own where lava is concerned,
  and what a press of the jump key does, in
  `eq-client-core::movement::frame` as tested functions of plain facts
  (`water`, `own_moves`, `jump`). `motion::input` applies the verdicts. No
  behavior change.
- Show and close the Group window with its key (Alt+P) and its Windows menu
  entry in every group state, as the official client does (eqgame.exe
  0x4619cd, key command 0x98). Pressing the key before a group formed used
  to keep the window hidden once the group came. Neither a group nor an
  invitation opens or closes the window any more: it starts open, as the
  official client builds it (0x50c35a), and stays as the player left it.
  Still open against the official client: the window's open state is not
  saved between runs, and the server's window messages that show or hide it
  are not handled.
- Let six more features register themselves as plugins in the frame's slots:
  the map, pet, report, purchase and combat ability windows and the line a
  refused `/ttell` says. The map's, the purchases' and the report windows'
  state moves with them. Their systems that follow a named system (the
  map's search box and frame, the report windows' typing, the presses that
  share the ability picker) keep their places in the listing. No behavior
  change is intended. A test runs every feature's plugin together and
  watches the group window through a group's news.
- Send guild, group, corpse, spellbook, alternate advancement, listing, loot,
  social and report commands through eq-network's stamped command groups
  (`ClientCommand::Guild(stamp.on(GuildCommand::..))` and so on), following
  the raid commands. `eq_client_core` re-exports `SpellbookCommand` and
  `alternate_advancement::AdvancementCommand`. No behavior change.
- Decide whose the movement keys are, what the player's posture allows, who
  steers (a script's facing, guidance or turn keys, or the mouse), and the
  heading the mouse holds, in `eq-client-core::movement::frame` as tested
  functions of plain facts (`keys`, `posture`, `steering`, `mouse_heading`,
  `mouse_turn`, `arc`). `motion::input` applies the verdicts. No behavior
  change.
- Let seventeen more features register themselves as plugins in the frame's
  slots instead of lines in the central listing: `/who`, `/loc` and its kin,
  `/motd`, the report lines, `/fastdrop`, `/yell` and its kin, `/shield`,
  `/hidecorpses`, the chat channels, the spoken language, the contact lists,
  sharing, `/surname`, and the give, group, guild and skills windows. No
  behavior change is intended; each keeps the order it had inside its own
  chain, and systems in one slot were already unordered among themselves.
- Send raid commands through eq-network's stamped command group
  (`ClientCommand::Raid(stamp.on(RaidCommand::..))`) and read the raid refusal
  from its admitted answer. The outbox's `Stamp` is now eq-network's own
  `stamp::Stamp`, re-exported as `eq_client_core::stamp`. No behavior change.
- Decide whether a movement frame runs, and the autorun latch after a frame's
  presses, in `eq-client-core::movement::frame` as tested functions of plain
  facts. `motion::input` applies the verdicts. No behavior change.
- Let a window register itself: the raid, reading, tracking, tradeskill and
  training windows are plugins that add their own state and systems to named
  slots of the frame (`systems::Slot`) instead of lines in the central
  listing. A test builds the frame's schedule with every plugin. No behavior
  change is intended; systems in one slot were already unordered among
  themselves.
- The line between a chat or tell window's lines and its input box now runs
  across the window's whole width, meeting the frame on both sides, instead of
  stopping at the input box's inset.
Clicking an overlapping tell window selects its conversation and restores its draft. Script reports show the selected tell recipient before a reply is sent.
Clicking a tell window's input selects that conversation for the next reply,
including when the mouse button is pressed and released in one frame.
Titanium music regions now play MP3s selected by the installed `mp3index.txt`. These tracks follow the Music Volume, Environment Sounds and Combat Music controls.
Titanium's Player particle options now apply to supported skeletal EQG bodies and equipment as well as rigid held items. Authored attack, cast and movement effects follow their posed attachment and stop emitting on their own schedule.
Added interactive Titanium AA, Adventure Merchant, and Leadership purchases with per-character confirmation preferences and server-reported offers and results.
General Options now controls individual tell windows, target-click help and window context menus. Load UI Skin can restore authored window placements.
Bind the stock Windows Display and Advanced controls for gamma, actor detail
and clipping, shadows, sky and water reflections. General's font selector
applies installed families with Accept. Loading Screen selects artwork or a
blank cover.
- **Player particles.** Titanium's actor particle settings now control steady effects authored on compatible installed EQG held items. The effects follow the item's hand or shield transform and stop when it is removed. Skeletal EQG effects and animation triggers remain pending.
- **Audio.** The Titanium Combat Music option and `/combatmusic` now play an installed combat theme while auto-attack is on. Music Volume controls the theme, and zone music returns when auto-attack ends. The saved Sound Realism slider adjusts room reflections on world sounds independently of Sound Volume.
- Add Player Trade, Receive Guild Invites and Join General Channels on
  Titanium's General Options page. The client keeps these choices by character.
- Show the server profile's group, raid and guild corpse auto-consent settings
  on Titanium EQEmu and send scoped preference requests when changed.
Better Water, Rich Lighting and Floating Combat Text start enabled. Saved choices still apply.
Fix color picker clicks and dismissal, compact the Quality of Life tab, and bind the Load UI Skin dialog to installed skins.
Fly Mode combines forward or backward travel with strafing. Horizontal flight follows rising walkable ground and holds altitude over descending ground.
Bind supported native Options controls, including item destruction, auto-duck, presence, fullscreen, window fading, key defaults, filters and colors. Add client settings to matching skin pages with colored asterisks.
Options → Colors lists chat and floating combat text colors. Click a swatch to edit its hue, shade or hex value. Click outside to close the picker. Existing character colors carry over.
- Walking out of the water on the bottom switches from the swim to the walk
  as soon as the body's middle is out of the water. The original lets a
  playing swim go on until the soles are dry, which we treat as a bug. A
  swimmer bobbing at the surface with no floor under the soles keeps the
  swim (6.673).
- A swimmer only sinking, with no stroke of their own, slides down a sloped
  bottom again; only a stroke's slide is held to the ground travel it asked
  for (6.673).
- The surface swim clock logs why it declined a stroke for its context
  (the changed part of the collision context, moved feet, or an ordinary
  velocity still owed its water clamp), for the surface uptilt study.
- Swimming forward while looking down into the sea floor no longer stutters
  to a stop: the floor slide redirects what the stroke had left without
  turning the blocked downward share into extra ground speed past the cap.
- Strafing underwater while turning with the mouse is no longer refused as
  backing up, near the bottom, after walking in from the shore, or after any
  hand-back from the replayed controller: eq-network now counts the water's
  momentum in that check (6.673).
- Swimming forward at the surface with an uptilt keeps its pace while mobs
  nearby move. The surface clock no longer stops each time a spawn's
  placement changes: every stroke still checks its collision against the
  current placements and stops on any contact (6.673).
The mouse uses the active skin's arrow. Switching to another window leaves a visible cursor and its carried item at the last pointer position inside the game.
- Keep continuous underwater mouse turns and strafes working across an idle focus change or a long render frame. Explain why a listed corpse item cannot be looted while the cursor holds another item.
- Keep underwater strafing responsive after a scripted turn on Titanium and
  measure a retreating melee target's speed between position updates.
- Show held items above tool windows and display the item name and quantity
  when icon art is missing. Explain when a held item blocks looting or
  creating a script hotbutton.
- Keep a requested script pause visible when the client regains focus.
- Update the player and development guides for spell reuse, chat limits, skin controls and Windows validation.
### Fixed

- P99 gem clicks, hotkeys and script input use an inclusive early-start reuse
  boundary: a spell with 10 seconds of reuse and a 4-second effective cast
  can start again 6 seconds after its previous completion. Another spell
  starts no artificial global recovery or ten-second reuse wait for it;
  actual pending/casting ownership and received category restrictions remain.
  An eligible gem immediately looks ready in both spell bars.
- Titanium gem artwork dims during its applicable wait. The installed skin
  keeps its background, holder, highlight and icon geometry; fallback gems
  also dim. Clicking an unready gem keeps its usual warning. Other server
  policies retain their existing timing rules, separately from cast progress.
Scripted destination walks continue during chat entry, UI clicks and camera-only input. Character movement keys or captured character steering interrupt the walk using the same movement-input classification as melee positioning.
Skip NO DROP confirmation on your own corpse even when its record uses the other corpse kind, for both loot destinations and script forms. Allow targeting either corpse kind for Titanium corpse commands, and pull a single own corpse without selecting it first. Multiple own corpses still require a target.
Extend Stay in Melee Range with target-relative strafe/turn orbit and an independent RMB camera while locked. Forward/back and autorun deliberately release follow; explicit attack-on, a new target choice or toggling the setting rearms it. Jump and existing context/input gates suspend. Native and authored held keys share ordinary current movement limits, and scripts can read controller state separately from server outcomes.
- The Map now labels its tracked-name outline switch explicitly. Options > QoL also controls the same saved per-character setting.
Keep right-click loot bound to the original cell when another cell remains hovered, and prefer the control a script actually presses. Pending requests, empty-cursor checks and NO DROP confirmation still apply.
Route and scripted-walk guidance turn through the normal keyboard-facing owner,
including its ramp and race caps, instead of snapping the camera at waypoints.
Forward travel follows the facing reached during the turn. Melee and orbit
guidance share that facing budget. Explicit camera-only `face()` retains its view
behavior; `face(heading)` uses its documented ordinary turn rate.
Options now shows a color field, hue strip, editable hex value and preview for each combat text color. Existing character colors and scripted channel controls carry over.
- Refuse a coordinate walk before travelling when its requested height has no
  supporting floor. A supported destination missing from the navigation mesh
  can still use grid search.
- Keep scripted walks and chases from leaving a ledge for a damaging or unknown
  fall. Chase keeps direct movement on safe ground and looks for a safe route
  when needed, preserving usable platforms and ramps. `with_drops(True)` allows
  known damaging descents for that run; `with_drops(False)` restores the default.
  Consent keeps normal collision, landing, and session checks in force.
Keeps held swimming controls and facing with the physical frame that produced
motion, including earned carry while turning or releasing a key. Qualified
submerged floor movement is independently replayed against the retained body and
collision scene before acceptance; refused movement is never drawn. Unknown
entry or unsupported scene state keeps the existing movement checks and limits.
Fix Stay in Melee Range failing to approach a target on dry ground after standing idle. Positioning continues with the window in the background, releases native holds on focus loss, and closes farther inside estimated reach at ordinary run speed to catch moving targets. Typing, questions, casting, manual movement, mouse look and scripts retain priority.
- Titanium spell-damage records use installed role-specific impact descriptions and native range/chat-filter gates. Received server numeric lines remain independent; the client no longer adds string434 for kind231.
- Titanium self-melee lines use the installed reflexive word. Each delivered damage record still produces its own eligible row.
Server dialogs such as Entity Info can be moved by their title bar and resized
from their edges and corners. Content scrolls within the resized window. The
rectangle is retained for later dialogs during the UI session; like Titanium's
LargeDialogWindow, it is not saved between client runs.
### Added

- Saved `.eqscript` files can be placed on a character's normal hotbar from
  the Scripts window's Hotbutton control. Existing slot drag, swap, pages and
  assigned hotkeys apply. Click or press the assigned key to start, pause or
  resume; right-click to stop while keeping the binding.
- Script hotbuttons show their actual runner state, including a distinct
  paused label and ordinary-button color. Completion, failure and external
  stop clear the latch. Controls are scoped to the execution they started,
  and loading a file cannot replace an unrelated run. Existing script input
  policies and pause/stop cleanup are preserved.
Use the installed no-value wording in a merchant's accepted zero-value sale line.
- `/cast 1` through `/cast 8` use the ordinary gem handler from chat, socials,
  hotbuttons and script slash steps. Gem 9 remains unsupported.
- `/loot` opens only the selected corpse through ordinary looting, without
  choosing a nearby corpse, taking all items or toggling an open window closed.
- Titanium casting gauges count down remaining time, including the cast gauge
  embedded in Velious's target window. Their visual timer expires independently
  of server-confirmed casting state. Other gauges and dialects keep their rules.
- Keep a killing spell's particles attached to the same actor through the
  corpse redraw, preserving their remaining lifetime. Floor effects stay at
  their impact point, and missing or removed models cannot leave frozen meshes.
  On actual despawn, stopping emission and draining existing particles is an
  inferred fallback; native graphics-DLL destruction behavior is unverified.
Name looted coin denominations in full, preserving their reported counts and native US punctuation.
Match loot-window buttons in both window styles: left click takes to cursor, right click asks for inventory placement, retaining the choice through confirmation.
- Stop a mesh-enabled scripted walk with a readable reason when no navigation
  profile fits the body's size and headroom. Explicit grid-only walking remains
  available through `--no-navmesh`.
- Private testers can opt in with `eq_client_render::damage_lines=trace` to correlate decoded Damage, Chat and ServerMessage updates with the history IDs they insert. The trace records numeric damage and message IDs without chat bodies or packet payloads. Pair it with `eq_client_render::chat_lines=trace` for finalized line text.
- Diagnostic update ordinals identify viewer updates, not wire packets; repeated identical hits remain separate.
Allow otherwise eligible items with a zero sale quote to reach the merchant, then wait for the server's result.
- Resolve scripted exits selected by destination zone through the current
  admission's received boundary-reference map, and replan if that map changes.
- Select navigation profiles using drawn size, actual capsule height and native
  standing room independently, so a fitting body can use ordinary covered
  doorways without weakening headroom, door eligibility or exact-floor checks.
- Apply each submitted Titanium environmental damage delta to the previously
  clamped stored HP, keeping the raw receipt, stored base and cumulative
  submitted damage separate in the HP report and unconscious-state count.
- On Titanium, stop keyboard turning when the turn key is released, including on boats, while retaining forward and backward travel and ordinary movement reporting.
- Keep the selected sale slot highlighted, show Titanium sale quotes before selling, and print the native sale line after a matching received result.
- Floating combat text has a subtle surrounding outline and per-character RGB
  sliders on the QoL page, also available through script slider clicks. Its size,
  rise, lifetime, original colors and default-off setting are unchanged.
- Run Speed leads the QoL Dangerous section so added checkboxes cannot push its
  track into a wrapped trailing cell. It remains visible after four wheel lines
  in the default Options window with wrapped tabs; colors scroll below the section.
### Fixed

- Server dialogs retain STML colors and table cell boundaries, including
  `tbody`, `thead`, `tfoot`, and spanning cells. Color closes restore the
  previous color. Unknown opening tags remain literal and unknown closing
  tags are ignored, following the verified native reader.
- Unsupported popup formatting and table attributes are recorded in the gap
  log using tag/attribute names without body text or attribute values. Links
  remain inert. Table columns share the available width and text wraps inside
  cells. This sizing is an approximation; native width/height solving and
  border/background drawing remain unverified.
### Fixed

- Scripted walks wait for the current zone's navigation mesh to load or build, report failed or incomplete coverage, and discard routes on a zone or admission change.

### Added

- `walk_to` routes to EQ coordinates without a target; `walk_exit` chooses reachable floor in an authored zone line. Both check the destination floor and use ordinary collision and usable-door interaction.
- Include the posture owner's accepted HP basis alongside the host's computed
  basis in script reports, distinguishing provisional input holds from an
  accepted unconscious/recovery update.
- Scripted walks can join nearby mesh islands through modeled usable doors,
  after checking each direction with the ordinary collision walk. They
  approach and use the door, waiting for its collider to clear before moving
  through. A refusal removes the connection; walls and missing ground stay
  blocked. Ordinary Titanium sliding passages now use their drawn completion
  for the same wait as hinged doors. Lifts and unknown mechanisms stay blocked.
- Restore both dry and wet motion state when an ordinary water-entry proposal
  is refused or discarded, including entry without a fall controller. This
  transaction fix does not establish a new swim-continuity anchor (6.673).
- Preserve an actually observed, untouched swim reset while its grant and
  receipt are delayed. Input passes alone no longer consume it; real model
  calls and submitted motion still revoke it. No ordinary-entry anchor is
  inferred (6.673).
- Reopen Training for a fresh offer from the same guildmaster, including close/reopen events received between frames. Document native repeat-practice balances and same-trainer reopening without zoning.
- Added Stay in Melee Range, an optional QoL setting, off by default. While auto-attack is requested, it faces the current target and approaches ordinary melee reach on clear ground. Manual input takes priority; it stops at obstacles and never selects a target or starts attacking.
- Added opt-in diagnostics for blocked melee approaches and capped assisted walking by the ordinary run grant.
- Assisted approaches refuse mapped zone-line triggers and loaded carrier floors while leaving manual crossing available.
- Resize the map from edges and corners, retaining the live canvas, clipping,
  navigation and saved window size in installed skins and the plain fallback.
- Titanium requests closure once when its native range check finds the corpse too far away, retaining the loot window until the server closes it.
- Ordinary forward running on verified walkable static dry ground now accelerates and glides from frame-observed input, removing the extra projected movement after a short tap without increasing position-report cadence.
- Hold the right mouse button over the character-select preview to orbit the
  camera horizontally and vertically, using the saved mouse sensitivity and
  inversion. The character stays facing the same way. Release, Escape, focus
  loss or a selection change ends the drag; presses over controls stay with UI.
- Show Titanium unconscious HP with the signed purple reserve gauge, hold
  voluntary movement and posture input, and follow the network posture owner's
  lie/recovery transitions. Keep raw HP, counted equipment, submitted local
  damage, unknown inputs and authoritative death separate.
- Apply Titanium's per-gem post-memorize and refresh clocks, shared recovery
  and provisional cast locks through gem clicks, hotkeys and script input
  (6.677). Ordinary gem readiness uses full recast minus received reductions,
  independently of server cast completion. Memorize confirmation locks only
  its destination gem for recast plus one second.
- Use one worker-owned poll-driven memorization countdown for the book gauge
  and request readiness (6.681), with received level and Meditate and installed
  class level. Missing precise inputs retain labeled approximate timing,
  including Bard effective stats that the client cannot yet supply. Keep
  cancellation, fast memorization and authoritative gem confirmation.
- Select offered trainer skills in scripts by stable skill ID or canonical name with `training_skill`, preserving index and language selection when trainer row order changes after re-login.
- Received death or despawn of the current target clears that target and turns auto-attack off quietly through the ordinary bounded command path.
- Add Options → QoL → Show FPS, saved as `show_fps` with the other options.
  Ordinary play still defaults to off. Test runs can force it on with
  `--force-qol show_fps`; existing `EQ_FPS` and `EQ_FRAME_LOG` environment
  overrides still force the meter on, including when their value is empty or
  `0`. Only `EQ_FRAME_LOG` enables diagnostic logging. The meter stays visible
  over login and character selection and never captures pointer input.
- Let custom skins bind a label to the reported XP percentage through an optional
  namespaced value, documented in docs/skin-extensions.md.
- Draw the skin's optional tinted gauge lines fill for progress within the
  current fifth of a bar, including the experience gauge.
- Make floating combat numbers 20 logical pixels and bold, with a slower
  24-pixel-per-second rise over 2.4 seconds (57.6 pixels total).
- Testers can opt in to finalized chat and combat lines in diagnostic logs with `eq_client_render::chat_lines=trace`; normal logging keeps chat contents private.
- Documented the existing Give/Trade accept and Cancel script targets, with regression coverage for ordinary UI dispatch and disabled, hidden or wrong-window controls.
- Select a successfully created character by name in the returned list,
  including script-created characters and reordered lists. Refusals or a list
  without the new name retain normal selection behavior; creation never enters
  the world automatically.
- Avoid repeated automatic duck/stand changes against walls: only try an automatic duck when its movement path clears, and check the standing probe before returning to standing.
- Own walking and falling moves test room above the resolved floor,
  including a stepped-up sill and thin lintels at mapped program-frame
  candidate spheres, and keep their frame start when it is too
  low. A refused standing move can automatically duck on the next pass.
  Return after two seconds tests the next submitted movement candidate,
  so a higher floor cannot trigger standing from the approach's clearance.
  Titanium uses Allow Auto-Duck (also imported from the installed client);
  Mac's automatic headroom posture ignores that option. Ducked room stays
  strictly above S+1.5 on Titanium and S+0.5 on Mac. Swimmers retain the
  existing exemption.
  Successful unobstructed probes retain their end bounds, preserving open
  sky and ordinary falls while keeping failed-query rules separate.
  Tangent wall/riser contact is not a floor or ceiling. Same-admission
  placement and water entry retain observed automatic-duck ownership and
  its return deadline, while dropping unobserved pending requests. The
  ordinary clear-room return also runs while swimming; manual ducks stay
  manual.
- Standing navigation routes require the same room policy, with a
  voxel-rounding guard and generation/scale-aware cache settings. A route
  that meets a standing headroom refusal waits for permitted automatic duck
  and continues with its observed ducked height. An unarmed or ducked
  refusal stops with a reason. Routes do not plan ducking or mounting;
  existing navigation caches rebuild once. The
  offline select-spot mesh API now also takes the installed client.
- Match Titanium's background to the current fog colour when the zone has
  no sky, so openings in foliage reveal the fog instead of black (6.675).
- Keep the chase camera's relative orbit, pitch and zoom when a server teleport changes the character's facing, placing the view behind the new facing when no orbit offset was chosen.
- Draw ordinary jump and fall samples through their measured intermediate positions and retain those positions for movement history; jump physics and position-update timing are unchanged.
- Keep the mouse view steady when a local movement proposal with a mouse heading is refused (checklist 6.673).
- Keep submerged forward swimming moving along sloping bottoms (checklist 6.672).
- Scripts can use `key_down` and `key_up` to keep keys held across later
  steps, including a bounded world RMB look. The ordinary input and
  movement paths retain their checks. Completion, stop, failure and pause
  release all script-owned holds.
- Record the movement controller's actual carrier floor query, feet and age in
  script movement reports. Label the legacy narrow session-feet probe separately
  so it can be distinguished from the controller's carried-foot or endpoint sweep.
- `--force-qol <key>` (repeatable) keeps a quality-of-life setting on for every
  character in that run, over their saved choice, for test runs: the launchers
  pass `--force-qol better_water --force-qol rich_lighting`.
  Overrides last only for that launch; saving another option preserves each
  character's underlying QoL choices.
- Open the loot window only after the server grants access to the corpse.
- Keep the chase camera behind the rendered character during mapped Turn Left
  and Turn Right input, standing or moving. Preserve turn speed, pitch, zoom,
  right-button look and strafe, and the retained camera orbit while walking.
- Continue calibrated surface swimming on one wet/air frame clock instead of losing the remainder at each crossing (6.663). Ordinary turning, strafing, pitch and autorun use the existing wet input rates. Every physical piece keeps the original collision checks, dry frames require the same authored water region beneath them, and the clock commits only on the matching local result. Ordinary handback preserves wet phase and dry fall peak. Re-take uses the first checked known wet boundary, without reconstructing phase or medium.
  - Ordinary fallback remains for unknown calibration/phase/regions, changed geometry, support/contact, jump/bank/carrier/follow/route interactions, conflicting movement options and tiny or shortened physical moves. Accepted-endpoint presentation and the swim picker remain in use; local visual validation and the first attended P99 swim remain separate gates. See `docs/movement-parity.md`.
- Draw DDS textures in S3D zones, objects and characters the right way up. WLD texture
  coordinates address a DDS file's rows bottom-up, so HD texture packs (which store
  their DDS under the stock BMP names, upside down against them) drew every texture
  flipped: torch flames hung down and signs read upside down. The flip is now done
  by content when a texture loads, including the compressed blocks, instead of by a
  `.dds` name for Luclin characters only. EQG textures are unchanged.
- Draw zone textures that come as DXT (BC) blocks, as HD texture packs ship
  them, straight from those blocks on GPUs that support BC, instead of decoding
  them to full colour first: a quarter of the memory with mipmaps (Highres 4X
  HD Qeynos: 645 to 161 MB). Smaller mip levels are built and encoded on load,
  and a zone's texture images are now built on all cores.
- Pick a zone texture's transparency key as the Titanium program does: only an
  8-bit BMP has one (palette entry 0, when it is magenta-like or index 0 fills
  a pixel pair at a corner), and every other texture, DDS included, masks by
  its own alpha. Pure black in a DDS no longer turns transparent on cut-out
  surfaces.
- Make a masked copy of a zone texture only when a masked or additive terrain
  or object draw shows it and its key clears a visible texel. With the
  Highres 4X HD pack that halves zone texture memory (Qeynos: 967 to about
  484 MB of base levels).
- Keep one copy of a zone, character or item texture when its masked version
  would be identical (no visible texel matches the transparency key), instead
  of two. Nothing draws differently; with the Highres 4X HD pack this saves
  10 to 14% of texture memory in Qeynos, Neriak and Greater Faydark.
- Better Water: light shafts under water now fall through the world from
  the sun, bent at the surface, so they slant with the sun, stay put as the
  camera turns, slide past while swimming and end on the floor and walls.
  They are thin, faint wisps spread evenly, each fading in and out on its
  own, fall only where the surface above can see the
  sun (none under roofs, docks, bridges or in tunnels), follow the sun's
  strength at night, and never show in zones without a sky. Water surfaces
  no longer flicker as the camera moves (each side of the surface was drawn
  twice), reflections slide instead of popping, and far glints no longer
  sparkle on and off. Water pieces stored as a single triangle, and pieces
  of a surface with no water region under them (South Qeynos's canals),
  now get the look too. Seen from above, water takes red first, then green,
  so deeper or farther water turns teal, then blue, then dark instead of
  looking like grey glass over sand. Close up, deep water takes its detail
  from the ripples instead of the soft, magnified water texture, the light
  on the floor of shallow water is a curved net of bright seams rather than
  a letter-like pattern, and reflections look past thin things such as
  posts and people instead of smearing them across the water. Each sheet
  of water is lit as one plane: the light the zone bakes into its pieces is
  blended smoothly across them, so no hard line runs across the water where
  two pieces were baked differently (South Qeynos's canals). The offline
  viewer's `--start-heading` now faces the camera that way.
- Load community HD texture packs for the Titanium client (EQ Basic, EQ Classic
  HD, Highres 4X HD): archives repacked with EQ-Zip now open, and DDS textures
  are read by the client itself, including uncompressed 16, 24 and 32-bit ones
  and DXT ones whose sides aren't multiples of 4. Zone, character, spell-effect,
  skin and loading-screen pictures all go through it. Two stock textures that
  never loaded before now do (Bastion of Thunder's `derch0001.dds` among them).
Titanium walking passes through NPC ship rigging, masts and rails while keeping deck support and headroom. Other carrier kinds, doors and non-walking collision keep their existing behavior.
- Rich Lighting now lights water too. With Better Water, lamps, carried lights and the sun (with its shadows) fall on the water as on the ground beside it; without it, water surfaces take Rich Lighting like the rest of the zone instead of staying darker, which showed hard seams in Qeynos's canals.
- Water, lava and animated terrain now merge into fewer, larger meshes like still terrain does, so big seas such as Timorous Deep draw in far fewer pieces.
- Better Water no longer collapses in big seas: water surfaces that look alike share one material. In Timorous Deep with Rich Lighting and Better Water, the zone-in went from 3 fps to 120.
- Torch Shadows: a new setting, off by default. With Rich Lighting, your own light casts shadows only when it is on. Drawing them cost about 3.5 ms a frame at night in Qeynos (87 fps with them, 125 without).
- Still zone surfaces of one material are drawn as one mesh per 256-unit cell, each surface keeping its own vertex light, so the renderer culls, prepares and draws far fewer objects. Water, animated, blended and additive surfaces stay apart.
- Drawn characters keep one box that every pose of their model fits, worked out once per model, instead of Bevy working each part's box from its joints every frame.
- Spell effects skip bodies with nothing going instead of finding their hands and head every frame.
- Lights are clustered on the CPU: Bevy's GPU light clustering path rebuilt its lists every frame even with no point lights. `EQ_GPU_CLUSTERING=1` brings the GPU path back for comparison.
- The frame log (`EQ_FRAME_LOG`) now counts mesh events and plain material changes, the uploads the renderer redoes each frame.
- Animated zone textures (water, lava, flames) switch each surface between ready-made frame materials instead of editing its material, which the renderer prepared again about 40 times a frame in Qeynos. Zone surfaces that look alike now share one material.
- A stopped local pad arrival gives one actionable recovery message if its completion disagrees with the prepared landing. A refusal followed by a successful retry no longer prints a failure line.
- Add Rich Lighting, an experimental quality-of-life setting (off by
  default) that lights every zone by this client's own look: lamps and
  carried lights shine per pixel with a smooth falloff and a flame's
  flicker, the player's light and the nearest lamps cast shadows, surfaces
  take a soft highlight and the camera a soft glow. Indoors each room keeps
  its lamps' colours as a smooth wash under a tone curve; outdoors the day
  is unchanged and lamps and torches show at night. Off, every zone draws as
  before.
- A player standing on a moving ship keeps the standing animation between
  movement samples, including when a floor probe is temporarily unavailable.
- Hide your own name in attached first-person view, including when looking straight down. Third-person and detached views and other characters' labels keep their existing behavior. This display rule is inferred; it changes no server state (checklist 6.662).
- The player's walk or run animation now stops when the release display path
  finishes, while facing and outgoing movement keep their existing timing.
Same-zone teleport pads now apply their arrival-floor support on the first
physics step, preserving vertical momentum when the landing is above the floor.
If arrival cannot finish, movement pauses with instructions to reconnect.
- Draft Titanium world-release dropping through the normal scene and
  confirmation controller. UI and spawn input take precedence. The saved
  original NoSafeDrop option and `/fastdrop on|off|never` control a
  20-second question, immediate submission, or refusal. The cursor
  attachment clears before command publication while received inventory
  retains custody. A local queue refusal restores its presentation, and
  queued cursor actions wait for the worker and received inventory.
  Local-only Titanium EQEmu remains the supported network provider.
- Releasing movement on flat, dry ground finishes the remaining display path
  sooner. Facing, movement distance and movement request timing stay unchanged.
- Floor support skips downward-facing authored faces across terrain, placed objects, doors and moving carriers (6.651; Titanium read, Mac inferred). Two-sided render materials keep one authored front for support. Wall and ceiling collision, standing reach and body size remain unchanged; the existing ray approximation still differs from the original floor sphere.
- Tests only: the own-jump test floor is wound to face up, so it stays
  support when downward faces stop counting as floor (6.651).
- Animate the own player's standing and moving jumps from velocity aligned
  with the drawn movement, preserving ordinary poses near the apex and
  existing posture priorities. Remote animation and outgoing actions are unchanged.
- Titanium movement history records every frame of a jump in place, as the
  original client does, through the eq-network repin to 6ae0e81.
Chase mouse look always permits full vertical tilt. Nonblank `/bugreport` and `/feedback` text always uses the normal submission path; only bare or whitespace-only tails open their report windows. A category-only bug tail is preserved literally as Other. The two former QoL switches are removed; old settings files still load and keep unrelated choices.
- Animate complete WLD texture sequences on placed objects using each material's
  authored interval. Shared placements and reflected material copies advance
  together, and zone changes discard their controllers. Doors using the zone's
  object materials share the animation. Boat actor metadata is retained, while
  its separate renderer still uses the initial image. Shared object phase is
  an inferred presentation choice.
- Connect to Titanium login servers without eagerly hashing the installation;
  check requested files when the world asks and show cancellable file-check
  progress. On every server, P99 included, files whose size and modification
  time are unchanged are answered from the networking layer's cache; a refusal
  makes the next login reread the refused files. The cache cannot see a
  same-size edit with a restored modification time. Delete
  `asset-checksums-v1.json` from the settings directory to clear it by hand.
Right-clicking the world now turns the character toward the existing camera's horizontal view on Titanium and RoF2, including a press without a drag. The camera keeps its direction and pitch, and movement samples retain their normal cadence. EqMac retains its rate-based turning behavior.
Ordinary dry-ground movement shows its collision-checked first step as soon as
the local command queue accepts it, without waiting for the worker's reply.
The worker still owns the observed position and movement checks. Its reply
settles that preview once; refusal, correction or withdrawal restores the
observed pose. Sampling cadence, mover-supported movement and water physics
are unchanged. Release and rapid restart can still wait on the sample window.
- Keep EqMac's own displayed spawn level separate from its character level.
  Inventory level labels, the local `/who` list and the map's own-player
  details follow the displayed level; AA, spell, skill and other character
  gates keep the profile level, raised only by an accepted level update.
  Equal/lower level messages do nothing, and a new profile replaces both.
  This preserves the Mac program's stale-high character level after a loss
  until profile reload (inferred from character +0x90 and spawn +0xad writes).
  The server still decides requests; no extra AA request or capability is added.
- Ducked movement uses Titanium's S + 1.5 or Mac's S + 0.5 clearance, mapped onto this client's capsule with its existing width and base lift. Its top also covers S plus the standing sweep's single estimated native sphere radius, 0.65 for a human, making Mac's mapped top S + 0.65 (inferred for its actor shape). The needs and zero ducked lift are read; the capsule mapping is ours, and RoF2 follows Titanium provisionally. A manual stand without room silently stays ducked and sends no posture request; Titanium also checks duck-to-sit, while Mac leaves that transition unchanged.
- At ducked jump launch, one host clearance test decides whether to stand before jumping or launch ducked. A refused stand sends no posture or chat and never cancels the eligible jump. Ordinary ducked moves keep the lowered shape on Titanium and Mac; the worker no longer stands them implicitly. The existing 500 ms standing-still wind-up and backward cancellation remain separate; cancellation after a refused wind-up duck is still a gap (2c C12).
Draw STML text boxes, including confirmation questions, in white when the skin
does not set a text color. Authored colors and other widget classes are unchanged.
- Guild now supports selecting a received member and requesting removal as an Officer or Guild Master, or promotion/demotion as Guild Master, through existing server commands. Each request names its exact member in a cancellable confirmation; stale roster/admission changes invalidate the choice, and queued requests remain unconfirmed until the received roster shows the change. Ordinary members retain roster access.
Use Alt+Enter to fill the current monitor without a border, then return to the
previous window position and size. The shortcut can be changed in Options → Keyboard.
- Show a character at its last known in-world location at character selection
  when its listed zone still matches. Keep private history per login profile,
  world and character, and retain curated spots when no matching location exists.
- Keep a still player from walking in place while a lift carries them vertically.
  Walking onto and across its deck still animates.
- Keep spell names aligned with their icons in the spellbook and Spells window.
- Better Water gives water and lava surfaces smooth motion,
  water is see-through and bends what lies under it, mirrors nearby
  posts, walls and shores, reflects the sky at a glance, casts rippling
  light on the floor below, glints in the sun, darkens with depth and
  foams at the shore. Under water the view shimmers a little, light falls
  in soft shafts from the surface and a light haze deepens with depth;
  lava hazes the view. Rendering only; `--better-water` turns it on at
  launch and `--start-heading` faces the offline viewer.
- Auto attack at a zone change follows the Titanium program (read R49-32, checklist 6.625). The zone change turns auto attack off without a word and sends nothing while leaving. Then, as the program's character tick sends the toggle whenever it differs from the last one sent, the first frame in play in the new zone sends the off, quietly, if the last toggle sent was on. The target is cleared at the change, as before. The Mac-era and RoF2 clients send nothing, as before, until their programs are read.
- Choose a script's next run length directly from a dropdown in both the Editor
  and Execution tabs, including every existing length and custom command-line
  minutes. Opening the list leaves the current choice unchanged.
- Keep turn-only facing changes while drifting in water, so turning and
  scripted facing can finish after a swimming stroke (checklist 6.483).
- Your own moves enter lava and swim it, as the Titanium program's do (read R49-26; checklist 6.483e). Walking or falling into lava by your keys, autorun or a script's held keys swims there with the slower set while the heat goes on as before.
  - `/follow` and a script's `walk` route keep this client's guard and stop at lava's edge: a labelled safety, not the program's rule (review K1).
  - A body already in lava keeps swimming it whatever moves it, so a follow or route started there carries it on rather than dropping it through to the lava's floor (review L2).
  - Surfacing leaves lava through that same own-move view, including for a follower already in it. The guarded view still refuses a crossing through lava; both views keep the plain-water solid and unknown-space checks.
  - Zone entry gives movement two views of the zone's liquids, the guarded one and the player's own, where lava swims as water (`CollisionWorld::with_own_liquids`, `own_moves`). The view shares the world's geometry and obstacles: a collision world's obstacles are now shared slices, so any clone costs a few reference counts. Jesus Mode keeps standing on lava.
  - The heat goes on while swimming lava: it reads the origin's region kind, not movement's liquids.
  - EQMac-era sessions keep stopping at lava. That's an unread gap, not a choice: the Mac-era program's liquid kinds and wet step aren't read yet (gap row, 3.2).
- Repin the network library to include the local TAKP Alternate Advancement
  setup repair (6.548, 6.562, 6.581).
- Every liquid kind the Titanium program swims swims here too (read R49-26; checklist 6.483d): slime (`SL`), Velious water (`VW`, `AVW`) and the second and third waters (`W2`, `W3`) now move as water, where they were walkable floors or breath-only. Breath and lava heat are unchanged.
  - Slime, lava and Velious water damp the stroke with the program's slower set (horizontal 0.02 and 0.94, vertical 0.8 and 0.15), so a swimmer there settles at about two thirds of water's speed. Each frame takes the set of the liquid at the body's origin, so crossing between kinds changes set on the next whole frame and keeps the velocity.
  - The session's water bound already covers both sets (eq-network #412).
  - Surfacing uses the same liquid view as the stroke: slime, Velious water and the other waters can rise into known air and hand off to ordinary falling like plain water. Solid banks, guarded lava and unknown space keep the same checks.
  - Lava swimming (Adam's "always enter lava") follows in its own change.
- Restore spawned carriers' authored solid faces after the placed-object no-hit split (checklist 6.650). Deck and rigging keep the pre-split faces; this is inferred while the engine's spawned-actor collision mode is unread. Zone placements of vegetation and doors retain their existing collision rules. A failed carrier collision build is logged and counted once per incarnation, model tag and scale. Boarding parity remains unverified.
- `contrib/fold-changelog.py` now refuses to fold while a fragment is
  uncommitted, instead of writing `CHANGELOG.md` and then failing.
- Changelog entries now go in `changelog.d/`, one file per pull request,
  and `contrib/fold-changelog.py` folds them into this file, so pull requests
  no longer conflict over `CHANGELOG.md`.
- eq-network is repinned to bd80661, which carries #441 (the program's line for a refused item use, and refusal before an item's recast), #440 (the Titanium scribe waits out the program's gauge) and #436 (the bind landing decision, off here until the client sets `bind_slot`). A refused bind landing (`WorldEvent::BindRefused`) counts in the gap file with the other news this client doesn't show yet.
- Follow program reads R49-24 and R49-24b on Titanium for the per-frame steps (checklists 6.416, 6.418, 6.419).
  - **Falls and jumps:** the air slows a body once a program frame, three frames each 50 ms step at the 60 frames a second taken (inferred), with gravity and the move in each frame's share. Falls now reach about a third of the old top speed, and a jump rises about 5.25 rather than 4.95, as the official client does at 60 frames a second. The program has no frame cap by default, so the official client on a present-day PC falls no faster than this. A fall's damage follows the slower landing. The first fall on P99 or Quarm with this build is attended.
  - **Turn keys:** the ramp's cap is a race rule: 12 steps (240 heading units a second) for most races, 8 for races 216 and 472, and 3 for race 141. Walking no longer lowers it to 8.
  - **Mouse look:** sensitivity takes the program's eight steps, shown 1 to 8 on the slider. The default is its 4 (s = 1.143), and a saved 50, the old default, reads as 4. Races 216 and 472 turn at most 8 heading units a step by mouse, and race 141 3. The program's dead zone waits on a read, so a straight up-and-down drag still looks fully up and down.
- The track window's options, as the Titanium program keeps them (read
  R49-30 e, checklist 6.638):
  - **`/tracksort`** (Rangers): N, D, C, RD or RC by their first letters,
    with lines 0x335d-0x3361, or 0x3362 for any other word. Distance and
    reverse distance order the list by the server's distances; normal,
    consider and reverse consider keep the server's order, as the program's
    sort does. Saved at once.
  - **`/trackfilter`** (Rangers): a colour word (the installation's words
    for green, blue, white, yellow, red and light blue) toggles hiding NPCs
    of that colour, with line 0x336c or 0x336b. For the session only, as
    the program's; the character's saved mask applies when they start
    playing. A word for no colour says nothing (the program's answer is
    unread).
  - **`/trackplayers`** (anyone): on, off or group, with lines
    0x3354-0x3357. Off hides players; group lists only your group's. Saved
    at once.
  - Another class's sort or filter still gets the Rangers-only line 0x3363,
    and another class's list keeps the server's order with no colour
    filter.
  - Kept with each character's options, seeded once from an installed
    `eqclient.ini` (`TrackSortType`, `TrackFilterType`, `TrackPlayers` in
    `[Defaults]`); labelled departure: the program keeps them per
    installation. The skin's controls for them (its sort and players
    combo boxes and six colour checkboxes) stay greyed for now; wiring
    them is a follow-up.
- Follow program reads R49-25 and R49-25b on Titanium for the walk's edge climb (checklist 6.482). The lift over the origin is now worked out per body: at least 1.9, half the stand height for barbarians, trolls and ogres, and none while ducking or in posture 120. The climb is the sphere's bottom, S + L − r. Until the models' radii are read from their files, no body climbs more than the 1.25 over its origin a human was seen to climb, so races 2, 9 and 10 gain nothing yet, and a taller body of another race climbs a little less (a Vah Shir of size 7: 5.52). The walk stops climbing only when its origin is in water or lava, not when its feet are, so wading out over a pool's rim climbs as on dry ground.
- Guild invitations follow the Titanium program further (read R49-33 d, checklist 6.633). An offer of a lower rank in your own guild is taken at once with that rank and no dialog, as the program does; only an offer of a member's rank prints its line. Before, a lower offer other than a member's went unanswered. And the invitation dialog's 10-second wait now answers as No does (response 5), where it used to send nothing; that the program's wait reaches that answer is inferred. Scripts answer the dialog with `click("answer", "yes")` or `"no"`, as before.
- The track window draws light blue as the Titanium program does (read
  R49-30 d, checklist 6.637): a green entry near the green edge is light
  blue instead, when e = their level less the green threshold, less 1 for
  each of your level under 55, under 41 and under 31, is above -6 and your
  level is above 7. Those entries were drawn green. The green threshold's
  rounding (down) and its strict edge are now read, no longer inferred.
- Ride boats as the Titanium client does (read R49-27, checklist 6.611).
  - **A jump on a moving boat comes down on its deck.** The link to the boat was the floor within 0.05 under the feet, so a jump on a moving ferry let go of it and the boat sailed out from under you. Now, as the program's floor sweep does, the first floor under the feet links you however far down it is: a body in the air over the deck stays with the boat, and one over the water or a dock doesn't. The link still ends 600 from the boat's origin, the session guard's bound (6.469), which is ours.
  - **Other riders move with the boat between their reports.** Another player or NPC standing on a moving ferry was left standing in the water until its next report, then jumped on. Now a spawn whose report puts it over a boat's deck is carried with the boat, by its own motion across the deck. This is only in zones with a boat.
  - **Jumps and falls of other spawns.** A spawn moving only up or down plays its jump (L04, L03 for race 49) or, faster than 45 a second down, its fall (L05), as the program's picker does, where it used to stand. Moving is now a speed of 2 a second in any direction.
  - **A passing ship no longer takes a rider's link.** With two ships alongside, part of a rider's footprint could meet the other ship's side and the link went to that ship, which carried the rider along its own deck. The ship a rider is linked to now stays its link while any part of the footprint is over its deck, for your own character and for others drawn aboard. The program's choice between two ships is unread: this is inferred, the stricter side (6.611).
  - Our own sender still reports no vertical speed on a jump or fall; that is a separate row.
- **Luclin player models follow the viewer's eqclient.ini keys, a set key on every server** (read R49-44 a, checklist 6.554):
  - **The keys are read now, not recalled.** `[Defaults] UseLuclin<Race>Male` / `Female` counts as on when its value starts with T, t or 1, and off otherwise. The race words are the program's: Human, Barbarian, Erudite, WoodElf, HighElf, DarkElf, HalfElf, Dwarf, Troll, Ogre, Halfling, Gnome, Iksar and VahShir.
  - **A key that isn't set follows the server's expansion mask,** as the program's default does: on where it has Luclin or Planes of Power (bit 0x4 or 0x8), classic where it hasn't or no mask came. So on P99 (Kunark and Velious) a missing key is classic. The program also writes `TRUE` back to its ini where it counts a key on; this client never writes the official ini.
  - **A set key decides on every server, a stated departure.** The program draws classic whatever the keys say where the mask lacks those bits. This client follows a set key everywhere, P99 included.
  - **`[Defaults] AllLuclinPcModelsOff`** turns every race classic but Vah Shir.
  - **Fallbacks:** when a race's own key is off, Human also takes Erudite's, and Wood Elf takes Dark Elf's, then Half Elf's, then High Elf's. A missing fallback key counts by the same mask rule.
  - **Vah Shir** follows its own key alone, past the all-off key, and is on when unset whatever the mask.
  - **Froglok stays classic,** since the program's loader doesn't walk it.
  - **The options file** keeps the keys set on as `luclin_models = ...`, the keys set off as `classic_models = ...`, and `all_luclin_models_off`. A code in both lines is off. A file's keys lie over eqclient.ini's, key by key.
- **A Titanium door spawned away from its rest opens and goes back as the program's mover does** (eqgame.exe 0x4368b3, read R49-28b; checklist 6.423). Repinned eq-network to 6d62512 (#450).
  - **Spawn poses:** the renderer takes Titanium's new `titanium::endpoint` (RoF2 too, inferred; EQMac unchanged). A door spawned in state 1 or 2 heads open from its base: a lift rises at its opening rate instead of standing at full travel, and a hinged door swings open. One spawned in state 0 or 3 stands at its base. The mover's skipped types (50-52, 54-58, 153-155) stand at their base.
  - **Returns:** a door spawned away from its rest goes back its delay after spawn, even while still opening. With rest 1 it heads for the open end it already has, so nothing visible changes. A door spawned shut or in state 3 with rest 0 no longer goes back. Types 110-152 but 115 close as soon as a vertical one stands open.
  - **Hinge speed:** a hinged door swings at the program's 8 a step of ms x 0.02, a quarter turn in 0.8 s (was half a turn a second, faster than the program). A script walk waits 1.8 s for a door's swing (was 1.5 s).
  - Not built, as gap rows: a door entity first drawn after its spawn is posed at its target at once, not at the swing it would have reached (at most 0.8 s). The rest are listed in eq-network #450.
- `/target Name` on Titanium follows the program (read R49-33 b, checklist
  6.635). A spawn whose full server name is exactly the name is picked
  first, then the nearest whose name starts with it, over every known spawn
  rather than only the drawn ones. A name that matches none sends the
  target naming no one, with no line, as the program does (it said "No
  nearby target named ..."). `/target` with no name says the program's line
  0x33d3. Spawns this client can't target are still skipped (Adam's call, a
  labelled departure from the program's look over all spawns). Labelled:
  the program sends this choice as `OP_TargetCommand`, and this client
  sends it as the ordinary target choice, which EQEmu handles alike. The
  Mac-era rule is unchanged.
- A slash word with no command now gets the Titanium program's line 0x305c
  (colour 0xd) instead of passing over silently (read R49-33 a, checklist
  6.634), from the keyboard, a hotbutton, a social or a script's `slash`
  step alike. A game master's command typed by a player who isn't one gets
  the same line, as the program's search stops there. For a GM the program
  runs it; those handlers aren't built here, so it still passes over
  silently [I], and a GM's `#` line reaches the server. The command table
  was checked against the program's table row by row (read R49-33e): same
  names, order, game master rows and shared handlers, and no row has an
  alias, so no prefix changes. Mac-era and RoF2 sessions stay silent, as
  their program's answer is unread. Line 0x21a (a command run in character
  states 3 or 4) waits on a read and isn't built.
- A gem cast short of mana goes to the server, as the Titanium program's
  does: it compares no mana before it sends the cast, and never prints the
  low-mana line itself (read R49-34 g, slice G, G5). Before, this client
  refused it locally with line 199. The server's answer prints as it
  arrives, in whatever words it uses, and ends the cast's hold.
- `/guildstatus` answers on the Mac-era client as its program does (checklist 6.623, TAKP program read 6.575m: 0x4f4bb1 and 0x52f36b). It is local only and sends nothing. It uses the same string ids as Titanium's, colour 0x111:
  - Unlike Titanium, it answers for any spawn but a corpse, so an NPC is answered (usually as not in a guild).
  - The line for a rank past the three (12259, 0x2fe3) also names the guild.
  - A typed name or the target picks the spawn, as on Titanium.
  - A player in no guild still gets this client's words, because the program's are its own; the name is shown as players see it.
  - The program also refuses a game master (spawn +0x109, inferred to be the spawn record's GM byte). The session doesn't decode that byte for Mac spawns yet, so no Mac spawn is refused for it. That is a labelled follow-up.
  - `/played` on the Mac client still waits for its read.
- The scribe press and the gems follow the Titanium program further (reads
  R49-34 a, d and i, slice G, G2 and G4, checklist 6.639). A scroll skips
  the race mask, as the program's usability test does, so a scroll no race
  may use still scribes for its class. Lines 0x2f0f (your class can't) and
  0x2f12 (already in your book) name the cursor item, as R49-34 i reads,
  where they named nothing and the spell. A left click on a gem clears the
  melody before its cast, whatever comes of the cast; a gem key clears it
  only while singing, as before. A right click forgets a filled gem at once
  even mid-cast, and does nothing and says nothing while a request is
  pending, where it was refused with this client's words. The session lets
  the mid-cast forget go (eq-network #445), and a song stop is said only for
  a Bard, not at another class's cast end (#444); both ride main's eq-network
  pin. Not built yet,
  labelled: the deity and level tests of the usability check (the item
  fields aren't decoded here), an Alt left click picking the gem up (read
  R49-34 n names the keys, but what 0x4ebe36 puts on the cursor isn't
  read, so ours keeps its hold), and the popup menu on an empty gem.
- A gem cast meets the Titanium program's own checks before it goes, in its
  order (reads R49-34 e and h-j, slice G, checklist 6.639; audit table in
  the PR). The gem click comes first (0x4ecb56): while a cast is under way
  or the gem's refresh runs it says 0x2efd in colour 0x108, where it said
  this client's words (kept as the fallback), and a Bard's song still
  passes; while a request waits on the server it does nothing and says
  nothing, where it said "Waiting for the server". Then the cast start
  (0x411f3d): a sitting player stands first when Allow Auto Stand is on
  (step 4); stunned says 0xae (5); a level below the spell's for the class
  says 0x309b (10), from the installed spell data; and a spell that isn't a
  song, cast while crouched, says 0xd5 (16), these in colour 0x121. A song
  is one a Bard has a level for [I]. Sitting without Allow Auto Stand is
  still left to the server, as only spells with the record's +0x1fc byte
  clear need standing and that byte isn't mapped; the same byte holds back
  0xd4 (a song while lying). The global recast the click also tests isn't
  kept here. The program has no local mana check (read R49-34 g); the G5
  entry above takes this client's out.
- Velious water's cold as the Titanium program reports it (reads R49-3 b, R49-3c, R49-3d and R49-26; checklist 6.491d). It needs eq-network's #418 cold report and #424's event saves, which main's eq-network pin already carries, so it has no repin of its own.
  - Each zone region keeps the program's kind for its tag (`RegionKind`: 5 water, 6 slime, 7 lava, 8 Velious water, 9 and 10 the other waters), with `ZoneRegions::kind_at`. The breathing medium is now derived from it, as before for every tag.
  - With the body's origin in Velious water, the once-a-second feet check lava's heat uses reports cold, type 246, by the cold total: 50 − cold / 3, floor 10. A check reports one feet hazard at most, and only where the session offers `ColdWater`.
  - The cold total follows the program's: the profile base (byte 12872; a Barbarian's 35, an Iksar's 10 lower), effects 47 and 111, the Ranger and Beastlord term, and worn items' cold (field 16). The resist cap of 500 can't change a cold amount and isn't applied.
  - Rune absorbs aren't taken off the amount for any hazard yet: a labelled departure, and the server applies its own.
  - When the fire or cold resist total can't be worked out yet, no lava or cold report goes out, where the program reports by its own total. That's a labelled departure, counted in the gap log each time it holds a report back (checklist 6.632).
- **A lift's rider reach now comes from the door model's own radius, and the session uses the same number** (eqgame.exe 0x4368b3, reads R49-28 (b), R49-28c and R49-28d; checklist 6.426). The program carries a rider within 10 + the door actor's radius + 200. That radius is the actor definition's model radius × the door's scale × the model's own scale, or 100 with no actor.
  - **Radius:** a WLD door model's authored bounding radius: its one mesh's 0x36 radius field, or its skeleton's 0x10 bounding radius (new `ZoneModel::radius`). This replaces the farthest solid point. That these fields are the program's radius is inferred, until an offline comparison or the 0x14 builder's read settles it. An EQG model, which the reads don't cover, and a WLD model with neither field keep the farthest solid point.
  - **Scale:** size / 100, with a size of 0, below 0 or 255 counted as 100 (0x48f826). Open types 50 and 54, and 57 standing at its base, take scale 1. A type 57 door is taken to stand at its base, as at spawn (inferred). The model's own scale (model +0x60) is unread and taken as 1 (inferred).
  - **One number for both sides:** the client tells the session each door's radius (`DoorRadii`) at each zone entry and whenever the doors or their models change. An unchanged frame compares without allocating. A refusal that can't clear in the zone (no door capability, dead, session ended) isn't tried again; a passing one (not admitted yet, between zones, queue full) is tried next frame. Nothing is told on EQMac, whose session keeps no lifts, as this client keeps none there. The session's lift carry and the client's `LiftReach` measure by the same reach, so a rider at the edge isn't carried by one and not the other. A door with no model loaded keeps the program's 100 on both sides.
  - Repinned eq-network to bc980db: #448, where a Titanium door in state 1 marked -2 ignores clicks silently (0x4906c5, read R49-28; checklist 6.428 in part), and #449, the session half of this entry.
- **A script's click on a door drawn as bars lands on a bar, and a refused script click says why** (#668). The click used to aim at the middle of the door's mesh, which is the gap between bars, so it missed doors such as Neriak's cell bars as a person's click there would. It now tries the middle and then up to 32 points on the door's drawn faces nearest it. A refusal names the reason, and how many points on the drawn faces it tried.
- **A jump or fall sends its own vertical speed, as the Titanium program does** (checklist 6.617, the client half of eq-network #423). Each movement update in the air on land carries the body's own vertical speed at that moment, up positive, so other clients draw the rise and fall of a jump. Updates on the ground, and the one that lands, send none, which goes as 0. A rider's is its own, without the boat's. Flight, the water and the shoreline's updates are unchanged.
- `/surname` alone, with a surname already set, says this client's own line in colour 15 like the program's refusal lines; it had no colour (live row 6.507 item h).

- A script run that fails takes the autorun latch off, so the character stops instead of running on unattended (seen when a failed run carried a character off a dock). It comes off even when the player latched it themselves, before or during the run, and only once: a latch set again afterwards stays on. A run the player stops, or one that completes, leaves autorun as it is. This is this client's rule for its scripts. The script reference also notes that `face(heading)` turns at the turn keys' rate (at most 240 heading units a second, so a near-full turn takes over two seconds), and that `look("world", …)` turns as a mouse does.
- **The bug report window asks before it sends**, as the Titanium program does (reads R49-52, R49-52b and R49-52c; checklist 6.647). Send asks the official question (line 0x1aa3) in the skin's confirmation dialog, with Yes and No, every time, unless the installation's `eqclient.ini` has `[Defaults] SendSystemInfo=1` (read only).
  - Every answer sends, and so does the question's own close after 60 seconds. After the answer, the empty-box and sent lines follow as before.
  - Cancel leaves the question up, and its answer still sends what the box holds (read); the close box and Esc do the same (inferred).
  - The official client adds the machine's processor, video card and driver on Yes or with `SendSystemInfo=1`. This client never sends anything about the machine, so the report is the same either way, and a line of its own says so (a labelled departure).
  - A second Send while the question is up does nothing (a departure: the program would ask in a second dialog). Leaving the world while it is up (zoning, a camp, a drop, `/quit`) loses the report, as the program's does (reads R49-52d, R49-52e); the program then still clears the words and says its sent line, while this client keeps the words and says nothing (a labelled departure). A script's `Script report windows` event has `question_up`.
- `/surname` runs as read R49-10 reads the Titanium program (checklist 6.507). This supersedes the earlier draft #565.
  - **Checks, in order, each sending nothing:** under level 20 (line 0x328c); a bare `/surname` with no surname set (usage 0x328d); words 32 bytes or more (0x8bf). The read gives `strlen >= 0x20` on the argument, and that this is the whole argument rather than the first word is inferred.
  - **A bare `/surname` with one set:** the program asks a question whose yes path isn't read (R49-10e), so this client says in its own words that it waits for that read (a gap).
  - **The question:** the first word, with `'` and `"` quotes taken, cut to 19 bytes at a character boundary and its case kept. Question 0x235a names exactly that word for 10 seconds. Yes sends it and says 0x235b. No, the time running out or the session ending sends nothing.
  - **The answer** is always shown, as the program shows it: refused 0x55e, taken 0x55f with the player's name and the surname. No gate on our own request, and nothing local changes. The name tag follows the zone's last-name update.
  - The lines come in colour 15. Scripts run the same handler through `slash("surname Name")` and answer the question with its buttons (Scripts = Users, 11-23).
  - The Mac-era client's `/surname` isn't read (R49-10d). Quarm's and TAKP's handlers say the client refuses under 20 and cuts to 19, so the same flow runs there (inferred), with the first use attended. Project 1999 stays unoffered.
  - A quoted surname's spaces go as typed, and an answer word other than 0 shows as taken, as the program shows it (eq-network #409, on main's pin).

- **A body at rest more than half a unit above a floor falls onto it, as the programs' does** (checklist 6.648, read R-s: Titanium 0x48a2f4, Mac-era 0x50ba07). A still player counted any floor within 2 units under their feet as ground, so one left that high stayed in the air: a `#goto` onto a ship's deck put a rider 1.9 over the deck for a whole crossing, and watchers drew it on the deck with every report 1.9 above (the #631 riders look). The on-ground test now takes the generation's own tolerance, 0.5 + 0.001, on land too. A client with no read physics keeps the 2.
- Buying from a merchant follows the Titanium program's order and lines
  (read R49-35 a, checklist 6.627), for the one-click buy and the quantity
  window alike. A pending trade, a ware the merchant no longer lists and a
  quantity below one pass silently, as the program's do. Something on the
  cursor is refused with the program's line 0x2164 (colour 0x114) before
  the coins are counted, and coins short of one of the ware with line
  0x2f1c (colour 0x111), both from the installation, in this client's
  words where it lacks them. There is still no room check: the program has
  none, and the server says when the item doesn't fit. The program's
  +0x2a8 guard is unread and not built. Selling and the Mac-era buy are
  unchanged.
- **`/bugreport` and `/feedback` open their windows**, as the Titanium program does (read R49-23 and the bug report window's fill and send passes; checklist 6.511, C1b client half). The installed skin's `BugReportWindow` and `FeedbackWindow` are drawn and work:
  - Opening the bug report fills its place labels with the player's place, each truncated to a whole number as the program's ftol does, keeps the heading the same way, and clears its four check boxes and the target's name. The report sends that place and heading. This client resets it on every open (inferred).
  - **Location** fills the place again. **Target**, checked with a target, names it (the cleaned name) and carries it; checked with none it stays unchecked; unchecked it clears. **Dup**, **Crash**, **Flags** and **Target** send the report's bits 1, 2, 8 and 4, carried by eq-network #443.
  - The category drop-down lists this client's own names for the categories (the program's come from a table in itself). Scripts reach it as `dropdown bug_type`, the text boxes as `report bug_text` and `report feedback_text`, and the buttons by ScreenID. A script's `report()` adds a `Script report windows` event with what both windows show.
  - **Send** with an empty box says line 0x22b0 and sends nothing; otherwise it sends, clears the box and says 0x22ae once the session says it went. **Cancel** says 0x22af and keeps the words. The window hides either way. Send first asks the program's question (see the entry above).
  - The feedback window's **Send** sends the words with the player's place and heading, clears and closes, with no line; empty, it only closes. **Cancel** clears and closes.
  - **Typed Reports is now off by default**, so the commands behave as the program's. On, it sends the typed words as before. It changes nothing on EqMac and RoF2, which always send the typed words.
  - If the installed skin lacks a window, a line says so and points to Typed Reports (a departure; the program always has them).
  - Comboboxes now honour the skin's anchors (`AutoStretch`), as the bug report's drop-down needs.
- **A bash or a kick can stun or interrupt you on your side, as the Titanium program rolls it** (eq-network #446 and #447, reads R49-50 and R49-50b, checklist 6.646 and 6.645 S2). On P99 and Titanium EQEmu alike, with no setting. Nothing is sent.
  - A saved stun prints the program's line by id (0x1679 or 0x2375) in its colour 10.
  - A cast cleared locally drops the cast bar with no line, and the next gem press casts. A song cleared locally ends with line 0x318e and resets the gems as any song stop does; `/melody` sees it as it sees the server's stop.
  - The roll's chance and resists are your buffs' totals from the spell file at the caster's level (`effect_total`); a landing counts only for a spell that lasts. Worn items count 0 (inferred, in the gap log).
  - Repins eq-network to ae61866 (network main with #446 and #447).
- A skinned hot button's tooltip says what the button holds and how long it waits, as the client's own hotbar window says in its detail line: a knight's special shows "Server reuse N s", with "(estimated)" where the session estimated it, a gem its spell and timer, an empty slot "Unassigned". Before, the skin's fixed words showed (checklist 6.626, look L8). The wording is this client's.
- A script's `gm` line is a user's typed `#` line (6.584, scripts are
  users). `gm` takes any line a player could type after `#`, on any server,
  with only the chat line's own limits (no control characters, the chat
  length counting the `#`), and it goes the typed way under the same chat
  pace. The server decides what a `#` line does; a player who is not a GM
  gets the server's answer. The old word list, argument filters and the
  local-session and generation gates are gone, and `chat("say #...")` is no
  longer refused. The `gm("depop")` helper for a selected NPC stays a local
  Titanium test convenience; elsewhere `#depop` goes as typed. Breaking for
  scripts that relied on the old refusals: those lines now send.
- **An interruption the server names prints as the Titanium program prints it** (reads R49-51 and R49-51b, checklist 6.645 S1). On P99 and Titanium EQEmu, your own interruption line and another caster's take the program's colour 0x108. As a Bard, your own line is hidden where the song stop line is: only with the Bard songs filter at Hide (read R49-48 e: the program's filter 9 value 1 is that row's last option; that the options run in the Options window's order is inferred, as the read maps them by index with their labels unread). Another class's own line always shows, as before. Another caster's line follows the filter for who they are: a Bard's the Bard songs filter, another player's the other players' spells filter, an NPC's the NPC spells filter. A group member's shows at Show and Group only, anyone else's at Show only (options by index, inferred as above). A caster this client doesn't know shows (inferred). The Mac and RoF2 programs are unread and keep this client's colour and show every line.
- **Fix: the Bard songs filter hides the song stop line at Hide, not Mine only** (read R49-48 e). The earlier entry below took the program's filter 9 value 1 for Mine only; it is the row's last option, Hide.
- **Chat server channel commands follow the Titanium program** (read R49-12, checklist 6.616).
  - `/join`, `/leave`, `/leaveall` and `/list` go to the chat server as typed, slash and all, and `/leave` alone goes as it is. `/1` to `/10` go as `;N text`.
  - **`/autojoin channel, ...`** keeps the channels to join at each login in your character's options and sends nothing now. Each time the chat server takes the login, the client says so and sends `/join` with the list. The list is yours, else the official client's `[ChatManager]` `ChannelAutoJoin` for the character, else `eqclient.ini`'s `[Defaults]` one; `NONE` joins nothing. The official client's files are only read.
  - The confirmation and the autojoining line are this client's words: the program prints plain lines there whose text isn't read. They show each channel's name but never a password after a colon, which still goes to the chat server with the `/join`.
  - Usage lines for `/join` and `/N` with nothing after them are this client's words, in the program's colour for its own lines.
  - "You are not connected to the chat server." stays: the program says nothing then, so it is an always-on, labelled departure. It is said, and nothing is sent, whenever no link is up: before the chat server takes the login, and after a link ends.
  - The autojoin waits for the character to be in the world: the chat server can take the login while the character is still entering, and the list is that character's. `/autojoin NONE` says you will join no channels.
  - `/announce` and `/chat words` go after a `/` too (`/announce on`, `/kick general Someone`). Inferred: `/announce`'s handler is unread and `/chat`'s sent form only partly read; the chat server skips a command's first byte, so this is the form it takes.
  - The link now ends after 30 seconds of silence and logs in with the program's language tag (eq-network #422), and works against a stock chat server: one-byte opcodes, its keep-alive read past, commands as typed, and a log line saying why a link ended (eq-network #438, pinned at bb4c8d7). The repin also takes #443's bug-report fields, which the typed line leaves unticked and the bug report window (below) ticks.
- A swimmer climbs out of a pool onto a rim up to about 3.3 above the water, as the Titanium client does (Temple of Life, North Qeynos; checklists 6.482, 6.483b, 6.483c):
  - Stroking forward with the view pitched up toward dry ground just ahead hops, at most once in 1500 ms: three times the jump strength added to the rise and a push along the heading (0x48a793, 0x48a026, read R33b).
  - The wet step ends on the frame that takes the origin out of the water, so the fall that follows keeps the velocity it left with instead of losing it to the water's damping for the rest of the sample.
  - The walk loses its edge climb only with the origin in water or lava, the program's deep liquid (+0xad of 5 or more, R40), not whenever the feet are wet. Wading with the origin dry climbs edges.
  - A fall whose origin has just left the water, the soles still in it, passes over what the walk would climb (origin + 1.25) and lands on it, inside the announced climb reach.
  - A body falling back into water keeps the fall's velocity, so a wall that stopped the move no longer stops the next stroke's forward speed.
  - A swimmer that surfaces under a ramp or deck over the water, its head inside it, drops back into the water instead of freezing in place (Temple of Life's north deck). The fall's downward sweep is led by the lower body when the whole body's is refused where it starts. Ours: the program's sphere differs (R40).
- **A walker passes through trees, plants and grass, trunks included, as the engine's walking sweep does** (reads R49-49c, R49-49d, R49-49e). The sweep (EQGraphicsDX9.dll 0x10192400) returns no hit at once for an object mesh whose 0x36 flags lack 0x10000 and whose +0x14 reference is empty (read F4g), and every WLD placement reaches it on the player's walk. In the installed files that is every tree, plant and grass mesh (both pines' trunks among them) and about 280 meshes in all, among them some signs, lamps and jars and the generic Luclin and PoP shapes. Every building, rock, statue, ladder and the Neriak bars are referenced and stay solid.
  - Before, this client stood a walker on a tree's trunk faces, which let a walker climb a Firiona swamp tree.
  - Doors are unchanged: how the engine sets a door's collision mode (eqgame.exe 0x1006c2b0) is unread, so a door keeps every face it had.
  - One step is inferred: a placement with an LOD list is taken to reach the sweep as one without does.
  - Labelled departure: the engine's ray tests still see those meshes, but this client's camera shares the walking world, so it passes through them too (follow-up row).
- **The Neriak bars stop a walker while shut** (eq-client #629, with eq-network #406's wall for open types 60-77). The engine makes five model names solid throughout, passable faces and all (EQGraphicsDX9.dll 0x10193510, read F4b): `LADDER*` and `IT66*` in any case, `SBDOOR103_*` as written, and exactly `HHCELL_DMSPRITEDEF` and `PORT1414_DMSPRITEDEF`. Before, every HHCELL face was flagged passable, so the bars stopped nothing. A click raises the linked pieces together, a walker passes under them, and a body a closing door overlaps is let out.
- A knight's Lay on Hands or Harm Touch waits as the Titanium program's does
  (read R49-29 b, checklist 6.626, slice B), with eq-network #433 in main's
  pin. The session now waits the program's own gem-9 timer: 10 s from a
  press, then the spell's recast
  after the server refreshes the gem, saying the program's 0x2efd while it
  runs. This client hands it the recast from the installed spell file
  (field 15, the replayed table on P99 once ready). The server's long reuse
  no longer holds the press: the button's hover shows it as "Server reuse
  N s" (this client's label, "(estimated)" where the session estimated it)
  and the button still dims while it runs, but the press goes after the
  local wait and the server decides.
- On Titanium, a right-click on a player inspects them, as the program's use
  routine ends (reads R49-16 and R49-16e, checklist 6.644).
  - The player is first considered, as before. Then, with Inspect Others
    on and nothing on the cursor, a player under 20 away (3D) is inspected
    through eq-network's new `InspectSpawn`. A player 20 or more away gets
    the program's line 0x305a naming them, in this client's words where the
    installation lacks the line.
  - Right-clicking yourself inspects you with no consider. Nothing is
    targeted.
  - The Mac-era and RoF2 programs are unread, so they only consider, as
    before.
  - Not modelled yet: the program's busy gate before any right-click use
    (mounted, dead, camping, a pending trade or merchant, certain windows
    open; read R49-16e), the trader branches, and the body types the
    consider skips.
- The Player window's mana and endurance percents read as the Titanium program's label provider makes them (read R49-37b, gap 3.9, checklist 6.529): current x 100 / maximum in whole numbers, cut toward zero, at most 100, shown as a bare number, and "0" while the maximum is 0. Before our estimate has a maximum they show "0" too (inferred: the program always knows it). The "%" after each is the skin's own text, which the program never hides, so this client no longer hides the Player window's signs; that rule, from the earlier 6.529 entry, was inferred and is withdrawn. Hit points keep their current text, as R49-37 didn't read them.
- A spawn whose model the installation lacks is drawn as the program draws it (read R49-37a, 0x43c84b): a Human of its gender, sized and footed as race 1 unless its race is 216 or 472. Before, it drew a marker. A carrier keeps its marker, and so does a race this client has no model name for yet, since that gap is ours.

- Languages train on TAKP and Quarm as the `EQMac` program does (checklist 6.597; eq-network #427, already in the pin). The program keeps its language minimum levels inside itself, so the client reads them from the installed program at its addresses, checks their shape, and hands them to the session. Without a table that passes, Mac language training stays shut. No table values are kept in this repository.
  - The training window lists only the languages the player already speaks. The program's gate runs before anything is sent, and each refusal says the program's line: too young for the language, no practice points, already mastered (naming the language), or at the guildmaster's limit. A purse short of the program's figure gets its coin line, in its colour.
  - A practice resolves at once, as the program does, since neither server answers it. The program's line for a first point or a further one names the guildmaster and the language, in its colour. The next profile replaces the prediction either way.
  - Scripts use the same practice command and meet the same gate.
  - Source-derived, not live. The first public use is attended.

- A Bard's own gem refresh starts no wait before the next spell, as the Titanium program's (0x458ed8 kind 3, read R49-21 c; checklist 6.642): it sets that wait to the refresh's time, where anyone else's adds the spell's recovery. It applies where the session offers eq-network's new `Capability::BardRefreshTimers`, with the Titanium song rules (P99 and stock `EQEmu`); the Mac-era servers keep the recovery. The spell's own recast still runs.
- Repinned eq-network from 231d67d to 4f35c9a, picking up #432 (Pick Pockets on a player follows the world's ruleset), #434 (tracking ends silently, 6.636), #433 (a knight's special waits as the program's, 6.626), #435 (the Mac-era arrival aboard a boat, not offered, 6.641), #439 (`Capability::BardRefreshTimers`, 6.642) and #442 (`ClientCommand::InspectSpawn`, inspecting a player by spawn ID for the Titanium right-click, 6.644; not used here yet).
- On TAKP and Quarm, a Tracking press now fills the track window itself, as the Mac-era program does (TAKP read 10c, checklist 6.619 client half): group members in the zone first, at any range, then every other player or NPC within the program's range. The range is skill × 10 + 500 in zone types 1, 2 and 5, and skill / 2 + 500 elsewhere, from the zone header's time type, with the read's above-100 term; before a header has given the type, the smaller range. Corpses, races 0x8f, 0x8d, 0x48, 0x49, 0x72 and 0x8e, invisible spawns and the player are left out, up to 1000 entries. No Mac server sends a list. The distance (a straight line), the visibility test (the invisible flag) and the list order (by spawn ID) are inferred; the actor +0x198 skip is unread. Titanium's press still waits for the server's list.
- On TAKP and Quarm, `/decline` refuses a waiting duel challenge, as the Mac-era program does (TAKP read 11h, checklist 6.622 client half). The session says the program's line for each state: dueling (0x33bd), declined (0x33be) or nothing to decline (0x33bf). A plain `/duel` there now sends the target as it stands, as the program does (read 11g), and the session gives the program's refusals for no target, the player or a corpse. Words after `/duel` are still refused on the Mac era, since the program's handling of them is unread. Titanium is unchanged, and RoF2 keeps this client's checks.
- `/toggleinspect` and the Inspect Others option as the Titanium program
  keeps them (read R49-16, checklist 6.574). `/toggleinspect on` and `off`
  set it; any other word or none says the usage lines 0x339a and 0x339b;
  each ends with 0x339c or 0x339d, in colour 0x111. Nothing is sent. The
  option is on by default and seeded from `InspectOthers` in `eqclient.ini`
  (first letter t, T or 1; missing is on), then kept per character, which
  is this client's choice (the original keeps one per installation).
  - **Inspections are always answered now.** The option gates only the
    player's own right-click inspects (6.644, next), not answering others,
    so the earlier session-only switch that stopped answering is gone.
  - Scripts can run it with `slash()`, and their reports list
    `inspect_others` with the other options.
- `/ttell` and `/whotarget` as the Titanium program takes them (read R49-18,
  checklist 6.528). `/ttell` says nothing with no words or no target; a
  target is taken by the name the server sent, refused (line 0x3322) when
  it has a `#` or `_` unless it is a creature's corpse, and cut at its
  apostrophe, so a player's corpse's tell goes to its owner; a tell to
  yourself or your own corpse gets line 0x3023 and is not sent.
  `/whotarget` lists any target as a typed `/who` of its name, ignoring any
  words, and says nothing with no target. Labelled: the program counts a
  creature that dies in view as a player's corpse and refuses it, where
  this client sends the tell. Mac-era and RoF2 keep this client's own
  rules. The code moves to `targeted.rs`.
- `/shield` follows the Titanium program's handler (checklist 6.517, read R49-22d). A Warrior of level 30 or more can name the player to shield, as `/shield Name`: the name is matched as `/assist Name` matches it, the shortest name it begins winning, and the target is left as it is. A name that matches no one says nothing. With no name, the target is shielded. The lines for another class or a lower level, for no target, and for naming or targeting yourself are the installation's own (strings 0xfc1, 0xfbf and 0xfc2, 0xcce and 0xfbe), with this client's words where the installation lacks them. As in the program, the client checks no distance, kind or recast; the server answers those. The Mac-era client's handler is unread there, so it keeps the earlier checks and words. The program's general "can act" test and its silence while a trade or certain windows are open are not modelled yet (row 6.517a), as for `/assist`.
- **The Use key now uses what is at the centre of the view, not the nearest door** (read R49-19, checklist 6.609). On Titanium (and RoF2, inferred) it casts the program's ray from the camera through the centre of the 3D view, the same pick a mouse click makes:
  - The first character the ray hits becomes the target. An NPC, or one the target setter refuses while no target stands, also gets what a right click on it does (a merchant, banker or guildmaster opens, a boat asks to pilot, else it is considered; no hail). A player or corpse that becomes the target is only targeted, as the program's key handler reads (0x462519).
  - With no character, a door on the same ray gets one click at the point the ray met it, and the session judges its reach from there, as for a mouse click. Nothing else is reached: an item on the ground or a world container opens only by its own click (read).
  - With neither, nothing happens and nothing is said.
  - **This changes scripts.** Use no longer finds the nearest door or item without facing it. A script's `press("U")` is the real key, so it goes the same way. Turn on the new quality-of-life setting **Use Picks Nearest** (off by default) to keep the old rule: the nearest door, item on the ground or world container within the same reach.
  - Inferred and labelled: the program's pick skips its own actor, its mount and actors with a "not pickable" bit; this skips what a mouse click skips.
  - EQMac keeps the nearest rule until its key is read. The status line's "use the door" hint shows only where Use takes the nearest thing.
- A Bard's song stop resets the gem timers as the Titanium program's stop does (0x40f06d, read R49-21 c; checklist 6.542). On each `WorldEvent::SongStopped`, which the session sends only under the Titanium song rules (P99, Titanium EQEmu), the timers of the gems whose spells have no recast end, and so does the shared recovery before any spell. A spell whose timing the installed data lacks keeps its timer. The stop is applied in order with the gem refreshes around it, so a refresh after it starts its timers again. Before, a press just after `/stopsong` could be refused with "Spell available in N s" where the program casts.
- A zone line that leads back into the same zone places the player at its landing on stock EQEmu too, as the Titanium program does (0x48aaa6, checklist 6.640, repin to eq-network 231d67d with #430). Before, the client waited for a server move that never came, so in qeynos2 the player fell down the Temple of Life shaft. The installed zone lines already checked P99's crossings, and now check stock EQEmu's. Quarm, TAKP and RoF2 refuse a same-zone line, as before.
  - The repin carries every eq-network change since 614d1c0. An item's cold resistance is scaled with the other bonuses (#418). A training refusal keeps this client's words; the program's line is the language-training client half's (#427). Movement sends no vertical speed of its own, so the session sends 0 as before (#423, the 6.617 client half's).
  - On Quarm and TAKP: another player's inspection says the program's line 0x57c naming them (#426), and the player's inspect note is now sent wherever the session answers inspections. The Mac era's `/decline` answers say the program's lines 0x33bd to 0x33bf (#429), though this client offers no `/decline` yet.
  - P99's expansion mask now arrives (#437, 0x3). Only character creation's race and class lists read it, and on P99 they are unchanged.
- Zones without a sky are lit as the original lights them, so the Erudin palace and other interiors are no longer too dark (Adam, 11-23). See [Zone lighting](docs/zone-lighting.md).
  - **Baked light:** each terrain vertex's colour from the zone file, and each placed object's colour track, is now drawn. Before, both were dropped at load.
  - **The engine's single-pass formula:** each vertex sums the ambient by its alpha past the 0.12 offset, its own light at full weight, and up to three point lights. The sum saturates once, then multiplies the texture.
  - **The ambient** comes from the zone header's time type, as in eqgame.exe 0x441295. Type 4 (the palace) gets 0.5 grey and other types 0.1. Types 1, 2 and 5 follow the day table, read from the installed eqgame.exe. Vision raises the ambient to the floor.
  - **Point lights:** the zone's placed lights and carried torches light zone geometry per vertex, worked out on the CPU, in place of Bevy's lights. Which lights each mesh takes is inferred until the engine's light lists are read.
  - **Tone curve:** the scene camera no longer applies one, inside or out, as the original applies none. Colour grading stays.
  - **Known departure:** the floor's fade while you carry a light isn't modelled.
- Petitions and reports as the Titanium program takes them (read R49-23,
  checklist 6.511, C1a), on eq-network #414.
  - **`/petition`** sends its words and echoes them in the installed line
    0x3025; with no words it prints 0x3332 and sends nothing. Our own "Your
    petition was sent." line stays for Mac-era servers, whose program is
    unread.
  - **`/guidehelp`** is the same text form, with lines 0xde8 and 0xde3.
  - **The petition window:** where the world turns it on, the program
    toggles a window and ignores the words. Which skin screen that is is
    unread, so this client takes the text form there: a departure, labelled,
    with a TODO.
  - **Typed Reports** (new setting, a departure, on until the report
    windows are built in C1b, then off): `/bugreport` and `/feedback` send
    the typed words, as before. The program ignores the words and opens its
    windows; with the setting off this client ignores them too and says it
    has no window yet. A bug report prints 0x22ae, or 0x22b0 with no words;
    feedback prints nothing, as the program's window does.
  - Feedback now carries the player's place and heading, which Titanium's
    feedback sends. Stock EQEmu now offers feedback and drops it, as it
    drops the program's. Project 1999 offers none of the three.
  - No repin of its own: it uses main's eq-network pin (614d1c0, #635),
    which carries `reports::petition_form` and the feedback's place.
- A Bard's song stop says the Titanium program's line (0x40f06d, read R49-21), from eq-network #421's `WorldEvent::SongStopped`. It shows in the program's colour 0x108, in the installation's words (string 0x318f), or this client's where the installation lacks them. A gem click that stops the song now shows that line, not a cast refusal. As read, the program hides the line when filter 9 holds 1, and so does this client, through the local filter gate (`chat_filters::hidden_locally`). That value is the Bard songs row's Hide option (read R49-48 e; see the fix above). On Titanium, where the program's line is the only one, this client's own "Song stop requested" and "Song stop unconfirmed" lines no longer show beside it. The Mac-era servers, which send no program line, keep them.
- A Bard's `/melody`, as the Titanium program's (0x472156, read R49-33 c; gap 3.5, plan approved with Y1 to Y4). It is offered where the session offers `Capability::Melody`, on P99 (by Adam's word) and Titanium EQEmu. Elsewhere it answers as an unknown game command does.
  - **`/melody 1 3 2`** clears the list, then, unless a song is sung, plays gems 1, 3 and 2 in turn. It presses the first at once through the same gem press as a click, with the same refusals and lines.
  - **Each refresh of the player's own gem** sends the song stop, then presses the next gem, cycling. Nothing else moves the melody (no timer, no retry), so with no refresh after a refused press it stalls ([I]; read R49-48 f is filed for the program's index on a refusal).
  - **`/melody` while a song is sung** sends only the stop. With no numbers it only clears the list.
  - **Gems 1 to 8** are taken. The program takes 9, which this client has no gem for. How the program splits the numbers isn't in the read, so a run of digits is one number here ([I]).
  - **Only a Bard's `/melody` does anything.** Anyone else's sends nothing and says nothing, as the program's.
  - **A gem click while singing** clears the list, the user's and a script's alike (0x47e8e0). A new admission starts with none. Scripts run it as typed: `slash("melody 1 2")`.
- `/pet target` and unknown `/pet` words, as read R49-22a reads the Titanium program (checklist 6.610, gap 3.5).
  - **`/pet target`** stays local and sends no pet order.
    - It targets the player's pet through the same selection a click on the pet uses.
    - It then says the program's line (string 0x3330). With no pet it says string 0x3323.
    - Both lines come from the installation, in this client's own words where the installation lacks them.
    - Before, no pet gave a refusal in our words. That the word is "target" is inferred (row 22a-iii).
  - **A `/pet` word that names no order** sends nothing and says nothing, as the program's sender skips it (0x49975b). Before, this client said "Unknown pet command".
  - **The Pet Info window:** the Options window's Pet Window Popup already decides whether a new pet shows the window (default on). That matches the program's auto setting; its default is row 22a-iv.
  - The network side, which sends an order with no pet, is eq-network #411. This client has no pet refusal of its own.
- Buffs landing on the player take the slot the Titanium program's whole slot finder gives them (checklist 6.612, read R49-22e, repin to eq-network #417). That includes step 4's replace in place, worked out from each effect's base, formula and max as 0x40f339 does, and step 6's eviction. The facts come from the installed spell data: effects, the Bard level and the band, with each held buff's stored level from its record.
  - A buff the program removes for the landing is dropped as a prediction. If the server's word still holds it afterwards (a record for it, or the next zone-in's table), its word stands, and the disagreement is logged with the rule and both spells (6.612 T1).
  - A value the client can't work out still leaves the landing unslotted. That covers a random formula, one that reads hit points, or one that needs a level we don't know. The old guess for a possible step-4 replace is gone.
- Seven local-settings slash commands work as the Titanium program's do (checklist 6.525, read R49-22c). They change only this client: nothing goes to a server, on any server type, and scripts can run each with `slash()`.
  - `/clearchat` clears the active chat window's view, silently. The history keeps its lines, so scripts, the log and other windows still have them.
  - `/showspelleffects` and `/combatmusic`: "off" turns the option off and any other word turns it on; with no word they give their usage. Each ends by saying where the option stands. `/combatmusic` now takes the read's words instead of toggling, and says the installation's lines. This client plays no combat music yet, so it changes nothing audible.
  - `/particledensity` takes 0 to 3, or a word starting OFF, LOW, MED or HIG, for the session only. This client draws spell particles fully or not at all, so level 0 hides them and 1 to 3 show them. It is its own flag: `/showspelleffects` still says what it said.
  - `/mousespeed N` keeps and reports the pointer speed as typed. This client leaves the pointer to the system, so it moves nothing.
  - `/chatfontsize 0` to `6` sets the chat's font. Labelled departure: the program sets only the active chat window's size, and this client sets one size for the whole chat. `/usercolor <kind> <red> <green> <blue>` sets a text colour (a word that is not a number keeps that channel), `/usercolor <kind> reset` puts it back, and `/usercolor help` or `page1` to `page7` list the kinds.
  - Lines with string ids come from the installation, with this client's words where it lacks them. The program's English-only lines are in this client's words. Choices are saved in this client's per-character settings, never in `eqclient.ini` or the UI ini.
- A Bard's song holds nothing back, as the Titanium program's doesn't (read R49-21; gap 3.5, checklist 6.442, 6.542). This repins eq-network to 33057d9 (#413, and #407's server filters), on P99 and Titanium EQEmu. The session now tells the client which song a Bard is singing (`WorldEvent::Singing`), and the client's own gates follow it:
  - **A gem press while singing** goes to the session, whatever the gem's timer or the mana, and the session stops the song and casts nothing, as the program's gem click does. A forget goes too.
  - **An item use while singing** isn't refused by the client; the session lets it go alongside the song.
  - **Memorizing while singing** isn't held back by the song ([I], read R49-48 a).
  - Any other cast holds as before, including an item cast started alongside the song.
  - The gem timers the program resets when a song stops are not reset yet (a labelled follow-up).
- The four new server filter kinds from eq-network #407 get this client's words on the filters page: Item speech, Strikethrough, Stuns and Swarm pet deaths. The rest of #407's client side comes with #624.

- Answer `/played` as the Titanium program does (read R49-8 a, checklist
  6.490b): the account's entitled time in years (line 0xe24), when the
  character was made (0x32a8) and its played days, hours and minutes
  (0x32af), from the profile's fields (eq-network #410), adding a minute
  each minute after the profile as the program does. The creation time's
  wording follows the program's `%#c` in the C locale (inferred). The
  Mac-era and RoF2 clients' `/played` is unread, so it's refused there
  for now.
- A Bard's item use now carries the song test from the installed spell data (gap 3.5, checklist 6.542, read R49-21b): the item's spell counts as the class's when the player's class level for it is neither 0 nor 255. The session uses it to choose, for an item's song it keeps, between sending the stop and ending it here. Without installed spell data, or without that spell's class levels, the session keeps its memorized test as before. Labelled: the program also needs the spell's byte +0x1c4 to be clear. That byte isn't mapped to a spells file field yet (read R49-48c), so a class spell with it set counts as a song here and not in the program.
- Keep the server filters as the Titanium program keeps them (read R49-2,
  checklist 6.494a to c), on eq-network #407.
  - **Rows and choices:** the Filters page lists the program's 28 rows in
    its order but swarm pets' deaths, which has no row there either, each
    stepping through its own choices in the program's order. Bad words start
    filtered, as there. The page takes the place of the skin's own Filters
    page, whose controls are not wired, so the window shows one Filters tab.
  - **Keys:** the options file keeps each row under the original's
    `eqclient.ini` key (`Channel00`, `BadWord`, `PCSpells` and the rest) as
    its choice's index; an index outside the row's choices gives its
    default. They stay per character, this client's choice (the original
    keeps one set per install). The `filter_<kind>` lines of the first
    filters change are no longer read, so **every saved filter choice
    falls back to its default once** after this update; set them again on
    the Filters page.
  - **`/filter`** shows the Options window on the Filters page, reading no
    words and sending nothing, as the program does.
  - **At once on Titanium:** a change goes to the server at once on EQEmu
    and P99 alike, as the program sends it again on every change; Mac-era
    servers take it at the next zone-in. P99's first use is attended.
  - **Scripts:** `filter.<kind>` reads a row and `click("filter", kind)`
    steps it.
  - **Page note:** shorter, and wrapped within the page (6.494d's look
    found it ran past the window's edge).
  - A hidden row hides only where the server honours it; the program's own
    local hiding (stuns, others' environmental lines, spell and damage
    lines) is the next change.
  - Uses main's eq-network pin, which carries #407; no repin of its own.
- Hide locally what the Titanium program hides by its filters, for the lines
  this client prints (read R49-2 d, checklist 6.494, C2). With **Missed me**
  hidden, another's melee attack on the player that does not land is not
  shown (the damage display's test at 0x4a6631; which outcomes it covers is
  inferred). The program's other local tests gate lines this client does not
  print yet (stuns, others' environmental damage, others' fights, others'
  spells, the bad-word mask): each is a named TODO at
  `chat_filters::hidden_locally`. Mac-era and RoF2 programs are unread and
  hide nothing locally.
- Show the session's chat pace (checklist 6.523, eq-network #354). Its
  refusal, "You are sending chat too fast. Wait N seconds.", is printed as
  the player's own line. A script fails at a step's line with those words
  when the pace holds chat that step sent: a `chat`, `social` or `gm` step,
  or a `slash` step whose typed line sent chat (`say`, `ooc` and the rest).
  The pace is this client's own: the Titanium program paces no chat (read
  R49-17), so it is a departure, not parity.
- Follow program read R49-6 on Titanium (checklist 6.492). Each duel outcome the session tells is the program's line in its colour, and `/duel` sends the target as it stands, with the session wording the result. The **Duel Answer Card** is a quality-of-life setting, on by default: Yes accepts as `/duel` does, No sends nothing, and off there is no card, as in the program. Scripts can answer it. A quest's coins are said one line per coin with the giver's name, then the reward sound plays (also for EQEmu's fixed sound record). A yell for help names where the yeller stands from your heading. A level lost is said, and a level gained plays its sound. Another spawn's stat increase has the program's line. `/lfg on` and `off` say the program's lines, and any other form is its usage line. `/motd` says the kept message in the program's line, and `/charinfo` names the bind zone in it. The Mac-era and RoF2 programs are unread and keep this client's words. Repins eq-network to bf7a4db.
- The Interface scale slider on the QoL page no longer swings between its ends while dragged.
  - **Cause:** each frame of a drag set the scale, which moved the Options window and the slider under a pointer that held still. The pointer then read near one end and then the other, so the scale flipped back and forth and could not be set back to 100%.
  - **Fix:** a setting that rescales the layout (`Level::rescales_layout`, the interface scale alone) is held on its slider while pressed. The thumb and value label show the held size, and the setting changes once as the press ends, by the mouse's release or a script's one-frame press. Closing the window mid-drag discards the held size. The other sliders still set as they move.
  - **Recovery:** right-click the slider for 100%, or type `/uiscale` (100%) or `/uiscale N` with N a 5% step from 50 to 200. Scripts can use `slash("uiscale 100")` or the slider as before. The options file's `ui_scale` key still works too.

- Mouse look in the chase view tilts as far as straight up or straight down again, at any zoom (checklist 6.606, Adam 11-23). The chase camera had kept the Titanium program's height model, from eye level to 30 units above the eyes, which at the ordinary zoom tilts only about 15 degrees and never looks up.
  - **Free Chase Tilt**, a new quality-of-life setting, on by default: a drag turns the chase camera around the eyes up to 89 degrees above or below level, and the wheel moves it along its sightline. Looking up, the camera swings below the eyes, never under the feet, and floors and walls still pull it in. An almost overhead view still zooms before it snaps into first person, and the far plane follows the camera out.
  - Turned off, the chase camera keeps the program's height model as before. In the Titanium program (read of 11-23, checklists 6.348 and 6.422), mouse look Y in that camera only zooms or moves its height, only the orbit cameras tilt, from about 45 degrees up to 84 down, and no third-person camera follows the character's look pitch. Straight up or down in every view is Adam's choice. First person looks straight up or down either way.
  - A script's `camera` step takes a pitch from -89 to 89 degrees, so a script can look up as a player can.

- `/loadskin <name>` switches the UI skin in game (checklist 6.605), as the official client's command does. The windows redraw from the new skin at once, and the choice stays the character's for later runs. A name matches the installation's `uifiles` folder whatever its letter case. A skin that isn't installed changes nothing and says so, and an unreadable line gives the usage. The official client's trailing `0` or `1` is accepted, and this client keeps window placements either way. The choice is saved in this client's settings folder, not in the installation's files. A skin loaded in game wins over `--ui-skin` until the player camps or plays another character or world, when `--ui-skin` applies again. What the official client says in reply isn't read, so the replies are this client's own words. Why: the Velious skin's inventory shows the bags alone, with no paperdoll, statistics or hit point and mana numbers, and its equipment sits in Hot Button window 1. `/loadskin default` brings the full inventory back without restarting.

- `/loadskin <name>` switches the UI skin in game (checklist 6.605), as the official client's command does. The windows redraw from the new skin at once, and the choice stays the character's for later runs. A name matches the installation's `uifiles` folder whatever its letter case. A skin that isn't installed changes nothing and says so, and an unreadable line gives the usage. The official client's trailing `0` or `1` is accepted, and this client keeps window placements either way. The choice is saved in this client's settings folder, not in the installation's files. A skin loaded in game wins over `--ui-skin` until the player camps or plays another character or world, when `--ui-skin` applies again. What the official client says in reply isn't read, so the replies are this client's own words. Why: the Velious skin's inventory shows the bags alone, with no paperdoll, statistics or hit point and mana numbers, and its equipment sits in Hot Button window 1. `/loadskin default` brings the full inventory back without restarting.
- Every other spawn's helm follows its own show-helm flag, as read R49-13 reads the Titanium program (checklist 6.513). This rebuilds #567 on main.
  - **The flag** comes from the spawn record's byte 139 and appearance kind 43, and the head slot's model is nothing while it is off. Players, NPCs and corpses alike: the program's head code has no distinction. `EQEmu` sends a player's own option, and for an NPC whether its helm texture is set.
  - **When it shows:** a kind 43 for another spawn only sets the flag, with no redraw, so its helm changes at that spawn's next head wear change (inferred, as the read gives).
  - **Your own** follows the Show My Helm option at once, as before.
  - The flag counts only where the session offers Show My Helm (`Capability::ShowingHelm`, stock `EQEmu`). Project 1999's records aren't checked, and `EQMac` and `RoF2` records never say it, so every helm shows there as before.
- Keep the latest title list (checklist 6.516), lifted onto main from #574. Where the session offers titles (stock EQEmu only), the core keeps the list the server last sent in this zone (`ClientWorld::titles`), forgotten on a zone change; elsewhere a list is ignored. Nothing asks for the list or chooses a title yet. Read R49-14 has now read the program's title window, but titles are outside Project 1999 and Quarm, so the window waits under Adam's 11-23 priority rule.

- Scripts can use the map's own controls (checklist 6.589), since a script may do whatever the player can (Adam, 11-23): the search boxes, the watch controls and rows, a spawn's marker, the inspector's Clear and Target, the landmarks and the presentation controls, as `map_search`, `map_watch`, `map_marker`, `map_inspector`, `map_target`, `map_landmarks` and `map_style` targets. Each click runs the map's own handler, so the Target button keeps its capability and range checks. A marker takes the spawn's admission, id and revision, which the report's new `map_markers` field lists for the 64 nearest spawns the map can place (a spawn with no finite position is left out, as the map leaves it out); a stale one is refused. Watches, landmarks and presentation are saved settings, and these clicks change them as a person's do.
- Destroy the coins on the cursor (gap 3.8, checklist 6.512), as the
  Titanium program's Destroy button does (read R49-11). With coins on the
  cursor and no item, **Destroy cursor item** asks first, with the
  installation's own question (string 0x80d), or our words where the
  installation lacks it. With no answer in 10 s the question closes as a No.
  On Yes it sends one `DestroyCoins` (eq-network #342) for the first kind on
  the cursor, the most valuable first, whole, as the program sends one move.
  - **Departure, labelled (6.512c):** the program then clears every kind on
    its cursor, including kinds it never told the server about. This client
    keeps those shown, as the server still holds them. Its own coin controls
    hold one kind on the cursor at a time, so two kinds come only from what
    the server says the cursor holds.
  - The program skips the question when its ini `Destroy` key is set. That
    option is row 6.512b, not built here.
  - Where the session doesn't offer `Capability::DestroyingCoins` (all but
    stock EQEmu for now) it says "This server does not take destroying
    coins." and asks nothing. An item on the cursor is destroyed as before;
    its question in the program's own string (0x7fb) and timeout is row
    6.512d.
  - Any change to the cursor's coins cancels the question. Scripts click the
    same control and dialog, so they destroy coins as they destroy items,
    and a script that answers nothing gets the timeout's No.
- Send petitions, bug reports and feedback from a typed line (gap list 3.6,
  recording checklist 6.511). `/petition`, `/bugreport` (also `/bug`) and
  `/feedback` with their words send `SendPetition`, `ReportBug` and
  `SendFeedback` where the session offers them, which today is stock EQEmu
  for petitions and bug reports. A bug report's leading `word:` names its
  category where it is one, else the line is the text under Other; it
  carries the player's place and heading and the selected entity. A typed
  line sends a report, whoever types it: the keyboard, a social's line or a
  script's `slash()` step, since a script may do whatever the player can.
  A button's game command answers as before.
  Stock EQEmu says nothing on success, so this client's own line says the
  petition or bug report was sent; feedback gets none. Refusals from the
  session show in chat. Repins eq-network to 66900af (#339), which also
  brings the duel offer and `/surname` answers and the session's report of
  each server message it could not read (none of them shown or logged yet).

- Keep server filters per character and give them to the session (parity
  item 6, recording checklist 6.494). Options gains a Filters page with one
  row per kind the generation's packet has a word for (24 on Titanium, 16 on
  Mac-era servers): a button steps through the kind's modes and a label says
  the current one. The modes are kept as `filter_<kind>` lines in the
  character's options file; a mode no generation can say keeps the default,
  which is the packet sent before. The character list gives the session the
  chosen character's saved set, so the first zone-in carries it; a change in
  play is sent at once where the session offers it (EQEmu) and otherwise
  goes with the next zone-in, as the page's note says. The kinds, words and
  page are this client's own until the official options, ini keys and
  `/filter` forms are read (6.494a to c); `/filter` answers that it is not
  taken that way yet.
- Drowning and lava now hurt on every Titanium server, public EQEmu and
  P99 included, as the Titanium program reports them on any server
  (eq-network's liquid change; read R25). **Characters on public servers
  can now drown and burn with this client.** Take Environmental Damage,
  on by default, still withholds every report; a test shows a P99-style
  session reports neither liquid with it off. `docs/settings.md` says so.
  Inferred parts are under checklist 6.491.
  - **The program's lines (reads R49-3 e and R49-3b).** After each of its
    own reports on a Titanium session, the client prints the program's
    amount line, then the record's own line for the type, in the
    program's colours: falls, drowning, lava, zone 200's lava and cold.
    The death path sends no record, so it prints the amount line alone.
  - **A record the server sends** for the player (a trap's, or `EQEmu`'s
    echo of the player's own non-fall record) prints the program's line
    for its type in place of a melee line. A trap's line is chosen by the
    record's spell field, as the program does. `EQEmu`'s echo prints the
    line a second time, as the official client does there, so log
    parsers read the same lines.
  - **Departure, labelled (6.491f):** the program takes an echoed
    record's amount off its local HP a second time. This client keeps HP
    the server's, so it does not.
  - **A drowning record from the server empties the air counter** while
    the head is under, as the program's does.
  - **The tick** runs strictly more than a second after the last, as the
    program's `> 1000 ms` (read R49-3 a).
  - **Lava takes any resist,** a negative one included, as the program's
    arithmetic does. Zone 200's type-244 heat and cold (type 246) have
    their formulas in `environment` but nothing samples them: zone 200
    needs disease resistance, and cold's regions wait on read R49-26.
  - Other players' environmental lines, which the program builds with
    their name under chat filter 0x11, are row 6.491g, not built here.
  - Repin eq-network to c52bc91, its main with #326 merged. It brings
    `WorldEvent::HazardReported` and `TRAP_DAMAGE_KIND`.
- `/guildstatus` is offered, as read R49-6k reads it (checklist 6.575).
  - The Titanium program answers it itself and sends nothing: for the player a typed name finds (`/guildstatus Name`, ignoring case), or else for the target.
  - Lines 12256, 12257 and 12258 give the rank (member, officer, leader) with the name and the guild. 12259 gives the name alone for any other rank, and 12260 refuses a missing spawn, one that isn't a player, or a game master. All come in message type 0x111.
  - A player in no guild gets this client's own words, because the program's are its own and not in the strings.
  - Still inferred: that +0x256 is the GM flag (read R49-4 takes it so), and the name lookup's exact rule. Anonymity isn't tested, so an anonymous player's guild shows as the server sent it. The Mac client's answer wasn't read, so it is refused there for now.

- Scripts can use the map's own controls (checklist 6.589), since a script may do whatever the player can (Adam, 11-23): the search boxes, the watch controls and rows, a spawn's marker, the inspector's Clear and Target, the landmarks and the presentation controls, as `map_search`, `map_watch`, `map_marker`, `map_inspector`, `map_target`, `map_landmarks` and `map_style` targets. Each click runs the map's own handler, so the Target button keeps its capability and range checks. A marker takes the spawn's admission, id and revision, which the report's new `map_markers` field lists for the 64 nearest spawns; a stale one is refused. Watches, landmarks and presentation are saved settings, and these clicks change them as a person's do.

- Speak and hear languages as the Titanium program does (checklist 6.495, reads R49-4, R49-4b and R49-4m). This replaces the unmerged design of #558.
  - **The choice.** Each chat window speaks a language of its own, an index into the languages the character knows, for the session only. It is never saved, and there is no setting for it (Adam, 11-23).
  - **`/language`.** The installed lines 0x33cc, 0x33cd and 0x33ce, in message type 0x111. The help word lists the languages, nothing says the current one, and a number chooses one. Scripts use `slash("language ...")`.
  - **The send.** Every channel carries the active window's language. The skill is worded by eq-network's `Tongue::spoken`: your skill less intoxication >> 2, or 100 for a game master. A hail goes out in it too.
  - **Hearing.** Lines are tagged with 0x583 (the name) or 0x584 (unknown), and language 0 has no tag. Then two garble stages run:
    - the speaker's stage: this client's own short-word list, then the program's per-letter rule;
    - the listener's stage, only where the world's log-server switch is on.
  - **Not garbled:** channels 6 and 14, and any line when a game master is on either side. A game master sender is found by name in the zone (inferred).
  - **The away reply.** While AFK, a tell that got through the ignore list gets 0x58b back. The test for an away reply (0x589 or 0x58a at the start) reads the tell as it arrived, before any garble, so two away players never answer each other.
  - **Letters.** A random letter is a backtick or 'a' to 'y' in Titanium's speaker stage (R49-4b's `0x60 + 0x40cbb2(0, 0x19)`, whose draw includes both ends, as the random-bounds read confirms) and in both Mac stages, and 'a' to 'y' in Titanium's listener stage. A roll of 99 or 100 makes a space of any letter but a word's first with no space beside it, its last letter included.
  - **Inferred or left out:**
    - on the Mac client, `/language`, the send and the speaker stage follow the Titanium read;
    - an unlabelled program flag at the gate is taken as 0;
    - the program's bad-word mask is left out (no profanity filter here);
    - your own lines are never garbled;
    - the pet speaking as you on channel 8 is not built yet.
  - **Repin:** eq-network to #405, for `Tongue::spoken`'s `Speaker`, `PlayerState::intoxication` and `WorldRules::listener_garble`.
- The window's title bar says **Marginal Advantage** (and **Marginal
  Advantage offline viewer** for the offline viewer) in place of
  `eq-client` (eq-client #447).
- **Zone Anywhere** (`zone_anywhere`, off) in the QoL page's Dangerous
  section, a gameplay departure (eq-client #448). It would let the player
  cross a zone line whatever level the zone asks for. That the official
  client turns players away below a zone's level is inferred, not read; this
  client blocks no crossing today, so the setting changes nothing yet.
- Say the server's message of the day again with `/motd` (checklist
  6.520). The message the world sent on this connection is said again as it
  came, to the same tab and colour, and is not kept as a new one; a new
  connection, to the same server or another, never says the old one.
  Without one, this client's line says "There is no message of the day."
  It sends nothing, on any server. The program's handler (0x46f698) is
  unread, so that it says the world's message and not the guild's, and
  that words after it are ignored, is inferred (pending R49-6j). A script
  may run `slash("motd")`, as it may `/loc` and `/time`.

- Say the player looks for a group with `/lfg` (checklist 6.515), where
  the session offers it (stock `EQEmu`, eq-network #344). Bare `/lfg`
  turns the flag over; `/lfg on` and `/lfg off` set it. Those two words
  are this client's forms, inferred until the program's handler is read
  (R49-6i), and any other word is refused in this client's words with
  nothing sent. No level range or comment is sent. The session tells each
  change, and the chat says "You are now looking for a group." or "You
  are no longer looking for a group." (this client's words, pending
  R49-6i). A social, a hotbutton or a script's `slash()` can send it, as
  typing does (6.584). Repins eq-network to #344's head; its chat channel events wait in
  the ignore arm for that thread's PR.

- Challenge the player targeted to a duel with `/duel` (checklist 6.492b),
  where the session offers it (stock `EQEmu`, eq-network #338). It sends
  `ChallengeDuel` only when another player in the zone is targeted, and
  says this client's line otherwise ("You must first target another player
  to challenge to a duel."). Words after `/duel` send nothing and say so,
  since the program may challenge by name and the target could be someone
  else. No line is said on sending: whether the program says one is
  unread. Every line is pending R49-6h. A social, a hotbutton or a script's
  `slash()` can send it, as typing does (6.584). Repins eq-network to
  e2e9a02 (#338); its surname and staff report events wait in the ignore
  arm for those threads' PRs, and the viewer drops its gap log events
  untraced (a gap's sample can hold other players' chat or names) until
  eq-client #563 takes them.

- Answer another player's challenge to a duel, and tell the news the
  client used to drop (checklist 6.492). Where the session asks (stock
  `EQEmu`, eq-network #328), the skin's confirmation dialog asks "<name>
  challenges you to a duel. Do you accept?" after a resurrection and a
  translocate. Only the player's own click on Yes accepts: a script step
  that reaches the dialog's Yes, by any name and by click, right-click or
  held click, is refused in this client's words and stops the script,
  while a scripted No still declines. No setting or key answers it. The
  question has no local deadline. A challenger not in the spawn list is
  "Someone". `InstalledClient::duel_offer()` names the installed client's
  string where it is read; it is None for every generation until R49-6a.
  The chat now tells, in this client's words until the program's strings
  and colours are read (pending R49-6a, 6d, 6f and 6g):
  - a challenge with no question to answer;
  - the player's own duel beginning;
  - a TAKP client turning the player's challenge down;
  - a nearby player's yell for help;
  - each stat a quest changed, with no number, since the record does not
    say whether it is the new value or the rise;
  - the coins a quest or task gave.
  The server sends no line of its own for any of these. Becoming a corpse
  stays unhandled until R49-6e. Repins eq-network to c7ac7ea (#328); its
  Apply Poison and server filter events are ignored here until eq-client
  #556 and #560 take them, and outgoing chat names `Tongue::COMMON`.

- Add RoF2 as a placeholder generation, following eq-network's
  (`GameDialect::Rof2`, `ServerProtocol::EqEmuRof2`). `InstalledClient::Rof2`
  is in `InstalledClient::ALL` but has no marker files, so no folder is ever
  detected as it, and the installation warnings name only generations with
  markers, as before. No preset offers or names `EqEmuRof2`, and eq-network
  refuses a configuration naming it. Each rule without a read of RoF2's
  program is absent, or Titanium's on its own arm marked
  `inferred for RoF2 (6.489)`. The skill rules read through a private
  `Program` (Titanium, `EQMac`). Repins eq-network for the placeholder.
  Nothing a player can reach changes.
- Take `/autoinventory`, `/hidecorpses` and a plain `/assist` as the
  Titanium handlers do (read R46). `/autoinventory` puts the cursor item in
  the first place the program's order finds, worn slots first, then the
  general slots and bags, in one move; with no room it prints the installed
  line and the item stays. `/hidecorpses` hides the corpses present but
  yours, or but yours and your group's, once; any other word shows them
  all again, and a new zone forgets what was hidden. The third word, whose
  flag is unread, is answered as not taken yet. A hidden corpse isn't
  drawn or picked by the mouse, and a name still finds it. A plain
  `/assist` with no target prints the installed two lines and sends
  nothing; a server that takes no assist keeps its earlier answers. The
  Mac-era client keeps its earlier answers. Inferred parts are
  under checklist 6.490. Networking pinned to 126b2c7 (eq-network #324).
  - After read R49-8, on a Titanium installation:
    - `/assist Name` looks the word up as the program does (0x47981d): any
      spawn whose name starts with it, the shortest first. It sends the
      assist for that spawn without changing the target. No match is
      silent; the player's own name prints line 0x57b and sends nothing.
      The main-assist words keep this client's answer.
    - Attack On Assist (`attack_on_assist`, default off, inferred): when on,
      the assist answer that sets the target starts auto attack through the
      attack key's own refusals. `/assist on` and `/assist off` set it.
    - `/autoinventory` with coins on the cursor puts them in the purse, one
      move of that kind, whole, and is silent past a billion of the kind.
      The inventory window's put-away button runs the same routine.
    - `/hidecorpses`' third word sets the looted-corpse mode: when the loot
      window closes, the corpse just looted is hidden unless it is yours.
      It doesn't hide corpses as they arrive. The show-all word and a new
      zone clear it (both inferred).

- Make every client-generation decision exhaustive, so adding a third
  generation (RoF2 is planned) breaks each place that must decide what it
  does instead of taking another generation's branch. The 31 one-variant
  checks on `InstalledClient` and `GameDialect` are `match`es naming every
  variant, and a test refuses new ones. Installation detection checks every
  generation in `InstalledClient::ALL`, and every installed archive is found
  through one module (`eq-client-assets/src/archives.rs`), still S3D only.
  Repins eq-network for its exhaustive `GameDialect` and `ServerProtocol`.
  No behaviour changes.

- Take the 88 social emotes and disciplines as the Titanium client does
  (reads R47 to R48c). An emote's first word picks its target: any spawn
  whose name it begins, the shortest name winning, or the current target
  with no word or the installed "my target" word. A target past 60 units
  (flat, origin to origin) is refused, as is a still emote (`/wave`,
  `/cheer`, `/frown`, `/gesture`) while moving or not standing. The text
  goes out as OP_Emote, the player's own line prints in the emote colour,
  and the animation is sent and played while standing still. Two or more
  words after the target replace the emote's own words. `/discipline` (and
  `/disc`) with no word lists the known disciplines whose timers run; with a
  word it uses the first known discipline the word begins. The new Combat
  Abilities window, opened from the EQ menu, lists the known disciplines with their time left: a click
  uses one, and a hold or Ctrl and a number puts it on the action bar. The
  typed command, the window, a hotkey and an Actions window button share one
  use: a discipline you don't know, can't use at your level or class, or
  that isn't flagged in the spell file is refused silently; one on its timer
  prints the time left; a timed self discipline while one is running prints
  its line; otherwise the cast goes out from slot 10 at the current target,
  or none, and like a gem cast it waits while a cast is under way or not yet
  acknowledged. Any discipline the server lists works, not only Evasive and
  Defensive. The Actions window's picker no longer offers disciplines, which
  have their own window now; a button that held one keeps it. Inferred parts
  are under checklist 6.488. This client's words where the installation has
  no line: "uses /NAME", "You use /NAME" (and "on TARGET"), "Stand still to
  do that.", "Nobody by that name is near.", "Your target is too far away
  for that.", "Your class has no disciplines.", "NAME can be used again in
  Mm Ss." (with hours, "Hh Mm Ss"), "You can't use that discipline right
  now." The Mac-era client keeps its earlier answers. Networking pinned to
  2865334 (eq-network #319, #320, #321, #322), which also settles a
  destroyed item on servers that confirm by silence; an emote goes out as
  the program built it, spaces kept, and its own line prints once. A social may now run `/target`,
  `/assist`, `/camp` and `/quit`, as the original's socials do; `/exit` and
  `/social` stay refused inside one.

- Take the Titanium slash forms socials and hotbuttons use (reads R45,
  R45b). Social lines run a tenth of a second apart, as the original's
  runner steps them, and `/pause` takes 1 to 600 tenths, larger or smaller
  numbers clamped. New commands, in a social or the chat: `/yell` (sends the
  empty 0x61ef and says "You yell for help."), `/stopcast` (sends the empty
  0x4839, as `/stopsong` does; refused while mounted, where any buff with
  the summon-mount effect, or with effects the spell data can't name, stands
  in for the program's own mount test), `/doability 1` to `10` (the Actions
  window's buttons, 1 to 6 Abilities and 7 to 10 Combat), `/memspellset`
  (a saved set by number or name start; it opens the Spellbook) and
  `/hotbutton NAME [COLOUR] TEXT` (writes the social and puts it on the
  cursor; the name is cut to 15 characters). The inferred parts are under
  checklist 6.487. Lines the installation has no string for are in this
  client's words: "You yell for help.", "You can't stop casting now.",
  "Use /doability 1 through 10.", "No spell set has that name or number.",
  "Made hotbutton NAME.", "Every hotbutton is taken." and the four
  `/hotbutton` help lines. Networking pinned to 57a87f6 (eq-network #318).

- Ask before looting a NO DROP item, as the Titanium client does (read
  R45b). This is a visible change to everyday looting: a click on a NO DROP
  item from a corpse that isn't yours now opens the confirmation dialog, and
  only Yes loots it. A question left 20 seconds loots nothing. `/lootnodrop`
  picks when it asks, by the words of the installed client's three lines or
  this client's `always` (always asks), `sometimes` (asks only about an item
  your class or race can't use) and `never` (never asks); with no word, or
  a word that names none, it lists the three. The choice is saved with this
  client's options for the character. It starts from the installed
  `eqclient.ini`'s `LootNoDrop`, and where there is none from `always`, which
  the program read doesn't give (inferred, checklist 6.487). Loot all takes
  what doesn't ask and leaves the rest for their own clicks. Whether the
  item is NO DROP is read from its flag, and whether the corpse is yours
  from its name, where the program's own tests are unread (6.487). The
Mac-era servers loot as before, as that client's loot click is unread, and
  `/lootnodrop` answers there as it did.

- Refuse untargetable spawns as the Titanium client does (read R44). On
  EQEmu and P99, a spawn whose body type the original's target setter
  refuses (11, 60, 65 and 67: EQEmu's zone controller and other utility
  spawns) is never chosen. A click on one keeps the current target, with no
  line and nothing sent, and doesn't pick the spawn behind it. Target Next
  and `/target` pass over it, and a script's `target()` finds nothing, as
  for a spawn that isn't there (inferred for these paths until their
  handlers are read; checklist 6.486). There is no interaction with body
  types 11, 65 and 67. A target the server sets is kept whatever its body
  type. Body types above 64 are neither drawn nor named, as the original's
  per-spawn update skips them; See Invisible doesn't reveal them, and only
  the QoL Show Invisible Entities does (whether the original draws their
  model is inferred, 6.486). The Mac-era servers target as before.
  Networking pinned to d0333db (eq-network #317).

- Swim as the Titanium client does (reads R33, R33b, R39, R41). Water now
  keeps the body's velocity from frame to frame and damps it, gravity still
  pulls in water so an idle swimmer slowly sinks (about 0.67 units a
  second), and the Swimming skill adds to swim speed: at run 0.7, level
  swimming goes from 4.7 units a second to 7 untrained and 17 at skill 100.
  Looking up or down adds a climb or a dive without slowing forward travel,
  a held jump pushes up at the original's rate, and rising out of the water
  falls back in as an ordinary fall. Water is stepped at a fixed 60 times a
  second (checklist 6.483). In thegrey a head out of water can't breathe,
  as in the original. Gills for Days still turns the air counter off.
  Characters in water now swim when moving and tread water when still,
  sinking or on the bottom, instead of walking and standing (read R43;
  checklist 6.485). Needs eq-network's per-axis swim bound.
- A jump never stands a seated player or ends a feign held standing (checklist 6.600, Adam 11-23: "jumping does not stand, just as jumping from sitting does not stand").
  - **Seated jump:** a jump press while sitting or kneeling to loot does nothing and stands no one, as the original client's jump waits on the can-move flag (read R19 c). The Mac-era client is inferred the same. With Allow Auto-Stand on, forward still stands a sitter.
  - **Feign held standing:** with Move While Feigned on, a jump from standing still keeps its crouch's wait but sends no duck or stand, so the feign holds. The session's new `FeignHeld` report says when one is held. Without the option, a feigned player lies, and a lying jump stays blocked.
  - The Move While Feigned text in the settings and the guide now says a jump keeps the feign.
- Repin eq-network to 86970af, its main with #398 merged (6.599). The repin brings `WorldEvent::FeignHeld`, the seated-jump refusal, and eq-network main through b9a5668. That includes the Quarm and TAKP offers 6.580 to 6.598 and the 6.602 boat-control read. It also brings `TrainingOffer::price_scale`, which is None in every literal here.
- Play each zone's music and ambient sound from the installation's own files (item 6.503).
  - **Emitters** follow the Titanium program's loader (read R49-7 first pass and its engine follow-up). `eq-client-assets` reads `<zone>_sounds.eff`'s 84-byte records:
    - one emitter for a type-2 record or matching day and night fields, else a day one and a night one, each with its own type, sound, delay and volume;
    - a radius below 0 reaches 10,000;
    - positions are in the files' own frame, whose x and y are the server's y and x (inferred from the local look, where qeytoqrg's regions met the ground only swapped);
    - a delay above 0 repeats after delay + 500 plus a random share;
    - a positive volume is a millibel attenuation (2000 is a tenth, above 10000 silent); otherwise 0.2 for type 0 and 1.0 for the rest.
    - a music record's sound number of 0 or more is the `<zone>.xmi` sequence it plays, counted from 0 (read on the music sign: 0x44bc19 to 0x4c6a99). A negative number names an `mp3index.txt` entry, which this client does not play yet; it is logged once a zone.
  - **The bank.** `<zone>_sndbnk.eff`'s EMIT list is numbered from 1 and LOOP from 162, with CR and spaces stripped. Inferred and labelled: the linear falloff, a bank name's `.wav`, the ms unit, a delay of 0 looping, and ids 32 to 161.
  - **Voices.** Emitters play on at most eight voices of their own, so cues always keep theirs.
  - **Music.** The music region the player stands in plays through `rustysynth` 1.3.8 (MIT) on a SoundFont the player names with `--soundfont`. There is no music without one, a stated departure. The `.sf2` files an installation may ship are refused by `rustysynth` as they stand, so the player names another. Regions follow the program's chooser (read on zone music tracks): the smallest sphere the player is in wins, night is the hour below 5 or above 18, a switch fades over 1500 ms and leaving every region over the record's +0x44 / +0x48 (at most 20000 ms), and EnvSounds off silences music regions too. A new track's fade-in (+0x4c) is inferred and not applied.
  - **Options.** New per-character options: Music, Music Volume (wired to the skin's slider), Environment Sounds and Combat Music. A character without its own choice seeds them from `eqclient.ini`'s `Music` (0 is off), `EnvSounds` and `CombatMusic`.
  - `/combatmusic` toggles and saves combat music, saying in this client's words that it plays none yet.
  - A `nosound.txt` in the installation turns all sound off.
  - Unknown record types and negative (mp3-list) music ids are logged once a zone and not played. Everything stops on a zone change, camp, logout or lost connection.


- Scripts can click spawns, ground objects and doors in the world by id (checklist 6.587), since a script may do whatever the player can (Adam, 11-23). `click("spawn", admission, id, revision)` targets a spawn (two of one name included), `right_click` loots, trades, boards or considers it without changing the target, `click("object", admission, drop_id)` picks up an item or opens a world container, and `click("door", admission, id)` makes a door's two clicks. Each click goes through the scene's own pick, with the script's pointer as the cursor: it acts only where the pick names that same thing right now, so a thing behind a wall, off screen or under a window is refused and nothing is sent. The report's surroundings line gives the admission and each nearby spawn's click tuple. A run that stops mid-click hands the scene back the real pointer the next frame.
- Apply a poison by right-clicking it (item type 42) in a top-level slot or on the cursor, as the Titanium program does it (6.493, read R49-1). eq-network's session sits the player, waits 10 s seated and sends; this client prints the program's lines: the start (0x305e), the refusals that carry one (0x305f no skill, 0x305d not sitting) and a posture change's cancel (0x30d1), all in colour 0x111, and the server's answer (0x3269 applied, 0x326a failed) in colour 0x10e. A poison in a bag falls to the ordinary item use. The sit is the session's posture event; scripts reach the same right-click path and notices. The wait is effect 234's total (6.493b, read R49-1f): this client sums the effect from buffs (type-4 records negated, as 0x41002f) and usable AAs (0x40feaa), not worn items, and tells the session (`ClientCommand::PoisonWait`, eq-network #404) whenever it changes; where any part is unknown it tells None and the session keeps 10 s. No script, slash line or social can post the total. Repin eq-network to bf7a4db (its main with #402 and #404), bringing `WorldEvent::PoisonStarted` / `PoisonInterrupted`, `ClientCommand::PoisonWait`, `DuelNews`, the player's `intoxication` and `ToggleStance`.

- Scripts can read the group window, the effects window and the last tell (checklist 6.593, O2).
  - **Group:** `group.present`, `group.count`, and `group.member1.name` to `group.member5.hp_percent`.
  - **Effects:** `buffs.count`, and `buff1.spell` to `buff50.spell` in the window's order.
  - **Tells:** `chat.last_tell` and `chat.last_tell_from`. Like every field, each reads only what a window already shows.
  - **Kept private:** a run that reads the tells writes neither to a log, a `report()` line, its events (which the control status and Runbook export carry) or a gap record, and a test checks it.

- Escape on the login screen quits the game when nothing is logging in, as the official client's does (checklist 6.601, Adam 11-23; the Mac-era client's the same, inferred). Anything else on the screen takes the press first: an open window or the corner menu closes, and a login under way stops. The Escape that brings character select back to the login screen never also quits; the next one does.

- The player chooses how long a script run may go, on every server (checklist 6.594; Adam, 11-23: "If people want to script indefinitely, let them").
  - **Choices:** the default keeps today's bounds (15 minutes, 5,000 statements, 500 actions, loops of 100). A number of minutes from 1 to 1440 caps the time and lifts those counts, and no limit lifts them all.
  - **Where it's set:** only the workbench's length selector, which starts at the default on each launch, and the new `--script-run-length=default|MINUTES|none`. No statement or file line can set or raise it.
  - **What stays:** every length keeps the same action, chat and server paces, per-step waits, input rules and local-only `gm` fixtures. Stop always ends the run on the next frame and releases held input. The history stays at 64 entries.
  - **Loops:** `while condition:` may leave out `limit=`. Under the default length its 5,000 statements still bound it. `range()` takes counts past 100 under a longer length.
  - **Execution tab:** the status line shows the time so far and the length chosen.

- Scripts can read the gem bar and the time (checklist 6.592, O1b). `gem1.spell` to `gem8.spell` name each gem's spell, and `gem1.ready` to `gem8.ready` say whether the gem is lit by the gem bar's own rule. `time.hour`, `time.minute`, `time.day`, `time.month` and `time.year` read what `/time` tells, with the installed client's hour, and are unknown where `/time` says the time can't be told.

- Scripts can order and delete spellbook entries (checklist 6.588): `click("book_edit", "earlier" | "later" | "delete" | "confirm" | "cancel")` presses the spellbook's own buttons for the chosen row. A button the session doesn't offer (deletion on P99) is refused with the greyed button's reason, and nothing is sent.

- Scripts can read more of what the player sees (checklist 6.592, O1), since a script may do whatever the player can (Adam, 11-23).
  - The new fields are `player.hp_percent`, `player.posture`, `player.casting`, `player.stunned`, `player.loc_x`, `player.loc_y` and `player.loc_z` (as `/loc` gives them), `player.exp_percent`, and the purse's `player.platinum`, `player.gold`, `player.silver` and `player.copper`.
  - The target adds `target.hp_percent`, `target.kind` and `target.con` (after a consider), and the pet adds `pet.present`, `pet.name` and `pet.hp_percent`.
  - Each field reads only what a window or typed command already shows. A target's distance and level, and the player's weight and heading, have no field, because nothing on screen gives them. Each field keeps the existing unknown and stale rules.

- Scripts can click with Shift, Ctrl or Alt held (checklist 6.586). `click_with(keys, target...)` and `right_click_with(keys, target...)` take `"shift"`, `"ctrl"`, `"alt"` or a chord of them. The keys go down with the button's press and up the frame after its release, through the same input a person's keys use, so every window reads them unchanged. That reaches an item's click effect (Alt + right-click), whole-stack and single-item moves, all-coin moves and link composing, which no script could do before (Adam 11-23: scripts may do whatever a player can). A run stopped mid-click releases the keys.

- A script's `slash(...)` line runs exactly as a typed one (checklist 6.584), since a script may do whatever the player can (Adam, 11-23).
  - The step takes any line the player could type, up to the chat line's 512 bytes and without control characters, instead of a list of allowed commands.
  - The line goes through the chat line's own path: abbreviations first, then `/reply`, `/rtarget`, `/friend`, `/ignore`, `/who all friends`, sharing, `/follow`, `/quit` and `/exit`, the client's own commands, the game commands and the chat words. The same rules, paces and refusals apply, and the line carries the script's admission.
  - A social, however it is spelled, still goes through the named `social` step.

- Scripts can read the AA facts (checklist 6.582). `report([label])` logs a new "Script alternate advancement report" line with an `alternate_advancement` object, numbers only: Titanium's definition count, selections, trainable ranks with their cost, activatable ranks, points, progress, unspent points and timers, and the Mac client's ranks, selections, points, progress and timers. Each list gives at most 64 entries and its full count. The core gains `definition_count`, `selections` and `activatable`, for display only.
- Repin eq-network to 2c89198, keeping today's behaviour apart from the AA requests (checklist 6.581). A local EQEmu or local TAKP session now offers the AA requests, so `train_aa`, `activate_aa` and `aa_split` go there; everywhere else they are refused as before. On the Mac-era client only the split goes. The repin also brings Quarm giving, groups, listing and translocate from Quarm's own handlers (6.576), TAKP looting from its own corpse handlers (6.577), and the hosts' script holds lifted in the docs (6.578). These add no event: the client already handles each one.
- Scripts may chat, emote, roll, run socials and send `gm` lines on any server (checklist 6.579), since a script may do whatever the player can (Adam, 11-23). `chat(...)`, `slash("emote ...")`, `slash("random ...")`, `social(...)` and plain `gm(...)` steps no longer need a local test session: a `gm` line goes as a typed `#` line would. They still need a character in the world, and the session's chat pace holds whatever sends a line. Only the `gm` fixture forms (spawn, depop, guild, stun, setlanguage, traindisc) keep the local test session. A synthetic chat submission or hotbar press of a social still points to the named `social` step.

- Repin eq-network to b631816, keeping today's behaviour (checklist 6.572). The repin brings the bandolier sets, the swap and belt use (all unoffered), and augments read from Titanium item records (6.570).
  - **Augments:** an augmented item no longer makes the inventory unreadable. `InventoryItem::augments` is filled in every literal.
  - **Weight:** the session's new `WeightUnavailable::Augments` reads exactly as `Container` does: an unknown load, never a lighter one. A worn augmented item makes equipped stats unconfirmed, so the speed inputs stay unproven.
  - **Ignored for now:** `WorldEvent::BandoliersUnknown` and `BandolierRefused` go in the ignore arm with the bandolier sets, whose windows are parked (P99 and Quarm features first).

- `/toggleinspect` built, held for read (checklist 6.574).
  - The client keeps an InspectOthers option, on by default, which is today's behaviour: it answers others' inspections whenever the character's note is known.
  - While the option is off, the session is told no note, so it answers no one. eq-network already treats that as no answer.
  - The command stays unoffered behind `TOGGLE_INSPECT_READ`, so it answers "This client does not take /toggleinspect that way yet" as before. Read R49-16 gives its lines, its words and where the official client keeps the option, and nothing is saved until then. `/inspect` (LDoN's treasure inspect) is post-era and not built.
- `/guildstatus` built, held for read (checklist 6.575).
  - Titanium's patch maps no `OP_GuildStatus`, so the client answers from its target. It uses EQEmu's `Handle_OP_GuildStatus` lines in the installed client's strings: 12260 (target a player), 12259 (no guild), and 12258, 12257 or 12256 (leader, officer, member, with the guild's name from the world's list).
  - It gives no line for an anonymous target, for a guild the list doesn't name, for a rank not yet known, or for a string the installation lacks.
  - That the program answers locally, from its target, and in these strings is inferred. The command stays unoffered behind `GUILD_STATUS_READ` until read R49-6k. `/sheathe` and `/aggressive` have no EQEmu handler and wait for R49-6n.

- Scripts can ask for AA requests (checklist 6.569). The new steps are `train_aa(RANK_ID)`, `activate_aa(RANK_ID)` and `aa_split(PERCENT)`, in this client's own words: the official `/alternateadv` subwords are unread (R49-40b), so they wait.
  - Each step posts one `TrainAlternateAdvancement`, `ActivateAlternateAdvancement` (no target) or `SetAlternateAdvancementSplit` command for the current admission, then moves on. It never waits for the server and never retries.
  - The client checks nothing about the rank or the points: the session decides, and its refusal is said in chat.
  - Every server type still refuses them as not offered until the AA live rows pass. Adam said scripts may train.

- Keep every received AA fact for display (checklist 6.565). The client's
  `alternate_advancement::State` now holds, besides Titanium's selections
  and definitions, the profile's points, the latest AA experience update,
  the unspent points from whichever came last, and each reuse timer, and on
  `EQMac` the `OP_RespondAA` ranks, the profile's AA array and points, the
  experience update and the reuse timers, all as sent. The world applies
  them on `EQMac` as on Titanium; RoF2 sends none yet. `owned` and
  `trainable` read ownership from the table's shape, as eq-network's train
  gate does, but are for display only: the session alone decides what is
  sent, and nothing here sends. `ClientWorld::environmental_aa` is renamed
  `alternate_advancement`.
- An AA request the session would not send is now news:
  `Notice::AlternateAdvancementRefused` carries the session's words, shown
  in chat, and its kind of reason for the AA window to come. A refusal for
  an earlier admission is ignored. The client sends no AA request yet.
- Read AA names and descriptions from the installed Titanium client's
  `dbstr_us.txt`: `eq_client_assets::db_strings::DbStrings` reads the file
  with a 32 MiB bound and finds a text by its type and id, so a rank's
  `title_sid` and `desc_sid` name it. The `id^type^text` layout and the
  types (1 for AA titles, 4 for descriptions) are inferred from `EQEmu`'s
  string tables until the client is read (checklist 6.565); a missing
  string is none. The Mac-era client installs no such file. Nothing loads
  it yet: the AA window comes later.
- CI: the Lint workflow gains a Docs job, `cargo doc --workspace --no-deps --locked` with `RUSTDOCFLAGS=-D warnings`, on every pull request and push to main beside Format (Adam's yes, 11-23). A broken doc link now fails the PR it lands in.
- A second click on the boat you stand on, while its take still waits for
  the server's echo, asks for it again, as the program's does (read R35
  (c), (e); checklist 6.533). The click was already a take here, since a
  waiting take holds nothing; a test now pins that. From eq-network
  `4946ab9` on, the session sends that take again and keeps the first
  take's wait instead of refusing it as already active, so the change
  reaches play when this client's pin passes that commit. A release
  already ends local control at once, as the program's does: the session
  drops control before it sends (6.477, which needed only its docs fixed).

- Draw players with the Luclin models where the viewer chose them
  (checklist 6.554, Luclin slice L1). The choice is one per-character
  option, `luclin_models` in the options file (a list of model codes such as
  `HUM,DAF`), none by default. Where the official client's `eqclient.ini`
  sets `[Defaults] UseLuclin<Race><Gender>`, that seeds it. Those key names
  are recalled, not read (R49-44a): they live in one table,
  `eq_client_assets::ui::LUCLIN_MODEL_KEYS`, and a file that names none
  leaves every model classic. The server sends nothing that chooses, so the
  choice is the viewer's alone on every server, P99 included, as the
  official client's `eqclient.ini` is. The choice covers players and
  their corpses (the corpse inferred); non-players of player races and
  illusions stay classic until the read. It is fixed per zone, so a change
  shows from the next one (inferred, R49-44b).
  - `eq_client_assets::characters::load_luclin_character` reads a race's
    Luclin model in its base look, through the archive and donor table the
    creation preview uses (`luclin_source`). A model that can't be read draws
    the classic one, said once a run.
  - Departure until L2 and L3: a Luclin player shows the base face, hair and
    eyes, and no worn armour, tints or helm; held items still show.
  - The look changes only what is drawn (and the name, which rides on the
    drawn head): the size, feet, collision height, reach and breath come
    from the race, size and classic model as before, with tests. The zone's classic scale flag
    applies as Titanium's race rule reads (R49-44d asks whether the program
    skips Luclin models).
- A session that ends leaves no ask for the next (gap 3.11, checklist
  6.535). The chat state's pending asks (a `/target`, `/who`, `/loc` or
  `/time`, a guild or split command, a boat take, `/follow`, a Ranger's
  tracking option, a `/reply` with no tell, and the script scopes for them)
  were cleared only in part by `/quit` and not at all by a link loss or a
  camp, so one made just before could act after the next login.
  `ChatState::forget_admission` clears them all at a link loss, a camp and
  `/quit`, naming every field so a new one has to be sorted into kept or
  cleared. A typed ask still survives a zone change within the session, as
  before, and nothing is said for a cleared one.
- The Player window's "%" signs show only with their numbers (gap 3.9,
  checklist 6.529). While the mana or endurance estimate has no maximum, the
  default skin showed its "%" with no number over an empty bar; now the sign
  hides until the number shows, as the Group window's already does, and the
  hit point sign follows the same rule. The program always knows its
  maximum, so what shows until ours is known is our choice (inferred). The
  sign names (`PW_HPPercLabel`, `PW_ManaPercLabel`, `PW_FatiguePercLabel`,
  also `Endurance` and `Stamina`) are inferred from the Group window's until
  the default skin is looked at; a skin naming them otherwise keeps its own
  text. The estimate itself is unchanged.
- `/ttell message` and `/whotarget` (checklist 6.528, inferred). `/ttell`
  becomes the `/tell` to the targeted player and goes as a typed one, item
  links included; `/whotarget` lists the target's name in the zone's
  `/who`. A tell goes only to another player whose name is letters alone;
  any other target gets this client's own line and nothing is sent.
  `/ttell` counts as chat for scripts, which cannot send it.

- Read zones in the EQG format newer clients install, for RoF2 later:
  `eq_client_assets::eqg::load_eqg_zone` turns `<zone>.eqg`'s descriptor,
  terrain and model meshes, placements and diffuse textures into the same
  `ZoneAsset` the S3D loader gives. It reads through David Henry's MIT
  `libeq_eqg` crate (djhenry/libeq at `686b74a`, credited in the
  third-party notices). The coordinate frame, model file names, triangle
  flags and texture property are inferred from the format (checklist
  6.498); regions and lights aren't read. Nothing calls it yet:
  `load_zone` still reads S3D archives alone.

- Jump onto what the floor sweep reaches as the Titanium client does: a
  standing jump or fall that meets an edge whose top is within 3.375 of
  its feet (for a human of size 6) now lands on it instead of stopping and
  dropping, so a running jump from the Erud's Crossing planks lands on a
  docked ship's deck. A standing jump mounts a ledge up to its rise plus
  that reach, about 8.3 for a human, where before it mounted nothing it
  couldn't walk up. The landing leaves no vertical speed, as the
  program's put-back does (read R42; inferred bound, checklist 6.484).
  Ducking, wet feet and the Mac-era generation are unchanged, and the
  landing sample stays inside the session's guard.
- Script `slash()` steps take the Titanium forms socials and hotbuttons use:
  `/yell`, `/stopcast`, `/autoinventory`, `/played`, `/doability`,
  `/memspellset`, `/lootnodrop` and `/hidecorpses`, each through the same handler as the
  typed line, and `/hotbutton` as a social step. `/yell` and `/hotbutton` need a
  local test session (checklist 6.505).

- Drop an item on the ground without the question with `/fastdrop`
  (checklist 6.536), where ground drop is offered (local `EQEmu` today).
  Each `/fastdrop` turns it over and says the state it lands in, in this
  client's words. With it on, **Drop cursor item** sends at once through the
  same checks and the same one-at-a-time hold as a Yes; a destroy and every
  other question still ask. It is off at start, never saved, and off again
  at a world entry, a camp, a return to login or a lost link (a zone change
  keeps it). A social, a hotbutton or a script's `slash("fastdrop")` turns it
  over as typing does (checklist 6.584). The program's handler (0x4685ba) is unread, so
  all of this is inferred (pending R49-6n). It sends nothing itself.

- Say where the player is bound with `/charinfo` (checklist 6.524), from
  the session's new `BoundIn` (eq-network #353): "Your bind point is in
  <zone>.", in this client's words, as the program's handler (0x46f6ec) is
  unread (pending R49-6m). The zone's long name is used, else its short
  name, else its number; before the profile says it, "Your bind point is
  not known yet." The bind is the zone-in profile's, so one that lands
  mid-session shows from the next zone-in (inferred). It sends nothing, on
  any server. A script may run `slash("charinfo")`, as `/loc` and `/time`.
  Repins eq-network to #353; the title list waits in the ignore arm for its
  thread's PR.

- Play each zone's music and ambient sound from the installation's own
  files (item 6.503; how the original program does it is pending read
  R49-7). `eq-client-assets` reads `<zone>_sounds.eff` emitters (84-byte
  records, layout inferred), the `<zone>_sndbnk.eff` EMIT and LOOP lists, and
  converts `<zone>.xmi` sequences to standard MIDI, all bounded and tested
  with inputs built in code. The render crate plays emitters by distance and
  day or night on at most eight voices of their own, so cues always keep
  theirs, and plays the music region the player stands in through
  `rustysynth` 1.3.8 (MIT) on a SoundFont the player names with
  `--soundfont`; there is no music without one (a stated departure). New
  per-character options Music, Music Volume (wired to the skin's slider) and
  Environment Sounds. Unknown record kinds and negative music ids are logged
  once a zone and not played. Everything stops on a zone change, camp,
  logout or lost connection. Combat music is not built.
- `/shield` (and `/sh`, socials and scripts): a Warrior's shield of the
  targeted player, on stock EQEmu (6.517). Before it sends, the client
  refuses a character that is not a Warrior or is under level 30, no
  target or one gone from the spawn table, and the player themself, in its
  own words, inferred until the program's handler is read. The server
  answers NPC targets, distance, the recast and its rule with its own
  lines. eq-network is repinned to f408f2e; the news its new events bring
  (surname answers, chat channels, reports) is counted in the gap file
  until each front end lands.
- Record every server message a session drops or cannot read, and the
  world news the client hears but does not show yet, so live runs become a
  list of gaps to close (6.500). Each session writes one
  `gaps/gaps-<UTC start>.json` in the settings directory, at most every
  10 s and when the session ends: each gap by server type, generation,
  stage, zone, opcode and kind, with its count, first and last seen, body
  lengths and up to three 256-byte samples. Unshown world news is counted
  by its kind's name alone, never by what it holds. Only the newest 50
  files are kept. The files stay on this machine and never belong in a
  repository: a zone sample may hold what other players said or their
  names. `--gap-report [PATH...]` prints a Markdown report over the saved
  files, gaps to close first; `--samples` adds the samples, which it leaves
  out by default. Repins eq-network to the merge of #333 (72b0ccd), which
  also brings the duel answer, Rogue poison, server filters and a chosen
  chat language: their events are counted as unshown news here until their
  own client changes land, and chat keeps to the common tongue as before.

- Another player's helm follows their own Show My Helm (gap 3.10, checklist
  6.513), as their spawn record and each appearance kind 43 change tell of
  it, where the session offers `Capability::ShowingHelm` (stock EQEmu).
  Elsewhere, and for NPCs and corpses, every helm shows as before. Inferred,
  pending program read R49-13.
- Join chat server channels on stock EQEmu (checklist 6.509). `/join`,
  `/leave`, `/leaveall`, `/list`, `/announce`, `/1` to `/10` and `/chat`
  send the chat server's own words as `ClientCommand::ChatChannel` where
  the session offers `Capability::ChatChannels`. Elsewhere they say "You are
  not connected to the chat server." They work typed, in socials and on
  hotbuttons. Channel messages print through the ordinary chat path with
  their item links, as `Name tells channel:N, 'text'`. The slot comes from
  the server's last joined list, kept across zones, and before a list names
  the channel the line shows the channel's name alone. Member joins and
  leaves, the server's own lines, a lost link and refusals print too.
  Every wording and form is this client's, inferred until read R49-12.
  `/autojoin` is not built. `/chat` passes only the chat server's channel
  words, never its mail, friends, ignore or saved-channel words. Channel and
  player names print without control characters or link markers. A
  script's `slash()` does not reach these commands.
  Repins eq-network to d0c75e2 (#341 with #327 to #340). Their poison,
  filters, duel, surname, report and gap events are passed over here until
  their own client changes land. Outgoing chat names `Tongue::COMMON`.
- Reach a Titanium door from the point clicked on it (checklist 6.530,
  read R16b and R16e). A mouse click on a door sends where the pointer's
  ray met the door as drawn (`ClickDoor.point`, eq-network #358), and the
  session admits it within the player's size and 20 in 3-D, as the
  program does, so a lift resting above can be called from its deck by the
  part clicked. A click out of reach is no longer dropped without a word:
  the session refuses it and the chat shows the program's line 1462. The
  Use key and scripts send no point and keep the stricter reach to the
  door's origin; the Use key's own ray is unread (R49-19). `EQMac` doors
  are unchanged.
- Name a strafe's pace (checklist 6.540). A strafe sample says whether Walk
  or Run is selected (`MovementMode::Strafe(Pace)`, eq-network #365), the
  same choice that already picks its rate, so the session bounds a walking
  strafe by the walking strafe rate rather than the running one. Nothing a
  player sees or the server receives changes.
- eq-network is repinned to 266039c. The events other changes show (titles,
  a surname's answer, the bind zone, a poison's answer, chat channels, the
  chat pace refusal, filters, a duel's offer, reports, RoF2 buff icons and
  pools) are left to those changes; a command dropped before a fresh login
  is logged by its kind.

- Keep the latest title list (gap 3.6 titles half, checklist 6.516). Where
  the session offers titles (stock EQEmu only, for now), the core keeps the
  list the server last sent in this zone (`ClientWorld::titles`), forgotten
  on a zone change; elsewhere a list is ignored. Nothing asks for the list
  or chooses a title yet: the program's title window is unread (R49-14), so
  no command, script step or key reaches it. Repins eq-network to the titles
  change (#346); the chat server's channels (6.509) and the petition and bug
  report answers (6.511) are ignored until their own client PRs land.
- Walk onto low edges as the Titanium client does: a standing walk now
  climbs anything it runs into up to 1.25 above the body's origin, so a
  human of size 6 steps over Erudin's pier-end rail and onto its posts
  (5 high) like stairs instead of stopping dead, as the official client was
  seen to on 11-19. The horizontal move sweeps the body raised over its
  origin (read R40); the bound is the measured height, scaled to each
  body's origin (inferred, checklist 6.482). A ducking or wading walk, and
  feet that fall or are placed under a floor, keep the floor sweep's climb.
  The session's guard hears the same climb. The Mac-era generation is
  unchanged.
- Scripts now use a Python-style syntax, and only that syntax. Every action
  is a call with literal arguments, such as `press("I")`, `wait(500)` or
  `click("slot", 22)`; free-text commands such as `report`, `slash` and `gm`
  take one quoted string. Variables are declared `name: int = 0` and
  assigned `name = 1`, `+=`, `-=` or `*=`. Blocks follow indentation under
  `if`, `elif`, `else`, `for i in range(n):` and `while c, limit=n:` headers,
  with `break`, `continue` and `pass`; conditions use `and`, `or`, `not`,
  `True` and `False`, and text takes single or double quotes with `\"`,
  `\'` and `\\` escapes.
  Help, the editor highlighter and the Vim plugin (now with indenting after
  `:`) follow the new syntax, and a thin line divides the editor's line
  numbers from the text.
- Script editor: breakpoints and stepping. Click a line number to set a
  dot; a run pauses before that statement each time it reaches it, and
  dots follow their lines through edits. Run to cursor, Step over, Step
  into and Step out join Run, Pause, Resume and Stop as icons above the
  script; while paused, a click on a line of the Execution source chooses
  where Run to cursor stops. The Execution source scrolls with the wheel,
  and during a run the Editor tab shows the script read-only; while paused,
  its caret and dots work and the run takes the new dots. See Run controls
  and troubleshooting in Help.
- Script functions: `def name(parameter: type, ...):` defines one, called
  as `name(arguments)` before or after its definition, with `return` to
  leave early. Parameters and inner variables belong to each call; top-level
  variables are shared. Up to 32 functions, 8 parameters, 32 variables each
  and calls 8 deep. The Execution tab lists the calls in progress, and the
  editor, Help and the Vim plugin colour functions. See Functions in Help.
- Scripts window: it resizes from any edge or corner and remembers its size,
  and the editor, the Execution source and Help grow with it. Run, Pause,
  Resume, Step and Stop are icons at the right end of the row above the
  script, on the Editor and Execution tabs, named by their tooltips. The
  gutter's line reaches the bottom of the editor, with a little more room
  before the text, and a click below the last line lands in the editor.
- Swim up and down as the Titanium program does (reads R13, R33, R39): Look
  Up and Look Down now tilt the character's pitch in every camera view, and a
  swim stroke follows that pitch instead of the camera's. In the chase views
  the mouse moves only the camera, so chase mouse look no longer steers a
  swimmer. Jump in water strokes up for 500 ms, and a held jump keeps rising.
  Strokes stay within the level swim budget. The character's pitch levels at
  each zone entry and on a wheel change of view (partly inferred, checklist
  6.480). Script reports carry `look_pitch`. Nothing new is sent.
- Other players and NPCs walk, run or stand by their latest report (its
  forward input or its velocity), as the Titanium program picks from the
  spawn's own velocity (read R38), not by how far they are drawn moving. A
  player standing on a moving ferry now stands; one the world has no record
  of still goes by its drawn motion. A report moving only up or down stands
  (inferred, checklist 6.481).
- A player standing still on a moving boat stands, rather than playing the
  run: the animation measures the player's own motion across the boat it is
  drawn on, not the boat carrying it (read R38).
- Uses eq-network 0d9570be: a rider arriving aboard is restored where the
  program's profile loader puts them (read R36c).
- Arrive aboard a boat as the Titanium program does (read R36): when the
  session says the boat the profile names is here, the client stands the
  player at the profile's place in the boat's frame, sweeps for the boat's
  deck from one unit above (down to 30 below, inferred 6.478), retries at
  (0, 0, 25) in the frame, and answers once; a floor that is not that boat's
  counts as none. Movement is held until the session places the player, and
  the boat's collider loads wherever the player seems to be. Script movement
  reports carry the arrival. Uses eq-network bb17371f (boat riding, the boat save checksum and the safe point after a refused carry-on).
- Doors of open type 54, 55 and 56 are no longer clicked on Titanium: the
  program's click routine returns at once for them, sending and saying
  nothing (read R37). They stay solid at their placed pose, as before.
- Debug logs name what stopped a movement proposal that resolved short: the
  zone, a door id or a carrier spawn id, with the contact normal and no world
  coordinates. Diagnostic only; movement is unchanged.
- Script editor: one highlighter, driven by the parser's own command list,
  colours the editor, the Execution view and help examples alike, now
  including statement keywords, types, quoted text, client fields and
  declared variables. Errors are checked as you type and underlined under
  the exact word, with every error (whole-script limits too) listed under
  the editor; click one to jump to its line. Unknown commands and
  malformed steps now have separate messages. The Vim plugin knows every
  command.

- Recall sent chat lines with Shift+Up and Shift+Down while typing, as the
  Titanium program does (read R34): 40 lines per chat window, kept at submit,
  never the newest line twice, an empty line or the installed password
  command; Shift+Down past the newest clears the line. The lines live in
  memory only and go with their window or the character. Held repeats step
  once and the caret lands at the end (inferred, checklist 6.476).

- Take a boat by right-clicking it while standing on it, and let it go with a
  second right-click, as the Titanium program does (read R35). The click asks
  the existing boat request, so its floor-link, incarnation and echo guards
  all apply; a boat not underfoot gets nothing, not a consider. A script's
  `interact` step on the boat does the same. The program's release resets
  local control at once; this client still waits for the echo (checklist
  6.477). Only where boat control is offered; elsewhere a right-click
  considers as before.

- Fold ordered environmental AA admission batches without discarding facts,
  reducing event amplification while preserving unknown and withdrawal states.

- Accept the documented bare boat script steps and add `--check-script` for
  complete syntax checks before settings, assets or sessions are opened.

- Use received local EQEmu AA definitions for supported breathing effects;
  unresolved capacity modifiers keep unprotected capacity unavailable.

- Submit chat at each Enter event before routing later keys in the frame,
  retaining main/detached channel ownership and suppressing held Enter repeats.

- Add EQEmu boat acquire/release through `/boat` and scripts, bound to the
  current accepted floor link. Echoes, pending requests and unconfirmed
  outcomes stay distinct; vessel steering remains unavailable.

- Level swimming can cross into known air above continuous water and use
  ordinary falling to reenter, preserving unknown-region and dry-gap guards.

- Script reports expose raw received buff durations and observation ages,
  with local remaining-time estimates separate from server ticks.

- Script reports expose current chat composition and its main or detached
  window without recording draft text or typed keys.

- Route `slash follow` through ordinary deferred follow input while retaining
  the script's admission and zone guard.
- Use received own-guild membership changes for network requests without
  requiring a relog.

- Add a read-only guild roster using received lists and member changes, with
  explicit unknown fields and retained history across matched zone transfers.
- Horizontal follow keeps moving in mapped water while chat or another app
  owns keyboard input; the near-target stop cap follows swim-rate selection.
- Add bounded `wheel world` and `look world` script gestures through the
  ordinary camera path, with ownership and lifecycle cancellation.

- Guildmaster Training lists include offered languages with received proficiency
  and estimated prices. Scripts can select `click training_language ID` and
  inspect `training_languages`; local EQEmu fixtures can use bounded
  `gm setlanguage ID VALUE`.
- Unresolved language practices withdraw practice-point authority and, when
  coins may have been spent, purse authority. Free uncertainty preserves coins;
  late proficiency updates do not restore balances. Expired or invalidated
  unanswered trainer openings require fresh admission before that ID reopens.
- **Breaking:** re-exported `training::TrainingOffer` and `TrainingReply` require
  `language_caps` and `language_flags` fields. Exhaustive `TrainingRequest` and
  `PracticeUpdate` matches must handle `PracticeAt` and `OutcomeUnknown`.

- Movement speed changes use exact clock boundaries, preventing rounding from
  delaying root fades or applying a higher speed to a sample that began
  before the new grant.

- Positive local fall, drowning and lava reports stand a sitting or kneeling
  Titanium character through the same policy as received damage. The
  stay-seated option and lying posture are preserved; local reports do not
  fabricate a received damage event or change authoritative hit points.

- Script-control starts can bind to an observed admission and zone with
  `expected_world`. A transfer or re-entry stops the scoped run, withdraws its
  synthetic input and deferred gameplay intent, and rejects queued chat from
  an earlier admission. Unscoped control runs remain available.
- Item icons follow the selected skin's declared `A_DragItem` atlas rather
  than fixed sheet names and cell dimensions. Invalid layouts retain the
  existing placeholder or label.
- Version output and startup logs include the compiled Git revision and
  tracked-tree state. Archives and build overrides identify unavailable or
  unknown provenance explicitly.
- Replace unmaintained `chrono` with `jiff`, preserving local chat/log/time
  formatting. Client crate timestamp APIs now use `jiff::civil::DateTime`.

- A forward-plus-strafe step on a moving boat keeps both movement components.
  The boat's own travel no longer makes the diagonal collision trial fall back
  to a single direction, including the final step onto ordinary ground.

- Carrier actors and their missing-model markers share the ordinary spawn
  root, nameplate and targeting rules. Loaded actors replace only the marker;
  missing geometry supplies no floor. Moving collision now poses a shared
  authored mesh rather than rebuilding its triangles and BVH each frame.

- Bare slash commands this client does not implement keep their unsupported-command
  explanation. Only the seven chat channel commands ask for a message when empty.
  The ability picker's fallback uses the installed default skin's "Choose a skill"
  title and opening position; a skin that omits its title gets the same title.
  Authored skin placement, including overlap with Actions, is preserved.

- Imported friends and ignore lists are saved to this client's per-character file
  immediately, without waiting for the first edit. An unreadable existing file
  does not trigger an import write. Camping or ending a session clears guild MOTD
  deduplication so the next character can see the same notice; zoning keeps it.

- Fixed buff rows can expand the Effects window vertically as fixed columns
  already expand it horizontally. The extent includes borders and a title bar;
  anchored buttons and skin-hidden windows keep their authored sizes. Expansion
  rather than clipping remains an inferred display policy (recording checklist
  6.474 for height, 6.406 for width), pending official-client comparison.
- Releasing a turn key between movement samples keeps the unsampled turn
  for the next request. Focus, stun and permission resets discard it.
  Shoreline arcs retire immediately when their continuation cannot be
  resolved or has expired, and share the ordinary coordinate conversions.
- Titanium carrier actors use their installed model's authored collision, so
  a floor sweep can stand on the model and carry its rider through received
  translation and yaw. The client and session share the report-driven pose
  and budget only the rider's relative motion. Geometry source, between-report
  motion, rider reach and still-rider wire details remain labelled inferences
  (6.467-6.470). A prior local EQEmu run observed canopy support, translation,
  turning and short relative movement. Ordinary deck boarding, dock walk-off
  and attended P99 remain unverified; pitch and boat zoning remain separate.

- A buff's and a pet buff's icon background no longer shows magenta at its
  corners. The installed client's skins draw it from CS_Buttons.bmp
  (BlueIconBackground, RedIconBackground and the pet ones), whose
  transparent parts are painted pure magenta, and skin pictures were never
  keyed. Every skin picture, in any format, now reads exact opaque
  (255, 0, 255) as transparent black, as the Titanium program does
  (program read R30); magenta below full alpha is kept, and cursors are
  not keyed. One reader does it for all skinned windows. The installed
  velious skin's logo on the Actions window is keyed the same way.

- A bag's window and a world container's window show the container's icon
  on the skin's recessed box alone, as the Titanium program does (program
  read R29). They used to draw the skin's whole first item-icon sheet
  squashed under it, since the installed client's skins name their icon
  grid (A_DragItem) as that button's decal. Two rules from the read now
  cover every window: a grid animation draws one cell or nothing, never
  its sheet, so a button's grid decal is no picture of its own; and where
  a window sets a button's picture (buffs, pet buffs, the item display,
  the merchant's chosen item, the spellbook's places and now the bag's
  icon) the skin's decal is never drawn under it. That second rule was a
  list of five windows missing the bag; it is now one rule. An icon below
  500, such as the 0 servers may send for a world container, shows the box
  alone, and a bag's icon no longer stays after its bag loses it. A still
  picture (StaticAnimation) naming a grid keeps its place with no picture,
  read for the cursor attachment and inferred elsewhere (checklist 6.464).

- On Titanium a ducked strafe now goes on the selected base, halved: the
  run speed when running and the walk speed when walking (program reads
  R28 and R28b; checklist 6.460). It used to take half the walk speed
  either way, which was slower than the program. A ducked forward-plus-
  strafe now moves diagonally as standing, its sideways part unhalved and
  its forward part the ducked one; it used to go forward only. Sneaking
  strafes the same way; neither sneaking nor ducking changes the run flag
  (read R28b). Networking pinned to 9b2ab94 (eq-network #300).

- The Titanium scribe press refuses as the Titanium program does (program
  read R27, checklist 6.463), in its order and by its strings: an item that
  is not a scroll, or one your class or race cannot use (181; the class and
  race test is inferred), a place that holds a spell (12051), a spell the
  book has (12050), a spell with no level for your class (12047) or above
  your level (12048, with the level and the spell's name, replacing this
  client's own wording), and a stack of two or more (6192). Nothing is sent
  and the scroll stays on the cursor. A press while a spell action is in
  flight now returns without a line, as the program's does; the cast test
  in it is this client's own. The 12049 line and the worker's sit and
  5-second wait before the request are unchanged (the program's countdown
  step is unread). The Mac-era client keeps its earlier press, its program
  unread; the level check stays Titanium-only, as before.

- On Titanium a ducking player moves ducked, as its program does (program
  read R23; checklist 6.460). Forward, back, strafe and autorun no longer
  stand you first: you move at the sneaking speeds, half the walk speed
  with a run buff added in full, and a strafe halved once (the session's
  grant now carries it, so the client no longer halves it again). Autorun
  pressed while ducked runs you ducked; ducking, and the stand a ducked
  jump sends before it launches, still end autorun as posture changes. A
  duck doesn't end a Bard song in the program (read R25). Ducked headroom
  (a clearance of your size plus one) and the refused stand under a low
  ceiling aren't modelled yet, and the ducked walk animation is unread, so
  the duck pose is drawn. The Mac-era client is unread and still stands you
  to move. Networking pinned to 50c1662 (eq-network #299).

- The Script report's `effects` field is now `unslotted_effects`, as it
  only ever held landings the server gave no slot, and a new `held_spells`
  field lists every spell the player holds, slotted or not. A buff held at
  zone entry is in the server's slot list, so it was missing from
  `effects`, which read as a missed buff.

- Scripts on a local test session may read the server's own view of a test
  character with `gm show`: exactly `buffs`, `currencies`, `timers`,
  `distance` or `line_of_sight`, or `inventory SCOPE` with SCOPE one of
  `all`, `allbank`, `bank`, `cursor`, `curlimbo`, `equip`, `gen`, `limbo`,
  `poss`, `shbank`, `trade`, `trib` or `world`. These read only. Any other
  subcommand, scope, case or extra word is refused when the script is read,
  and like every `gm` step they run only in a local test session. Their
  output names characters and items, so it stays in private run notes.

- Buffs that land on the player take the slot the Titanium program gives
  them (program reads R3 and R20), so the Effects window keeps the
  program's order, received and modelled buffs together, and a right-click
  cancels a buff the server has not slotted yet. A held spell keeps its
  slot; otherwise it takes the lowest empty slot of its band, songs in the
  short window, and after a fade a re-landing takes the lowest empty slot
  again, as the program does. The server's own slot updates win: a fade
  removes its spell wherever it is held, a duration update changes the
  buff in place, and a slot write overwrites the slot (and ends an
  unslotted copy of its spell, inferred). Each contradiction of a modelled
  slot is counted (`buff_slot_mismatches` in the Script report, with
  `modelled_slots` and `unslotted_reasons`) and logged; a type-4 record a
  type-2 fade leaves held is one, as in the program (recording checklist
  6.459). A landing whose slot is unknown, such as one that may replace
  another buff, stays unslotted, and while one is held no new landing is
  given a slot until the next zone-in; its click-off is still refused as
  its slot is unknown. Only Titanium places landings; the Mac-era client
  keeps them unslotted, its program unread. A spell counts as landed on
  the program's test (an action of kind 231 whose flag carries 4). The
  speed report leaves a second copy of a buff's strength out and marks
  itself inexact. Live rows are recording checklist 6.457 (local EQEmu)
  and 6.458 (attended). Networking pinned to ba1ac5c (eq-network #294 and
  #298).

- A scribe or memorization the server refuses for your level now ends at
  once, with the server's line in chat, instead of holding the cursor
  ("Wait for scribing to finish") until you zone; the same scroll can be
  tried again. A scribe the server never answers frees the cursor after 30
  seconds (inferred, checklist 6.462). Networking pinned to ba1ac5c
  (eq-network #298).

- After a zone-in your first /stand no longer sends a standing report the
  Titanium program would skip: the session now stands you at entry, as the
  program does, and sends one stand only when the server's record of you
  wasn't standing (program reads R24 and R24b; checklist 6.461). A lone
  first standing is the posture you enter with, not a change, so it leaves
  autorun alone; a stand at entry that changed your posture ends autorun,
  as the program's does. The rule is the same on every client generation,
  so on the Mac-era client (whose entry is unread) a first /stand after a
  zone-in no longer ends autorun either. Networking pinned to d35b10b
  (eq-network #297).
- A root no longer takes the player's input away. The session grants a
  rooted player at no speed (read R18: the program zeroes the speed once and
  blocks nothing else; read R22). The keys, the mouse and a script's
  facing still turn them, nothing carries them, a jump is refused as the
  Titanium program refuses it, and held keys, a crouch and taps go on. On
  Titanium the autorun latch survives the root, so the player runs again by
  themselves when it ends (R22 b). The Mac-era program is unread, and there
  the root still drops autorun. A sample under way when the root or any
  speed change lands is no longer refused, and the model keeps playing to
  where it was sent, so a snare no longer holds the player at its landing
  and fade. The sample under way when a speed changes asks the lower of
  each earlier and new speed, and the new speeds apply from the next one,
  so a fade's raise is no longer refused as faster than its time allows.
  The log line for a root is "Movement rooted". Mouse-look pitch, which the
  program holds while rooted in camera modes 0-2, is not modelled
  (recording checklist 6.451). Networking pinned to 3daa711 (eq-network
  #296).

- A Feign Death spell landing on you lies you down, as the Titanium
  program does (program read R21): the session sends one lying posture and
  you are held still as for the ability, with auto attack left as it is and
  no feign request. The client reads effect 74 from the installed spell
  data; a spell whose effects are unknown lies no one (checklist 6.455).
  Move While Feigned covers the spell too: its landing sends nothing, and
  your next stand ends the feign (checklist 6.454). Networking pinned to
  93faf1f (eq-network #295).
- Test scripts may set a test character's PvP flag on a local EQEmu or TAKP
  server (`gm pvp on`, `gm pvp off`), as other `gm` steps are allowed, so a
  GM's `castspell` can land a root or snare on another flagged test
  character. The server keeps the flag until `gm pvp off`. This lets the
  owed live rows for a root and snares landing while moving run (recording
  checklist 6.451).

- Feign Death and lying on the ground as the Titanium program handles them
  (program reads R19, R19b and R19cd). The press lies the player down
  before the feign request, so others see the body fall, and turns auto
  attack off without a line (the program's second line is unread,
  checklist 6.455). A lying player's own forward, back, strafe, keyboard
  turning, autorun and jump move nothing and stand no one; mouse look still
  turns them in the chase views. Casting, an item click or a knight's
  special while lying is refused with the program's line. A hit stands a
  sitting or looting player; a lying one stays down. The sit toggle and
  `/sit` stand a lying or looting player, and the toggle refuses under a
  mesmerize, where the player's buffs' effects are known (checklist
  6.455). Auto attack now stays on through a sit, a duck or a lie, the
  server deciding the swings (read R19cd 3); the attack key still turns it
  off and still refuses to turn it on while the player is not standing.
  The Mac-era client keeps the earlier rules, its program unread. Two
  Dangerous options, where the server type offers gameplay departures:
  Stand When Hit, on by default as the original client behaves, whose off
  keeps a hit sitter seated (checklist 6.453), and Move While Feigned, off
  by default, where the press sends only the feign so the player stays
  standing, is seen standing and moves while the server keeps the feign;
  their next stand ends it, as a jump or a duck does (checklist 6.454).
  Autorun pressed while sitting neither stands the player nor runs them
  once they stand (read R19c), and any posture change ends autorun.
  Networking pinned to 5248ca5 (eq-network #293).
- Stop needless movement blocking. A Bard's song pulse, any buff or spell
  landing on the player, a level, eating, looting or moving items, and a
  server's move no longer stop the player, cancel autorun or drop a jump:
  the original client stops input only for a stun, a freeze or not standing
  (reads R7, R18). Run 1d's Bard, frozen for the whole song, moves freely. A
  speed change for a player already moving replaces only the speeds, so held
  keys, taps, a queued or crouched jump and autorun go on, and the sideways
  carry of a jump under way is limited to the new speed. A server's move
  starts prediction afresh with the speeds kept, and autorun, held keys, a
  jump request and a crouch go on from the new place, as the original
  client's own-spawn update and warp touch no input (read R18). A root
  anywhere among a buff's effects roots and the strongest snare the client
  can evaluate applies, even where another effect cannot be evaluated. Where
  the client cannot prove every term, it reports the terms it can prove as a
  bound. A term it can evaluate now is taken as it is now, slower or faster,
  and one it cannot evaluate is left out; a term comes from its last report
  only where the client no longer knows it (buff membership or belongings
  not known), never with a root or snare in it, so a speed buff that ends,
  ends at once. The session takes the bound as reported and starts a grant
  from it where none is in force, so a zone-in, or a root or snare fading
  under a song, moves at once. With no earlier report and nothing provable,
  input waits; there is no "Movement paused" line while the player can move.
  By Adam's decision of 11-10 this can be faster than the original client
  would allow until the inputs are proven (recording checklist 6.451).
  Networking pinned to a1296f6 (eq-network #292).

- Open the Runbook window, in front, whenever the local harness starts a
  Runbook, so whoever watches can see a run is in use. Only a start opens
  it: once closed, it stays closed until the next start. It takes no
  keyboard focus, and as the newest window Escape closes it first. Zoning
  was checked and keeps the window open.
- Choose what each Actions window ability button holds, as the Titanium
  program does (reads R17 and R17b). A left click on an empty button, or a
  right click on any, opens the skills picker for it: the skin's
  `SkillsSelectWindow` where the skin has one, the client's own panel
  otherwise. The Abilities page's picker lists the program's ability skills
  then its combat skills, and the Combat page's its combat skills only,
  each the player has, in the program's order, with the player's value.
  Then both list a knight's Harm Touch (105) or Lay on Hands (107) by the
  program's special numbers, offered by class and level where the program
  reads a profile byte (checklist 6.450), and then the disciplines the
  player knows (6.450). A click on a row puts it on the button and closes
  the picker. Its close box or Escape only closes it, as the program's
  does; so do a zone change, a new session and the Actions window closing.
  Until the first choice nothing is saved, and the buttons follow the
  installed client's saved choice where it has one, else the client's own
  order, worked out again on each entry. The first choice keeps all ten
  and saves them in the character's own settings file under the program's
  `Ability1`-`Ability6` and `CombatSkill1`-`CombatSkill4` keys, with a
  discipline in the client's own section (6.448). The installed client's
  file is only read. A button holding a number the client cannot use (the
  specials 111, 114 and 115, or skills 16, 71 and 72) keeps it, says "Not
  available" and does nothing on a left click (6.449). Scripts choose a row
  with `click skill_select N`, and the `Script ability report` line names
  each button's choice.
- Use the class tools as the Titanium program does (Batch B2). On EQEmu and
  P99, Fishing, Pick Pockets, Begging, Sense Traps, Disarm Traps, Pick Lock
  and Tracking are abilities the player can use where they have the skill,
  on the Actions window's buttons the player chooses (above). The client
  tells the session whether the player stands in liquid, which Fishing
  refuses on. A press while an ability's wait runs sends nothing and says
  the client's own line, where the program says nothing (a chat-only
  departure, checklist 6.447). Between a beg or a pick and its answer the
  program holds casting and some window actions until the server replies,
  and the client does not yet (checklist 6.452). Fishing's cast line, and
  the answer to a beg or a pick (nothing, coins of one kind, or an item by
  name), are the installed string table's lines by id. Tracking opens the
  track window, the skin's `TrackingWnd` where the skin has one and the
  client's own panel otherwise, emptied until the server's list comes. The
  list keeps the server's order and leaves out spawns the zone does not
  know, each name in the colour of its level against the player's by the
  track window's own rule, which is not Consider's; the program's light
  blue near the green edge is drawn blue, and the green threshold's
  rounding and edge are inferred (checklist 6.444). A click chooses an
  entry, kept across a new list while it is listed; Track follows it and
  closes the window. Cancel stops tracking and closes the window, as
  `/stoptracking` does, since the program binds the two to one routine;
  the close box only closes it (inferred, checklist 6.446), as Escape does.
  A bearing's side word is put in by its words from the string table.
  While following, the session's bearing lines say where the spawn lies,
  and its end lines say when the spawn is gone or the six minutes pass
  (checklist 6.441). The Ranger's colour filters are drawn greyed and the
  sort and players comboboxes are not drawn, and another class's
  `/tracksort` or `/trackfilter` gets the program's Rangers-only line; a
  Ranger's own, and `/trackplayers`, are answered as before (checklist
  6.446). The host's auto-attack follows the session's at
  every zone change, so a new zone starts with it off on both sides
  (checklist 6.445), and an off the client sends on its own, when the
  player stops standing or dies, goes again until it leaves a full queue.
  Fishing's liquid test is made at the press, from the zone's collision and
  the player's place then; with no zone collision loaded it answers dry and
  the server decides. Scripts gain `click tracking N` and `click track`, and
  the script report a tracking line.
- Ride lifts as the Titanium program does (Batch B1). On EQEmu and P99,
  vertical doors (lifts, sinking floors and platforms) rise and sink at
  their type's travel and speed, counted from the server's action, and
  slides go their type's distance and direction. Each door returns on its
  own after its type's delay from its arrival: 10 s for ordinary doors, 20 s
  for most others, never for a lift whose field is over 170; types 40 and 45
  go back by the click the networking sends. A door holds the player up or
  stops them only as the program's rule says, so a hinged door is no floor,
  and route searches use the same rule. A player on a rising lift, still or
  walking, stunned or not, is carried up by the lift's own rise since the
  last sample, however long the frame took, and each move on a lift names
  it so the movement guard allows its rise. Nothing above the rider stops
  the carry, as the program tests nothing overhead while a lift carries
  (read R1d; checklist 6.427). A player who steps off a rising lift is
  carried no further,
  and the step still names the lift that raised it. Between samples the
  model is drawn on the rising floor. A door is in click reach, in 3-D within 20,
  of its origin where it stands now, so a lift resting raised is used from
  its top; the program measures from the clicked point on the door as drawn,
  within the player's size and 20, so ours is short of it (read R16b, R16e;
  checklist 6.436). A door that moves into the
  player, such as a lift landing around someone beside it, no longer holds
  them in place: its walls let them walk out, and its floor still holds them
  up (checklist 6.439). The movement report names the door whose floor is
  under the feet, if any. A lift that sinks drops its
  rider at once, as the program's floor sweep does, rather than leaving
  them standing on air until the gap passes a step. The script report lists nearby
  doors with their mechanism, field, offset and solidity. EQMac servers keep
  their doors solid both ways (checklist 6.425). At a lift whose rest floor
  lies inside zone geometry, the rider is carried up and rests on the lift's
  floor under the deck; the ordinary floor sweep stands them on the deck with
  their first step, and the lift does not carry them down from there: when it
  leaves, they stand on the deck. A rider at such a lift's origin rides into
  the zone's own column. What the program does at the top, and how its rider
  goes down, is unread (checklist 6.440).
- Look and swim as the Titanium program does (Batch M slice 3). Look Up
  and Look Down (keypad 9 and Page Up, keypad 3 and Page Down) tilt the
  first-person view while held, ramping as the turn keys do up to straight
  up or down, and Center View (keypad 5 and Home) levels it; in the chase
  view the keys do not tilt it, and Center View returns it to its opening
  pitch behind the player (checklist 6.422). The new Look Spring option,
  off by default and read from `eqclient.ini`, brings the first-person view
  back level when no look key or mouse look holds it. Backing up in water,
  unless ducking or sneaking, goes only at the buffs' speed modifier, so
  not at all without one, as the program's does.
- Move and look as the Titanium program does (Batch M slice 2). A
  jump takes a tenth of the maximum endurance, at most 50, off the shown
  bar at take-off, until the server's next report. The mouse turns the
  program's (0.5 + 1.5 x (s - 1) / 7) x 512 heading units per screen width,
  the sensitivity setting spanning the program's 1 to 8 (checklist 6.418).
  The chase camera sits 0 to 30 above the eyes and 2 to 200
  behind (farther on the long leash, at the same steepest slope), looking
  down at the player, never below eye level; other views are the free
  camera's. A strafe goes at the run speed running and the walk speed
  walking, halved while ducking. The duck key's toggle gains a test. The
  air still slows a fall once a 50 ms step: the program does it once a
  frame, and taking 60 frames a second would about halve the damage of
  mid-height falls, so it waits on a recording (checklist 6.419).
- Jump and turn as the Titanium program does. A hurt or overloaded
  player's jump starts at the same health and weight share that slows
  running. A jump from standing still with no forward input crouches for
  half a second first, and backing up drops it, on Titanium as on the
  Mac-era client; a strafe-only jump still goes at once (checklist 6.417). A jump is refused with the official line when endurance
  is at or under 50 and at or under a tenth of the maximum (the client's
  estimate; with no estimate the jump goes as before, checklist 6.415). The
  turn keys ramp up from 20 to 240 heading units a second over a fifth of a
  second, and to 160 while walking (the ramp steps at 60 a second,
  checklist 6.416).
- Add the General page's Allow Auto-Stand option, on by default as in the
  official client. Off, a sitting player stays put when they move forward
  until they stand.
- Typed slash commands now resolve as the Titanium client resolves them.
  The word is matched against the start of each official command name, in
  the official order, and the first match wins. So `/s` is `/split`, `/l` is
  `/location`, `/m` and `/se` are `/tell`, `/me` is `/emote` and `/raid` is
  the Raid window. A game master's command does nothing for a player. Only
  a word that matches no official name reaches this client's own commands
  (`/social`, `/ranged`, `/harmtouch`, `/layonhands`). Any other word is
  passed over without a line (recording checklist 6.413), and so is a line
  starting `//`. `/rsay` sends raid chat, and `/group` and `/raid` no longer
  send chat; `/raid` opens or closes the Raid window, whatever follows it.
  A bare `/` is `/who` because an empty word starts the table's first name,
  which retires the inference recorded as checklist item 6.328.
- Add the Titanium client's contacts and guild commands. `/reply` and
  `/rtarget` use the last 50 players who sent a tell. `/friends` and
  `/ignore` keep 100 names each per character. The first lists come from
  the installed client's character file, or its defaults. Ignored players'
  chat is hidden, except from a game master. `/who all friends` lists the
  friends online, and says when the list is empty. A guild message of the
  day is shown only when it is new and not empty; the one `/getguildmotd`
  asks for always shows, in the guild colour and log line.
- Answer guild invitations as the official client does. The confirmation
  dialog asks about joining or a higher rank. Every other case is answered
  at once, in the official lines. Add `/guildinvite` (with officer offers),
  `/guildremove`, `/guildmotd`, `/guildleader` and `/getguildmotd`, each with
  the official checks. A guild's roster is kept as the server sends it, and
  `/guildremove` and `/guildleader` name a member of it before they say
  their line.
- Add `/split` and `/autosplit`, and the bank window's Change button, which
  is offered only where the server takes a banker's change.
- `/follow` now follows the targeted group member on foot, with the
  official client's turn steps, walk and run distances, and stopping rules.
  The group window's Follow button still joins the group the player was
  invited to. A stun holds the follower until it lifts, autorun ends
  following like the other movement keys, and a mouse turn made meanwhile
  is not kept. Inferences (the dialog's timeout, the clear-path test,
  letter case in `/autosplit`, and others) are recorded as checklist items
  6.410 to 6.412.
- Keys typed into the chat line no longer reach the game when Enter closes
  the line in the same frame, so a digit at the end of a line no longer
  presses a hotbar button.
- Build zone navigation meshes by default. Script walks plan over the mesh and
  warn in the log and the Execution tab when they fall back to grid search.
  `--no-navmesh` turns meshes off; the old `--navmesh` flag is still accepted.

- Look up and swim forward to use Titanium's shoreline boost near a
  reachable supported bank. The renderer sweeps the capsule and the worker
  replays the bounded frame trace through ordinary position updates. Frames
  longer than 50 ms count as 50 ms, which only lowers an arc; the profile's
  frame bound, lifetime and damping are inferred (recording checklist 6.407).

- Correct the Titanium floor-sweep radius to 0.1 times the model's scaled
  standing reference (this client's standing-height estimate, inferred,
  6.347), which slightly raises how high one step can reach.
- Let opt-in Fly pass through mapped liquid while retaining solid collision.
  Settle permission changes with the session worker and report the result in
  script movement diagnostics.

- Resize the Runbook from an edge or corner. Wrap checklist rows to fit
  and remember the size with the character's window layout.

- Keep Titanium sliding door pose, picking and collision together. A script's
  right-click press on a spell gem or buff is dropped when native input takes
  over, so a native release cannot complete it. Background scripts can
  minimize and restore the Runbook through the ordinary window controls.
- Right-click a spell gem to forget its current spell (inferred, recording
  checklist 6.405). Fit Effects and Songs icons to their skinned layout
  (inferred, 6.406) and explain when a cancellable buff's server slot is
  unknown.

- Expose the Project 1999 session's ordinary assist, dice, emote and
  listing commands through chat and script dispatch. Presence requests and
  received listing changes are shown separately. Script `slash emote` and
  `slash random` steps, which reach everyone nearby, are refused outside a
  network-constrained local test session, as `chat` steps are.

- Keep identical scoped Runbook retries idempotent after an admission
  change. Track harness and window exports with separate files and status.
- Keep the full Bind Wound recovery visible. Distinguish an unanswered
  bandaging result from uncertain bandage stock.
- Bound inspection note and landmark file reads, protect oversized
  landmark files from replacement, and share immutable installed spell
  definitions across sessions.

- Pin networking ebdff963 (Batch B2 landing): the Titanium class tools,
  Fishing, Pick Pockets, Begging, the trap skills, Pick Lock, Tracking and
  `/stopsong`, as the program uses them, with the session's own line for a
  press during a class tool's wait (checklist 6.447).

- Pin networking 0e45bfcc (Batch B1 landing): Titanium lifts and doors as
  the program moves them (vertical travel and speeds by open type, slides,
  floor and wall solidity, the client's own returns, and the return click
  for types 40 and 45), the movement guard's allowance for a lift's rise
  while a sample names it, and a door's click reach to where it stands now.
  It also brings the zone-in admission of a player with an empty inventory,
  such as after a death (checklist 6.437).

- Pin networking 9d9d0ee1 (Batch M slice 3 landing): Titanium's own position
  update carries the program's movement-history entry counter, goes out by
  the program's flag rule (a straight run once a second), repeats while
  frozen and stops while stunned; the session grants the rate for backing
  up in water; and a moving player stops only on this client's own stop,
  so a frame stall no longer sends one.

- Pin networking 835c95d2 (Batch M slice 2 landing): Titanium strafes on the
  selected base speed, and the grant carries the walking strafe rate.

- Pin networking 4ef182e4 (kept-grant landing): a change in the player's belongings (an item
  eaten, drunk, looted or moved, or coins) keeps the movement grant until
  the new speed inputs land, so a jump, a crouch or autorun under way is no
  longer dropped.

- Pin networking 51c94173 (Batch M slice 1 landing): a jump starts at the
  health and weight factor that slows running, and the movement guard bounds
  its rise by the factor it launched with.

- Pin networking 462baf69 (Batch A landing): friends who, guild requests,
  splitting and a banker's change on the Titanium wire, offered on `EQEmu`
  and Project 1999; a waiting guild invitation and the member list do not
  outlive the zone connection.

- Pin networking 0d93a466 (P99 repairs landing): the bounded Titanium
  shoreline impulse, with each replayed frame counting for at most 50 ms.

- Pin networking ec34373e (cycle 10 landing): ordinary P99 assist, dice,
  emote and presence commands; an accepted assist also moves the server's
  stored target. Station placements, combines and NPC gives no longer leave
  carried weight unknown, which paused movement until zoning.
- A landmark file reached through a link is treated as unreadable, as its
  save already refused it, instead of loading as editable and failing every
  save.

- Pin networking 97212d8d (cycle 09 landing): Bind Wound's button time runs
  out in full after every use, one bandage decrease settles every carried
  stack, and an unanswered player inspection holds the next request to that
  player for up to five seconds (inferred, recording checklist 6.400). The
  installed zone boundaries are always offered to the networking layer, which
  decides where same-zone pads use them. The P99 knight reuse estimate is
  labelled inferred (recording checklist 6.399).
- Resolve supported P99 same-zone pads from installed geometry and current
  zone points. Script reports distinguish the local landing from received
  server placement. Attended verification is pending.
- Show received Titanium server dialogs and inspect a nearby selected player
  on EQEmu and Project 1999. The inspection panel displays received equipment
  fields and note text. Item selections, received inspection details, and
  clicks bring the corresponding inspector to the front.
- Render installed lights in supported Titanium interiors and apply supported
  low-light vision. Ordinary invisibility and target eligibility use the
  observer's current See Invisible effect when the inputs are known.
- Offer bounded swimming in mapped classic water on Project 1999.
  Titanium wet movement samples the actor origin, with the native head
  probe used separately for the air meter. Live P99 wet movement and
  liquid damage remain to be verified.
- Play installed MP3 cues named by `sound name.mp3` script steps and received
  sound requests. Only installed files are read; two MP3 voices play at once,
  a cold cue may wait up to eight seconds and a cue stops after 300 seconds
  (inferred, recording checklist 6.398).
- Show received marquee banners above the scene with their hold time and
  packed opacity (inferred, recording checklist 6.397). A death keeps queued
  banners and sounds; other world resets clear them.
- Save named map landmarks per world, character and zone, shown as teal
  diamonds with range and bearing from the character.
- Outline tracked names' models through scenery with the map's **3D**
  toggle. It departs from the official client, so it starts off and needs
  gameplay departures.
- Compose owned item links from scripts with `compose_owned_link`. A
  structured script run reports `total_steps` as null in `status.json`, and a
  control-flow run takes no appended lines from `--script-follow`.
- Hold the knight and discipline buttons back from the Combat page where
  the session does not offer them, so the ordinary abilities keep their
  places and script indices.
- Take the chat-link length budget from the networking server policy rather
  than a protocol comparison.

- Add typed variables, read-only client observations, conditions and bounded
  loops to eqscript. The workbench shows branch decisions, active loop counts
  and variable values. Existing action scripts use the same controls.

- Use Ctrl+right-click on a displayed Titanium inventory item to add its
  link when the record includes the needed metadata, even during an item move.
- Keep an unchanged book or note selection usable across unrelated inventory
  updates while its text request is queued.
- Open cached item details while a different inspection request is pending.
  A late reply leaves the selected panel in place.
- Offer the ordinary Project 1999 forge through the nearby object controls
  and show the container only after the server opens it. Keep local item
  move projections distinct from received station and inventory contents.
- Show Project 1999 self-targeted Bind Wound requests separately from server
  results. After the request ends, affected slots show unconfirmed stock
  while unrelated inventory actions resume.

- Allow `gm traindisc MAX [MIN]` on network-constrained local EQEmu sessions
  to prepare learned disciplines for test characters.

- Apply a single-stepped social control. A single-stepped play runs its first
  line and retires its remaining lines at the step boundary.

- Scope social definitions and bindings to exact character profiles. Keep
  ordinary legacy hotbar bindings and require rebinding legacy socials.
- Stop script-owned socials when their executor yields or ends. Use named
  local script controls and keep deferred target changes out of socials.
- Keep linked chat drafts when the routed text would exceed EQEmu's expanded
  limit or the tell recipient exceeds its field size.

- Save up to 120 named socials per character and bind them to a hotbar page.
  A social runs up to five ordinary slash commands with optional
  tenths-of-a-second pauses and a cancel command.

- Shift-click a retained received chat item link to insert it into a draft.
  Linked drafts survive zoning on the same connection and known profile.

- Draw received arrows and thrown items in flight using installed item models.
  The script report separates received flights from rendered models.

- Apply received same-zone moves at the absolute landing supplied by the server.

- Follow local EQEmu server-owned same-zone pad handoffs through ordinary
  walking and received relocation. Reset movement and boundary detection at
  landing, and expose a bounded script wait for the received instruction.

- Added Evasive and Defensive on Titanium through Actions, the hotbar and
  named commands. Received shared discipline reuse, linked spell timers and
  active discipline slot updates are tracked per admission. Exact empty
  slot replacements clear the active state. Staged discipline state preserves
  the cancellation revision.

- Added the Titanium knight actions Lay on Hands and Harm Touch through
  Actions, the hotbar, and ordinary slash and script commands. The hotbar
  distinguishes the local recovery estimate from received profile recovery.
  A matching instant class refresh consumes its cast request even when the
  server sends no cast start. A new admission clears the previous knight,
  discipline, and linked spell reuse timers.
- Open the ordinary resurrection and translocate confirmation dialogs
  for supported P99 offers. Answers identify the displayed offer, and
  repeated wire-identical offers are withheld during that admission.
  Movement and recovery follow received server updates.
- Offer beneficial-buff cancellation on P99 through the same Buffs and Songs
  controls. Keep received slot membership and show an unknown outcome when
  the two-record request was only partly submitted.
- Open P99 skill training through the ordinary trainer interaction and
  Training window. Show received skill changes and estimated prices.
  The practice point count becomes unknown after a request. Re-enter the
  zone before practicing again or reopening the same guildmaster.

- Group Interface scale with ordinary QoL settings. Place **Run a Little
  Faster**, **Walk While Winded** and **Memorize Without Sitting** in the
  **Dangerous** section with the other flagged options.
  When space allows, either slider's caption, track and value share one
  line.
- Confirm an ordinary Titanium cursor item drop from Inventory on local-only
  EQEmu. Escape cancels the pending confirmation. Scripts can open it with
  `click drop` and use the ordinary Yes/No buttons. A fresh inventory snapshot
  resolves the cursor hold. Ground objects follow their own received updates.
- Report completed falls when their cost can be established while a drop
  awaits inventory evidence. Active
  movement can resume once the worker accepts a current upper bound on
  carried weight. A speed recalibration preserves the vertical history of
  an airborne jump or fall and any landing report waiting for queue space.
  A cursor resync can preserve the fall bound while movement is paused.
  If the load and landing cost are unknown, the client sends no report and
  says so in chat. Ground drops are local-only EQEmu, so this case does not
  reach public servers.
  `ClientWorld::fall_weight` continues to return `Option<f32>`.

- Set **Run a Little Faster** from 1.00x to 1.40x on the QoL page. Existing
  enabled checkboxes load at 1.10x, and new profiles start at ordinary speed.
- Keep moving while a speed change settles: new movement uses the lower of
  the applied and requested speeds until the worker's receipt arrives, one
  option request is in flight at a time, and a zone reset resyncs the
  choices. Without gameplay departures the defaults are retained.
- Consider replies map the received faction code to its standing phrase in
  wire order. Codes 6 to 9 were reversed.
- Consider chat uses the fixed Titanium palette, including its even-level
  white, and a native light blue summary. The renderer uses one representative
  phrase per color. The network policy keeps the received color on every
  server. An optional level estimate falls back to the received color when
  either level is unavailable.
- Use the networking game's instrument scaling for movement-related buff
  effects. Signed snares and the existing bounds and unknowns keep their
  behavior.
- Add a hidden, movable Runbook checklist for a local script harness. Rows
  show only results the harness reported, stale IDs and conflicting terminal
  results are rejected, and the state survives closing and reopening.
- Offer **EQ → Runbook** only in launches with `--script-control`. Checklist
  results accept an explicit null note as well as an omitted note.
- Keep the next air and lava checks due while a movement result is pending.
  Hide the air gauge after 250 ms and evaluate one due check against the
  next usable worker position. A pending Move survives a same-admission
  reset and requires a result with its admission and request stamp.
  **Breaking:** `Moved` and `WorldEvent::MotionSent` now include `created`.
- A cast request times out after five seconds through a typed event. A
  compatible delayed own start retains its request spell through
  `CastLateBegin`. Ordinary item casts use the matching spell-bearing
  Mana result. Exhaustive event matches now include `CastLateBegin`.
- Show Air Remaining during ordinary mapped Titanium immersion, including
  WLD lava that restricts breathing at the head. Local-only EQEmu sessions
  report drowning after depletion and lava heat from mapped body contact.
  Turning off Take Environmental Damage withholds the reports while air
  still runs. **Gills for Days** starts off, needs the session's gameplay
  departures, and disables the local air counter and meter. Lava heat
  continues to follow the damage setting. A due liquid report uses the
  worker's last observed position before the next move is queued.
- An unconfirmed spellbook edit releases the book for other edits when the
  session reports its timeout. A retry with the same possible reply requires
  a fresh admission. Received gem clears update the slot independently of
  which request they answer.
- Release a superseded cast while keeping a different pending spell.
- Keep a newer cast's request alias when an older cast is released. Preserve
  skinned spellbook edit receipts through a temporary link interruption and
  report worker timeouts. Check known installed Titanium class and level
  requirements before sending a scribe request; whether the official client
  makes that check locally is unread (inferred, recording checklist 6.394).
- Retain an early pet buff snapshot for up to one second until the owned pet
  resolves. Discard it when the spawn is replaced or its ownership conflicts.
- Scripts can `interact` with the exact selected merchant, banker or corpse
  through the same path as the UI, `inspect_link` a received chat item link,
  and drive the spellbook Search field and its Clear button. Reports carry
  the interaction tuple, an unconfirmed merchant opening and received item
  links. A merchant request the server never answers no longer pins the
  interaction fence to that merchant: a later request or any opened shop
  settles it.
- Hold Titanium travel after a fresh placement below a nearby installed floor
  with neither a lower surface nor mapped liquid below. Allow turning at the
  received XYZ and warn once for the held location.
- Include the admitted size, local body, floor support, and target sightline
  in script movement reports.
- Refresh the player's held models and paperdoll after a submitted Titanium
  equipment move when the item definition supplies a base model. Received
  wear and inventory corrections take precedence.
- Add the off-by-default Jesus Mode option. Walk on mapped water and lava
  reached from above at ordinary ground speed where gameplay departures
  are offered.
- Center the target name and draw it in bold where the face is available.
- Keep detached chat windows in their previous stack order when the HUD is
  rebuilt. The skinned dock stays bare when empty, and chat links remain
  clickable when their lines are nested within the viewport.
- Give spellbook search and set names the same input focus rule as other
  controls, including when a local script runs with the window unfocused.
- Apply received helmet dyes to numbered helmet textures while preserving the
  exposed face. Draw received one-shot animations at their playback rate.
- Fire a bow or throw a weapon once from the Titanium Actions window, a
  hotbar binding, `/ranged`, or the script step `slash ranged`. The client
  rechecks the target and equipment before sending and shows server-reported
  combat and inventory updates.
- Use `/stopsong` as a Bard on Titanium EQEmu. A tracked gem cast has one
  second for a matching update before the client releases its hold and
  reports the stop as unconfirmed. If no cast is held, the client reports
  unconfirmed song state on submission. Song effects follow server updates.
- Stop spell-set apply with the actual reset reason and keep the panel's
  selection and draft through temporary interruptions. An unanswered book edit
  remains unconfirmed after a same-admission link interruption.
- Keep Titanium mana and endurance estimates available for confirmed effects
  whose mechanics cannot alter those capacities, including instrument-scaled
  effects in that category.
- Use `/pet target` to select your visible pet, including a charmed NPC.
  Pet orders use the current pet identity, and attack uses the current
  target selection. Ownership loss, death and spawn replacement clear stale
  pet details. `/pet guard me` sends its own Titanium command.
- Script reports include bounded merchant stock, selected quote, corpse listing
  and exchange coin observations for local transaction checks.
- Show Titanium EQEmu translocate consent and bind each resurrection or
  translocate answer to the question displayed. A held click cannot answer a
  replacement. Death, zoning and link loss dismiss the offer; an offer left
  unanswered is declined after the session's deadline. Script reports
  distinguish the current and displayed tokens from a worker answer, expiry,
  interruption or refusal.
- Scripts on a local EQEmu session can `gm spawn` a temporary NPC fixture
  with explicit fields and `gm depop` the selected one; `move` accepts
  `camera_forward` and `camera_back`.
- Wade and swim through mapped water in Titanium EQEmu sessions. Look up
  or down while swimming to surface or dive, and follow a supported bank
  back onto land. The bounded swim rate does not model swimming skill,
  breath, or drowning. Script reports separate local liquid contact,
  rendered position, and the last server placement.

- Report a local scripted `give` refusal through the script result once.
  Native click refusals still appear in chat.
- Draw server-reported rain and snow in zones with a sky. See the World
  Clearly hides precipitation locally. Try the offline sequence with
  `--demo-weather`.
- Save, rename, delete and apply named spell gem layouts from the spellbook.
  Sets are stored per character and world. Spellbook changes wait for their
  individual results: a memorize, forget, delete or swap made while the
  previous one is unanswered is refused. An interrupted set reports the last
  observed layout.
- Drag chat tabs to reorder them, open a separate chat window, or dock them into
  another tab strip. Closing a detached window returns its tabs to the main chat.
  Each character keeps the tab arrangement and window placements.
- Stop a scripted `give` at the failing line when the target or cursor is
  unsuitable, an exchange is in progress, or the local session queue refuses
  the offer. A queued offer still awaits the server's answer.

- Search learned spells in the spellbook by name. Results follow book-slot
  order and preserve the source spell and slot for inspection and memorizing.
  Clearing search restores normal browsing.

- Draw the larger local player arrow above other map markers and labels. Show
  travel direction with a line and colored tip, and limit ground item squares
  to the same range as nearby item models.

- Cover the chase camera's 89-degree pitch bound in both directions on the
  classic and long leash, including the view's heading and eye-centered zoom.

- Explain movement pauses in the System chat while the client applies movement
  options, once per wait in the current admission.
- Use networking policy for mouse-heading snapshots, movement fatigue, door
  cursor checks and note/book routing. Describe unresolved buff-cancellation
  requests in terms of the missing fade.
- Document the current server availability of buff cancellation, cursor-item
  destruction, merchant quantities, movement and book options, and list polls.
- Breaking API: removed the unused `qol::Kind::Unlocks` variant,
  `Fix::unlocks`, `Fix::unlocking` and `Settings::unlocked`.
- API: `ClientWorld::reading_window` returns the pinned networking's
  `books::ReadingWindow` for the open text; buff cancellation adopts
  `Progress::FadeObserved` and `Progress::Changed` from the pinned networking.
- Show the networking's player-admission failure on the login screen before
  the session ends, instead of a bare disconnect.

- The Quality of Life page's gameplay departures (Walk While Winded, Memorize
  Without Sitting, Run a Little Faster, Fly) are offered only where the session
  lists `Capability::GameplayDepartures`. Elsewhere they are greyed out and the
  session keeps the official client's movement and memorization whatever the
  saved settings say; movement input is never held waiting for a choice the
  server type refuses. The pinned networking lists the capability on every
  checked server type while the departures are under test (2026-11-06).
- API: `movement::offered_options` is the movement choice a session takes;
  `qol::Fix::needs` names `Capability::GameplayDepartures` for the four
  departures.
- Quality of Life page: See the World Clearly, Walk While Winded, Loot Corpses
  Automatically, Floating Combat Text, Read the Spellbook Standing, Memorize
  Without Sitting, Show Invisible Entities, Answer List Presence Polls, and the
  unsafe Run a Little Faster, Fly and Exit at Once, all off by default; the
  Particles page's Show Spell Effects. First-person view at minimum chase zoom
  and head-focused zoom; chase pitch to 89°. Titanium `[KeyMaps]` movement and
  posture bindings are read from the installation. Simultaneous forward/back
  and strafe ground movement, mouse-look steering with immediate Titanium
  turns, door double-click, cursor-item destruction with confirmation, the
  merchant quantity picker, right-click beneficial-buff cancellation,
  `/exit` and `/quit` aliases, memorized spell-gem artwork, and settled
  animation transitions.
- Resize explicitly sizable installed chat screens by their edges and corners,
  retaining widgets, anchored content, clipping and full size across rebuilds
  and restarts. Fixed Inventory and Spellbook remain fixed. The 160×100 logical
  chat minimum is client usability policy; native numeric limits remain unknown.
  Window-layout v2 retains sizes and reads legacy position-only records.
- API: `sidl::Screen::sizable` preserves `Sizable::{Omitted, Invalid, Fixed,
  Enabled}`. Screen struct literals must supply the authored declaration.
- Return to login with a specific retry message when the server completes a
  zone handshake but the client cannot read the character data. This also
  applies when entering a transfer destination.
- Distinguish a received camp logout reply from the normal local close deadline.
  Both preserve the requested selection or desktop destination. Retain the
  departing admission and evidence in lifecycle reports; a deadline alone does
  not confirm server logout or cleanup.

- Keep explicit background scripts running while their window is focused or
  passively observed with the pointer. Genuine keyboard, button and wheel input
  still takes ownership; Stop and scripted-click target checks remain available.

- Follow admission-scoped server target changes and clears without echoing
  selection packets. Preserve pending local choices and refuse ambiguous ability
  recipients; unknown IDs and replaced spawns remain unavailable until resolved.

- Read P99 notes and books through the selected worker inventory revision and
  enqueue time. Refuse outstanding item projections or stale holdings before
  submission. Only supported server text opens a note/book window; death,
  transfer and disconnect clear it, and suspended arrivals cannot reopen it.
  Preserve EQMac's nonzero book-kind behavior separately from Titanium.

- Separate carried Combine controls from world-station availability using
  `Capability::WorldContainers`. P99's carried offer enables no station hint,
  open/close/world-combine or station script approach. Combine waits for queued
  item-move results and keeps products/consumption separate from its reset.
  Additive `ground::nearest_usable_for` selects only offered object kinds.

- Follow the network-owned spell-table requirement for provider lifecycle and
  initial readiness instead of matching provider policy names in the host.
- Post automatic-food preferences only to admissions offering `Capability::Meals`,
  keeping the saved choice on servers without meal support. Inventory support
  alone no longer enables the meal option or sends an unsupported zone-in update.
- Add explicit `--script-background` input ownership and a non-activating
  initial window request. Returning to the client cancels held script input;
  default launches, local-only commands and gameplay guards retain their rules.
  API: `script::InputMode`, `Script::input_mode`, `Script::for_viewer`,
  `ViewerConfig::script_input_mode` and `Phase::WaitingForInput`.
- Add opt-in `--script-control` local file requests for explicit scenario starts,
  targeted Stop and retained status, including recovery after terminal errors.
  Runs share the workbench executor and limits; active runs reject replacement.
  API: `ViewerConfig::script_control` and `Script::for_viewer`.
- Track admission-scoped death-bind knowledge separately from death-packet
  details. Show the existing death notice and action/pose lifecycle without
  manufacturing a corpse; keep duplicate notifications quiet and clear state
  on the next admission.

- Start every generation's bindings from its program's own key table
  (`eq_client_assets::keys::EQMAC` added beside `TITANIUM`; Titanium gains
  Spellbook Ctrl+B, Sit/Stand Ctrl+S, Walk/Run Ctrl+R and Map Backspace/M).
  Native commands this client does not support are `Command::Reserved` and
  stay unbound; target previous, strafe, loot, trade, free camera and hotbar
  key editing start unbound. Saved character bindings keep precedence.
- Bind group invitations to their consent identity: the invitation shown is the
  one `/follow` accepts and `/decline` (or `/disband` while one is pending)
  declines, and a formed group names its leader. API:
  `ClientWorld::group_invitation()`, `group_invitation_id()`.
- Keep the session's own-player stun state out of movement and camping:
  API `ClientWorld::stun_state()`, `is_stunned()`, `stun_revision()` and the
  `eq_client_core::control` re-export.
- Add ten retained hotbar pages (`eq_client_core::hotbar::{Pages, PAGES}`);
  the shortcut hold that carries a button lasts 750 ms (was 500 ms).
- Preserve complete skin border geometry: `sidl::Border` carries the four
  side-cap pieces (`right_top`, `right_bottom`, `left_top`, `left_bottom`).
- Show unanswered merchant outcomes: `Notice::MerchantUnanswered` reports a
  purchase or sale with no result, and a `PurseUncertain` event leaves the
  purse unknown until the server supplies it. Classic merchant catalog cells
  bind by their `EQTypes` 6000..6079.
- Right-click world characters through the existing interaction paths,
  considering non-interactable or known out-of-range NPCs without changing
  the current target. Keep the existing capability and reach checks.
- Offer a quantity picker on a plain stack click with an empty cursor.
  Shift-click takes the whole stack and Ctrl-click takes one; these controls
  are requested UX, with official modifier parity still unverified. Cursor
  placement, single items and plain merchant selection keep their behavior.
- Cover right-click note/book requests and visible outbox refusals without
  opening a reading window before server text arrives. The shared outbox
  remains the sole owner of posting-refusal notices. Render classic book
  backticks as line breaks in notes and paginated books.
- **Breaking:** renderer `Session` now supplies `inventory_move_rules` from the
  network producer. Configure `ClientWorld::plan_inventory_as` before queuing
  moves; missing policy refuses planning. `Reply::InventoryMove` adds
  `present_error` while preserving typed dependent refusal errors.
- Compute movement weight, equipment and food from one ordered worker replica
  (`worker_inventory`), keeping queued display/planning projections separate.
  Same-admission resets retain pending result identities for late submissions;
  new admissions and terminal resets discard them. Dependent refusals drain
  without repeating the root chat notice.
- Supply the network-owned optional `EqMacFatigueInputs` from the same proven
  worker inventory. Signed strength stays uncapped until the session applies
  fatigue; known stamina is capped to 1..255. Keep a stable conservative scalar
  fallback so fatigue-only ticks leave the exact posted report unchanged, and
  display current capacity through the network formula. Missing prerequisites
  stay unavailable; Titanium capacity and zero-sentinel behavior are unchanged.
- Offer the door hint and the Use key (U by default) for supported ordinary
  EQMac doors with a current empty cursor, generation-specific reach and
  settled hinge. Animate received actions and native local return timing;
  sending a click does not open the door. Specialized, static and unknown
  mechanisms stay visible without use. Additive `doors::DoorTable` APIs: `apply_for`, `supports_use`,
  `use_distance` and `hinge_fraction`; re-export `doors::eqmac`.
- Keep autorun during a continuously positive speed recalibration. Actual
  withdrawal, admission and unsafe readiness resets still clear it.
- Add a bounded, versioned character-lifecycle JSON field to opt-in script
  reports: complete offered lists and policies, uncorrelated creation history,
  and current versus retained admitted identity. Preserve unknown scope and
  source values; malformed/oversized output explicitly forbids consumer reliance.

- Add ordinary named character deletion with an explicit Yes/No confirmation,
  safe Back/Disconnect while uncertain, and shared `delete NAME confirm NAME`
  scripting. Reports distinguish pending, unconfirmed, local refusal and absence
  observed in a specific refreshed list; absence never claims permanent deletion.
  Breaking API migration: character lists/events require connection generation
  and deletion capability; commands/events/replies add typed deletion variants.
  Keep actual session/list scope, including across reconnects and late replies.

- Apply item moves to a local projection and send them in order without
  waiting for the worker between clicks; scribing waits for queued moves. A
  refusal rolls the projection back to the server's state and refuses the
  moves queued behind it. API: `ClientWorld::inventory()` returns the projection
  and is no longer `const`; new `queue_inventory_move` and
  `inventory_moves_pending`; `InventoryState::settled()` removed; `click_slot`
  returns `bool` and takes `&mut OnlineState`.
- Show the Skills window by the generation's own list, rank and value rules
  from per-generation tables shipped as data (numbers only), list languages,
  and name language zero from the received selector; the Mac-era selector is
  unread, so its row is withheld while its received proficiency is retained.
  API: new `eq_client_assets::skills`,
  `InstalledClient::skill_rules()`, `ClientWorld::language_zero_selector()`;
  `skills_revision` also advances on level and language changes.
- Honour authored material sidedness for placed objects, mirroring one-sided
  materials of reflected placements. API: `ZoneModel` gains a public
  `materials: Vec<ObjectMaterial>` field; new `ObjectMaterial`.
- Select an available helmet texture family instead of treating every head
  material as the face. API: new `outfit::material()`; `dressed()` swaps only
  the `00` head materials.
- Start a script's menu-entry wait when the opener's click is released, not when
  the pointer wait begins.
- Drop held network events when a session restarts, so an old session's events
  cannot enter its replacement. `select_spots::BUILT_IN` is now public.
- Keep movement input calculation available for provably stat-neutral equipment
  histories without confirming their placement. Affecting or unknown equipment
  histories remain pending even after a local round trip. Report pending equipment
  as prediction uncertainty, and log typed movement/equipment inputs separately
  from the combined load display for script diagnostics. Unversioned partial
  updates cannot retire affecting history; non-neutral readiness remains
  conservative until a full baseline or the existing settlement policy.
- Add `--spots` to the selection proposal example for explicit full-document
  output preserving audit headers, comments and existing reviewed rows. Default
  output remains row snippets; every generated row stays unreviewed.
- Forward typed local loot results with their original admission, action and
  available creation time. Release only the matching refused opening or item
  request, show its reason once, and retain unlooted rows and authoritative
  holdings. Local submission continues to await separate server loot news.
- Keep close refusals informational: existing close commands have no creation
  time and cannot identify a newer window or pending item. Diagnostics remain
  log-only. `world::Reply` gains an exhaustive `LootRequest` variant for consumers
  of the matching network API.

- Offer no door where the server policy only receives door state: the HUD
  hint and F skip doors on such servers (TAKP) instead of offering a use the
  server refuses.
- Send a script's `create` starting city as the selection's generation sends
  it: the Titanium choice number named in the script is translated through the
  city's name in the generation's own list, so a Mac-era server receives its
  start-zone ID instead of a refusal.
- Select spell-provider semantics through the typed network accessor and bind
  actual attempt IDs from numeric status fields, without protocol-name checks
  or parsing display labels. Core's existing `spell_tables::Policy` name now
  reexports the network-owned provider policy.
- Preserve the released display-only status constructor. For the P99 provider,
  a Connecting status without a typed run ID leaves spell mechanics unavailable
  rather than inventing identity or aborting the connection. The unreleased
  exhaustive bridge `Fact` enum adds `RunUnavailable` for this case.
- Emit one chat notice when a provider first becomes unavailable. Repeated
  failures and reconnects in that failed lifetime do not spam notices; explicit
  provider replacement rearms the transition. Ordinary synchronization waits
  do not report failure.

- Correct character-select proposals against drawn floors, upward triangle
  winding, dry supports and camera limits; review zone placements while keeping
  unresolved cases explicit.
- **API change:** `select_spots::propose` takes separate drawn and upward-floor
  worlds. Add `propose_select_spot`, `Preview::selection`, `SelectionPreview` and
  `SelectionCapture` for offline selection audits.
- Apply P99 spell-table registration and zone replay to a separate installed
  spell provider, with immutable source snapshots, atomic batches and explicit
  readiness. Preserve destination text and keep other server policies isolated.
- Add `spells::ReplayProjection` and the producer-bound `spell_tables` bridge.
  **API change:** `WorldUpdate::SpellTable` adds an exhaustive enum variant and
  `eq_client_render::Session` now requires a `spell_provider` binding allocated
  with its producer. Route these facts before admission/loading filters; see
  [the provider contract](docs/spell-providers.md).

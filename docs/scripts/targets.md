# UI target reference

[Help home](README.md)
[Command reference](reference.md)
[Examples](examples.md)

Use these targets after `click`, `right_click` or `hover`. Each word of a target is one argument, so the target `slot 22` is written `click("slot", 22)`. For a held click, put the duration first: `hold_click(500, "hot_button", 1)`. A syntactically valid target still needs its window and control to exist. Slots use the client's protocol slot numbering; other ordinals are noted below.

## Inventory, spells and money

- `slot number`: an inventory slot; carried top-level slots start at 22.
- `pack number`: a carried pack slot from 1 to 8, in the inventory window's order; `pack 1` is `slot 22`.
- `bag pack cell`: cell 1 to 10 of the bag in pack slot 1 to 8; `bag 1 5` is `slot 255`. A cell takes a click only while its bag's window is open, as it does for a person: right-click the pack to open it. `click_with("ctrl", "bag", 1, 5)` takes one item off a stack there, and `click("bag", 2, 1)` puts the cursor's item in bag 2's first cell.
- `store`: auto-store the item on the cursor.
- `drop`: select the eligible whole cursor item, stack or bag for ground dropping
  with the plain Inventory's **Drop cursor item** button. An installed skin's
  Inventory has no such button, as in the original, so there
  `click("world", admission, x, y)` on open ground drops it. The saved drop
  preference applies. The default asks for a separate answer, Fast submits without a question, and Never refuses.
  If `report()` shows `cursor_queued` above zero, the click drops nothing
  and says so in chat. Check the cursor item again after clearing the queue.
- `destroy` opens Inventory's confirmation to destroy the entire cursor item
  or stack where the session offers destruction. Answer separately.
- `scribe`: scribe the cursor scroll.
- `book row`: a spellbook list row, counted from zero.
- `book_place place`: a skin spellbook place, from 0 to 15.
- `book_page next` or `book_page back`: turn a spellbook page.
- `book_edit earlier`, `book_edit later`, `book_edit delete`, `book_edit confirm` or `book_edit cancel`: the spellbook's ordering and deletion buttons, for the spell chosen with `book row`. `delete` asks first, and `confirm` or `cancel` answers. A button the session doesn't offer is refused with its reason, as its greyed look tells a person: P99 holds deletion back.
- `memorize gem`: choose gem 1 to 8 when memorizing.
- On Titanium, `click_with("alt", "spell_gem", 1)`, `click_with("alt", "book_place", 0)` (or `"book"` for a list row), and `click_with("alt", "buff", 1)` open the spell in the skin’s item display. Song buttons work the same way. The item-links report includes the displayed spell ID. An item’s received spell effect is shown when inspecting the item itself.
- `spell_gem gem`: a gem from 1 to 8. `click` casts its spell and
  `right_click` forgets it.
- `button spellbook Spellbook_Search`: focus the Search field in either
  spellbook. Use `press` to type and `press("enter")` to finish. Filtered entries
  retain their received book slots. Use `button spellbook Spellbook_SearchClear`
  to clear the query and restore the ordinary page.
- `button spellbook SpellSets_Toggle`: open the saved layouts panel. While it is
  open, use the same prefix with `SpellSets_Name`, `SpellSets_Save`,
  `SpellSets_Previous`, `SpellSets_Next`, `SpellSets_Rename`,
  `SpellSets_Delete`, `SpellSets_Apply` or `SpellSets_Cancel`. After focusing the
  name field, `press` sends its usual key input.
- `hot_button number`: a hotbar button from 1 to 10.
- `tint slot [color]`: open a bag's color picker, or choose a palette color.
- `coins place kind`: a coin box; place is `purse`, `bank` or `give`; kind is `platinum`, `gold`, `silver` or `copper`.
- `pick control`: the quantity picker's `less`, `more`, `min`, `max`, `confirm`, `cancel` or `amount` control.
- `slider quantity percent`: the quantity slider, from 0 to 100 percent.

## Read-only Bazaar search

On a supported Titanium session, `slash("bazaar")` opens the form without
sending a search. The ordinary Bazaar window key toggles it. Use
`click("button", "bazaar", id)` for the installed control's ScreenID:

- `BZR_ItemNameInput`, `BZR_MinPriceInput`, `BZR_MaxPriceInput`,
  `BZR_MinLevelInput`, `BZR_MaxLevelInput`: focus a field, then use `press` to
  type. Fresh Enter uses the same Query handler; holding Enter does not repeat.
- `BZR_PlayersCombobox`, `BZR_ItemTypeCombobox`, `BZR_ClassSlotCombobox`,
  `BZR_RaceSlotCombobox`, `BZR_StatSlotCombobox`, `BZR_ItemSlotCombobox`:
  open the ordinary dropdown, then `click("choice", number)` (counted from 1).
- `BZR_QueryButton` and `BZR_WelcomeButton`: explicitly submit Search or
  request received counts. A greyed Query sends nothing
  through a script either, and says why in the chat.
- `BZR_Default` resets only local inputs; `BZR_UpdatePlayerButton` refreshes
  local choices from received trader signs. Neither sends a request or clears
  request pacing. Missing custom-skin controls remain missing.

The form defaults to no upper price limit and maximum level 70. No upper limit
differs from Titanium's stock Reset value. Empty/zero prices mean no bound;
explicit prices use whole platinum and must fit the SDK's safe copper range.
Result prices preserve copper. Query requires a criterion, as well as the
session's zone, availability and pacing checks. It needs no trader in the zone:
a search that finds nothing ends with no rows.
Normal repeats need a received search end and at least three seconds. An
incomplete ten-second wait discards partial rows and permits an explicit retry;
it does not report success or retry automatically.

This supports no browse, item request, Find Trader or transaction. Opening
the window does not activate a feature the session does not offer. Stock EQEmu
servers offer the search; P99 does not.

## Loot, merchants and tradeskills

- `loot place` uses the corpse item's server place number. Read `place` from the current loot report. If place 0 has been taken and the remaining item is at place 1, use `click("loot", 1)` for the cursor or `right_click("loot", 1)` for inventory. Both require an empty item cursor and retain the chosen destination through NO DROP confirmation.
- `loot_all`: the loot window's **Loot all** button, which takes the corpse's items one after another.
- `loot_done`: end looting.
- `merchant_row slot`: select a merchant row.
- `buy slot` or `sell slot`: buy the merchant slot or sell the inventory slot.
- `buy_chosen` or `sell_chosen`: act on the selected merchant item.
- `shop_done`: leave the merchant.
- `give`: the open Give or Trade window's accept button. `give()` opens an
  offer with the item or coins on your cursor; it does not press this button.
- Give window: `button give GVW_Give_Button` accepts and
  `button give GVW_Cancel_Button` cancels. `done give` also names Cancel.
- Trade window: `button trade TRDW_Trade_Button` accepts and
  `button trade TRDW_Cancel_Button` cancels. `done trade` also names Cancel.
  For example, `click("button", "give", "GVW_Cancel_Button")` presses the
  visible Cancel control through the same UI action as a person's click.
  These controls must exist in the current skin and be visible and enabled.
  Cancel requests cancellation; it does not establish item or coin return.
- `combine slot`: combine in the tradeskill container in a pack slot.

Titanium purchases and sales of multiple available units use the existing
quantity picker. After `buy_chosen` or `sell_chosen`, use the quantity slider
or `pick amount` number box, then `pick confirm` (the skin's Accept button).
Closing the quantity window leaves holdings unchanged. The unskinned picker
also has `min`, `max`, `more`, `less` and `cancel` buttons; selectors require
the corresponding control to exist. A single available unit submits directly.
A changed selection must be chosen again; scripts do not retry an unanswered
merchant action.

## Windows and lists

- `window key`: click a window toggle, such as `inventory`, `spellbook`, `options` or `scripts`. The toggles live in the EQ menu, most of them in a submenu. The step first clicks what shows the entry, if it does not show yet: the menu's own button (`button selector EQButton`), then the submenu's row. It waits up to a second for each to open, then clicks the entry; the script ends if one stays closed. Keyboard shortcuts such as the map's starting `press("M")` do not require the menu; saved bindings still apply.
- The submenus' rows are `EQM_Navigation`, `EQM_Players`, `EQM_Actions`,
  `EQM_Character` and `EQM_Tools`: in the open EQ menu,
  `click("button", "selector", "EQM_Tools")` shows Tools.
- `click("button", "selector", "EQM_CampAndQuit")` clicks Camp & Quit in the
  open EQ menu, which camps and then closes the client.
- `click("button", "selector", "SELW_GuildToggleButton")`
  and `click("button", "selector", "SELW_CombatSkillsToggleButton")` select
  Guild and Combat Abilities. They open the menu and the submenu first, as the
  window shortcuts `click("window", "guild")` and
  `click("window", "combat-abilities")` do. On Titanium,
  Guild needs expansion-mask bit `0x10`. Combat Skills is available to warriors,
  paladins, rangers, shadow knights, monks, bards, rogues, beastlords and berserkers.
- `click("window", "actions")` and `click("window", "actions-window")` both toggle the Actions window. Use `click("window", "hotbar")` for the first hotbar.
- `close_box key` or `minimize_box key`: the window's titlebar control.
- `done key`: a window's Done button, or Give/Trade's Cancel button.
- `button key ScreenID`: a named button in the installed skin's window.
- `scroll_up key` or `scroll_down key`: a window's scrollbar.
- `tab number` clicks a visible top-level tab by its position, counted from 1. If multiple tabbed windows are open, the frontmost matching tab wins.
- `click("actions", "abilities")` clicks the named tab on the Actions window. The page names are `main`, `abilities`, `combat` and `socials`. Show the Actions window first. The chosen skin must expose that tab.
- `option name`: an option toggle by its settings-file name.
- `filter kind`: a Filters page row's button by its kind's stable name, such as `ooc` or `bard_songs`: a click steps the row to its next choice, as the player's does.
- `slider name percent` sets a slider by its position from 0 to 100 percent. Names include `clip_plane`, `max_fps`, `mouse_sensitivity`, `ui_scale`, `run_boost`, `sound_volume`, and `quantity`. On the QoL page, `click("slider", "run_boost", 50)` selects 1.20x and `click("slider", "run_boost", 100)` selects 1.40x.

  On Options → Colors, scripts can set the RGB channels of either floating combat text swatch:
  `combat_text_incoming_red`, `combat_text_incoming_green`, `combat_text_incoming_blue`
  (damage to you) and `combat_text_outgoing_red`, `combat_text_outgoing_green`,
  `combat_text_outgoing_blue` (damage to other known targets). For example,
  `click("slider", "combat_text_incoming_blue", 75)` sets the blue channel to 75%. These original channel selectors operate on the corresponding visible color picker. In Options → Colors, open its swatch, click its hex field, enter six hex digits and press Enter. The preview shows the color saved at the existing one-percent channel precision.
  These use ordinary slider input and save per character. Defaults remain red
  (100/30/25) and gold (100/90/30); floating combat text starts on.
- `dropdown key_filter`: the options key-binding filter.
- `dropdown bug_type`: the bug report window's category drop-down.
- `window friends` toggles the Friends window. Titanium also has `press("ALT+F")`.
  Use `click("button", "friends", id)` for its installed controls. The default
  skin names the tabs `FW_FriendsPage` and `FW_IgnorePage`. Click `NameInput`
  or `IgnoreNameInput`, type the name with `press(...)`, then press Enter or
  click `AddButton` or `IgnoreAddButton`. Select a displayed row with
  `FriendRow_1` or `IgnoreRow_1` (numbered from one). `WhoButton` looks up
  one selected friend, or all friends when zero or multiple rows are selected.
  `ContactButton` opens a tell draft to the first selected friend.
  `DeleteButton` and `IgnoreDeleteButton` remove the selected names.
- `report bug_text` or `report feedback_text`: the bug report or feedback window's text box, which then takes `press(...)` keys as a player's click does. The windows' buttons are `button bug-report ScreenID` (`LocationButton`, `DupButton`, `CrashButton`, `FlagsButton`, `TargetButton`, `CancelButton`, `SendButton`) and `button feedback FBKW_SendButton` or `FBKW_CancelButton`.
- `choice number`: a dropdown choice counted from 1.
- `chat_tab label`: a chat tab by its displayed label, ignoring case.

### Map and graphics packs

Open Options on the General page. Use the full button ID, as in
`click("button", "options", "EQC_Packs_Graphics")`. Each button below
starts with `EQC_Packs_`.

| Button suffix | Action |
| --- | --- |
| `Maps`, `Graphics` | Choose which list to edit. |
| `Previous`, `Next` | Select another row. |
| `Enable`, `Disable`, `Clear` | Add or remove the selection, or empty the draft. |
| `Lower`, `Higher` | Change priority. Higher numbers win. |
| `Rescan`, `Revert` | Refresh the list while keeping edits, or reload the saved order. |
| `Save` | Save the draft for the next start. |
| `Apply` | Refresh graphics for this run. Map changes require a restart. |

Read the labels as [text fields](language.md#current-client-observations).
They contain the actual words from the window, including prompts and errors.

| Label ID | Field |
| --- | --- |
| `EQC_Packs_Title` | `packs.title` |
| `EQC_Packs_Name` | `packs.name` |
| `EQC_Packs_Priority` | `packs.priority` |
| `EQC_Packs_Status` | `packs.status` |

For example, after selecting a list, check `packs.name == "Atlas-HD.4"`
before enabling that pack. Read `packs.status` again after Apply finishes.
Save and Apply are independent.

## Characters and actions

- `character number`: character slot 1 to 8.
- `enter_world` or `quit_game`: character selection buttons.
- `actions`: open the Actions window through its EQ menu entry, opening the menu and its submenu first, as `window key` does.
- `attack`: the attack control.
- `ability combat number` or `ability abilities number`: a button counted from 1 on an Actions page.
  `right_click` on one, or `click` on an empty one, opens the skills
  picker for it.
- `skill_select row`: a skills picker row counted from 1, in the program's
  order; it puts that ability on the button and closes the picker.
  `close_box skill-select` or Escape closes it with no change. The
  `Script ability report` line names each button's choice and, while the
  picker is open, its rows.
- `task_offer row`: a row of the task window an NPC's offer opens, counted from 1.
  Its key is `task-offer`: `button task-offer AcceptButton` takes the chosen
  task, and `button task-offer DeclineButton` or `close_box task-offer` declines
  them all. The `task_offer` [fields](language.md#current-client-observations)
  read the rows.
- `journal row` or `journal_done row`: a row of the Quest Journal's held or
  finished list, counted from 1 without the blank row between tasks and quests.
  Its key is `quest-journal`: `button quest-journal TASK_AbandonButton` asks
  before it removes the chosen entry, which `answer yes` or `answer no` settles,
  and `tab number` turns its pages.
- `window bandolier` toggles the Bandolier window, and `button bandolier ScreenID`
  presses its controls: `AddButton`, `UseButton`, `DeleteButton`, `MkHotButton`
  and `AutoSwapButton`, and `WeaponSet_1` to `WeaponSet_4` for the rows of its
  list. Add opens the text entry window, whose box has the keyboard: type the
  name with `press(...)`, then press Enter or `button text-entry OK`.
  `button text-entry Cancel` closes it. `slash("bandolier activate NAME")` needs
  no window.
- `training row`: a training row counted from 1; ordinary skills and languages
  share the installed trainer list.
- `training_skill id` or `training_skill "name"`: the currently offered ordinary
  skill by its zero-based ID (0..99) or canonical skill name, ignoring ASCII
  case. For example, `click("training_skill", 53)` and
  `click("training_skill", "Tracking")` select the same skill even if row order
  changes after re-login; `click("training_skill", "1H Blunt")` selects skill 0.
  This selects a visible row through its normal interaction and sends no practice
  request. An unavailable skill is refused. Unknown names and out-of-range IDs
  are parse errors. Index-based selection and `training_language` remain available.
- `training_language id`: the currently offered language row by its zero-based
  language ID (0..25). This selects a visible ordinary row; it sends no training
  request. An unavailable row is refused. `report` includes `training_languages`
  as `(id, received_value, cap)`; a missing value remains unknown.
- `train` or `training_done`: the training window's buttons. Use
  `interact(admission, spawn, revision)` with the selected guildmaster's
  current `target_interaction` tuple to open training. P99 spends the local
  practice point and price at the accepted press, so consecutive practices
  and reopening the same guildmaster do not require zoning. A fresh accepted
  offer reopens the window even if Done and the offer arrive between frames.
  Received skill updates replace values without another spend; fresh balances
  and profiles replace local projections. Native eligibility and a positive
  practice balance are still required.
- `tracking row`: a track window row counted from 1, in the server's order.
- `track`: the track window's Track button, which follows the chosen row.
  The Tracking ability opens the window; `done tracking` (the skin's Cancel)
  or `close_box tracking` closes it.
- `buff number` or `song number`: a buff button counted from 1. `right_click`
  uses ordinary beneficial-buff cancellation, including current slot, spell-data
  and admission checks. Unslotted inferred effects never supply a cancel slot.
  P99 uses the two-record request and waits for received membership changes.
- `answer yes` or `answer no`: the confirmation dialog.
- `page next` or `page back`: the reading window's page controls.

## Groups, raids and pets

- `group invite`, `group follow`, `group disband` or `group decline`: a group button.
- `raid invite`, `raid accept`, `raid decline`, `raid disband`, `raid lock`, `raid unlock`, `raid nogroup` or `raid makeleader`: a raid control.
- `raid group number`: a raid group from 1 to 12.
- `group_name row` and `group_bar row` click the name or health bar in
  **Group**. Count the other members from 1 to 5. For example,
  `click("group_bar", 1)` selects the first member. Clicking a member in
  another zone clears the target. Empty rows have no control.
- `player_name` and `player_bar` click your own name or health bar in
  **Player**. For example, `click("player_bar")` targets you. On these
  controls and the Group controls, a right click leaves the target alone
  and either button leaves any item on the cursor.
- `raid_row grouped row`, `raid_row ungrouped row` or `raid_row notes row`: a raid
  row counted from 1 in that list. Show the appropriate page first; this target
  never switches tabs. Notes rows follow the current received roster order.
  `click("raid_row", "notes", 1)` presses the first Notes member through ordinary
  pointer input and requests the normal target action. `right_click` preserves
  row selection without requesting that target action. Hidden, missing or
  out-of-range rows refuse the step; blocked or stale target intent is discarded.
- `pet command`: a supported Pet Info button, using the same words as its `/pet` command.

## World

- `world admission x y` names logical window coordinates for a normal
  scene press and release. The point must be in the 3D viewport and outside
  visible UI. With an eligible cursor item, `click("world", admission, x, y)`
  uses the same ground-drop controller as a physical click. Default mode
  requires a separate ordinary Yes/No answer. The click alone establishes
  no submission or inventory outcome.

These click things in the scene, as a person clicks them where they show. Take the ids from a fresh `report()`: the "Script surroundings" line gives `admission`, the nearest spawns as `spawn_clicks` (admission, id, revision), the ground objects and stations by drop id, and the doors by id.

- `spawn admission id revision`: a spawn. `click` targets it, and offers it the item on the cursor if it is an NPC, as a person's click does. `right_click` uses it without changing the target: loot a corpse, open a merchant or banker, take a boat, or consider. `click_with` holds keys as for any click.
- `object admission drop_id`: an item or world container on the ground. `click` picks it up, or opens the forge, oven or other container.
- `door admission id`: a door or lift. `click` makes the two clicks a person makes, on the same point, to open, close or call it.

The script pointer glides to the thing's middle on screen, and the click acts only where the scene's own pick names that same thing then. A thing behind a wall, behind the camera, off screen, out of drawing range, under a window or covered by another spawn refuses the step, and nothing is sent. A stale admission, a spawn that is gone or has a new revision, or an object or door not in the zone's list refuses it before the pointer moves. These targets take `click`, `right_click` and `click_with` only, not `hover` or `hold_click`. Reach, capability and pace are checked as for a person's click.

## Map controls

- `click("map", "end_find")` clicks End Find on the map. `click("actions", "end_find")` clicks End Find on the Actions window. The named control must be visible while a guide is active.
- `map zoom_in`, `map zoom_out`, `map reset` or `map labels`: a map toolbar button.
- `map add_label`, `map edit_label`, `map move_label`, `map remove_label` or `map save_map`: the map's label buttons (Add Label, Edit Label, Move Label To Me, Remove Label, Save Map).
- `map up`, `map down`, `map left` or `map right`: pan the map.

- `click("map", "toolbar")` opens the map toolbar. The normal button targets include `click("button", "map", "MVW_ToolbarButton")` and `click("button", "map-toolbar", "MTW_SaveMapButton")`.
- `click("map_layer", 2, "hidden")` and `click("map_layer", 2, "visible")` click the switch only if a change is needed. `click("map_layer", 2, "active")` chooses the layer for edits. These controls exist for layers 1 through 3.
- With the toolbar open, `click("map_label", "Layer", "Ten", "Mark")` clicks the anchor of the unique visible label named `Layer Ten Mark`. Use the displayed words, including case. Missing, ambiguous or covered labels stop the script. Labels on higher layers can be selected but remain read-only.
- `map_search names` or `map_search landmark`: focus the name search or the landmark box. Then `press(...)` types into it, as for any box.
- `map_watch clear`, `map_watch track`, `map_watch track_selected` or `map_watch list`: clear the search, track the searched name, track (or stop tracking) the inspected entity's name, or open the watch list.
- `map_pack ID` toggles one listed pack across all its layers. Open the list with `click("map_watch", "list")` first, then use the exact pack ID, for example `click("map_pack", "Atlas-HD.4")`. The same click restores a hidden pack.
- `map_watch remove NAME`: the remove control of the watch row showing NAME. A name of several words is given as several arguments, such as `click("map_watch", "remove", "a", "rare", "guard")`.
- `map_marker admission id revision`: a spawn's marker, which pins it in the inspector. The report's surroundings line lists the tuple for the 64 nearest spawns as `map_markers` (with how many there are), and the map shows every known spawn. A stale admission or revision is refused, as for a click in the world. A marker that isn't drawn can't be clicked.
- `map_inspector clear`: the inspector's Clear.
- `map_target`: the inspector's Target button. It uses the ordinary target capability and range checks, and its refusal is the chat line a person gets.
- `right_click("map_spot", x, y)` walks to the place on the map that shows these EQ coordinates, in whole units, as your own right-click there does. The map must show the place, with no marker or window over it. `right_click("map_marker", admission, id, revision)` walks to that spawn, `click("map_walk", "selected")` to the pinned one and `click("map_walk", "landmark")` to the selected landmark. **Walk From the Map** must be on: with it off, a right-click does nothing and the Walk buttons don't show, as for you.

  The walk becomes the script's own next step. The next statement runs once the script arrives, and a walk that fails stops the script, as `walk_to` does. If the walk can't begin, such as while you sit, chat says why and the script goes on. **Stop Walking** ends the script. Known limit: a script can't click **Stop Walking** itself, because it does nothing else while it walks.
- `map_travel toggle` opens or closes **Travel to...**, `map_search zones` focuses its search box, `click("map_travel", "zone", "freportw")` selects a zone by its short name and `map_travel start` clicks **Walk there**. The zone must be in the list and in view, so search for it first. The list is empty until the installed maps have been read, which begins when it is first opened, so wait before you click a zone. The walk is the script's own next step, as from `map_spot`, for up to three hours. To travel without the map, use [`travel_to`](reference.md), which needs no option.
- `map_landmarks toggle`, `map_landmarks save` or `map_landmarks remove`, and `map_landmarks locate NAME`: the landmark controls and a landmark's row.
- `map_style less`, `map_style more`, `map_style style`, `map_style lock` or `map_style outlines`: the presentation controls.

The map is available on every server and can show known entities without local map files. Map inspection is local, while its explicit Target button uses the ordinary gameplay capability and range checks. Watches and landmarks are saved per character, and presentation beside the window placements, so these clicks change saved settings as a person's do.

Targets are resolved through the normal client UI and session capabilities. No target bypasses a server's unsupported feature or conjures a closed merchant, bag or spellbook into existence.

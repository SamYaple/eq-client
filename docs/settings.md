# Settings

[Documentation index](README.md)

Use `--settings-dir <directory>` or `EQ_CLIENT_SETTINGS_DIR` to choose where this
client stores its own files. By default it uses `eq-client` under the per-user
settings directory. The installation's configuration is read as input; these
preferences are written to the separate settings directory.

On the login screen, **Cache zone textures** below **Build navmeshes** starts
off. Turn it on to reuse prepared textures across restarts. The checkbox shows
disk usage. Entering a supported S3D zone saves its textures. Highlighting a
character alone never saves them. Turning the option off clears saved textures
in the background. If another client is using the cache, some files may remain.

The choice is saved in `zone-textures.txt`. All settings profiles for the same
OS user share up to 4 GiB of textures under `eq-client/zone-textures` in the
local cache folder (`%LOCALAPPDATA%` on Windows, `~/.cache` or
`$XDG_CACHE_HOME` on Linux, `~/Library/Caches` on macOS). The client skips a
save if it would leave less than 1 GiB free. It removes the least recently
used entries first. If the cache is unavailable, the zone loads normally.

`NoSafeDrop` in the options file stores the original Titanium ground-drop
preference per character. Its values are 0 to ask, 1 to drop immediately, and
-1 to refuse drops. Missing values use the installation's `[Options]`
preference or default 0. Invalid saved values safely restore the question.
`/fastdrop on|off|never` changes this same saved option.
The bare command and an unknown word leave the setting unchanged and show
usage through line 0x333f **[I]**. Both behaviors are inferred: the Titanium
read establishes the three mode lines 0x333c, 0x333d and 0x333e only.

Settings such as windows, options, hotbar, key bindings and map watches are kept
per world/character. Shared files seed characters that have no saved settings.
For example, `keys.txt` seeds `keys-<world>-<character>.txt`; file-name components
are sanitized. Saved spell sets live in `spell-sets-v1-<world>-<character>.txt`,
where both names are written as hexadecimal bytes so that two names the sanitizer
would merge keep separate files. `login-servers.txt` holds [login presets](login.md).
These files can contain account/character identifiers and should not be committed.

A settings file that cannot be read is never replaced. That covers a file the
system refuses to open, one that is not UTF-8 text, and one whose first line
names a newer format version than this client knows. The client plays on with
the defaults, says so once in chat, and saves no changes to those settings. It
looks at the file again after a second, then less often up to once a minute, and
loads it once it can. `login-servers.txt` follows the same rule, but is read only
at startup. Lines this client does not understand in the options, key,
window-layout and shown-window files and in `login-servers.txt` stay in the file
when it saves.

A changed setting is saved half a second after the change, together with whatever
else changed in those files by then, and written off the frame thread. A control
being dragged is saved as it goes, at most twice a second. An orderly exit writes
what is still waiting; a crash can lose the last half second.

**Tip of the Day** stays closed on world entry by default. Titanium opens it
when no preference is saved. This client still honors a saved
`show_tip_of_the_day` choice and uses the installation's `[Tips]` setting
`ShowTOTD` when available as a starting value. Use **Reset Tips** in Help to
turn tips back on for your character.

`select-locations-v1/` holds private last-known selection-preview locations,
with how the character looked there (race, gender, face, hair and worn gear),
separated by the exact login protocol, endpoint and account, then world and
character. Names are encoded without punctuation or case collisions. These
records include account identifiers and positions; keep this directory private.
There is no shared-history fallback or import from another settings directory.
Only a connected, living character in a ready matching zone scene updates its
record. Movement writes are coalesced to once a second, with the latest observed
position saved on camp or zoning; an abrupt stop can lose the most recent second.
`last-played.txt` there names the records of the characters last played, one for
each login profile and world, the latest first. The live scene behind the login
screen uses the look and place of the latest, and character selection starts on
the one for its login profile and world.
Malformed, unsupported-version or out-of-bounds records use the curated preview.
Delete this directory to clear the preview history. Old settings without it need
no migration.

Whether a window is showing is kept per character in
`shown.v2-<world>-<character>.txt` (both names as hexadecimal bytes), for the
windows whose `Show` the official client keeps in the character's UI file
(Titanium eqgame.exe 0x5a2660 reads it, 0x5a1cd0 writes it): the player,
target, group, pet, effects and short effects windows, the spell gems and the
hotbar. A character with no such file starts as the installed client's
`UI_<character>_<world>.ini` last left those windows, or else from the
defaults: all showing but Pet Info. The file is first written when the player
shows or closes one of them. The official client's Player, Target, Buffs and
spell gem keys follow a separate `Hide…Win` value in `eqclient.ini`, so a
first press can do nothing after changing characters; here a key always flips
what is on screen.

Window-layout v2 records retain an optional full chat size alongside position
and minimized state. Existing v1 position-only records remain readable and use
the authored size. A size belongs to its effective skin and authored layout;
another layout or a fixed screen uses its own geometry. Returning to the same
layout can reuse the retained preference until another size replaces it.
Invalid sizes are ignored while valid placement fields remain available.
Size changes use the normal per-character file and atomic save path after the
gesture ends; minimized title height is never a preferred full height. Original
client position imports do not invent a size preference.

Keyboard defaults come from the installed client's supported native commands;
startup without a generation falls back to Titanium. Existing key files remain
overrides, including lines with an empty value. Use Options → Keyboard to change
or clear a saved assignment; a default change does not migrate it automatically.
The client reads Titanium's numeric movement and posture overrides from
`[KeyMaps]` in `defaults.ini` and `eqclient.ini`, with `eqclient.ini` taking
precedence. A key file written by Options keeps independent primary and
alternate slots. See [Keyboard](controls.md#keyboard) for the import scope.

Map background opacity, plain/skin style and position lock use
`map-view-<world>-<character>.txt`, seeded from `map-view.txt`. Change them with
the [map's controls](controls.md#map); window coordinates remain in the normal
window-layout file.

## Structured character logs

To keep a second log for tools, create `Logs/eqlog.json` in your EverQuest
directory and restart the client. A file containing just `{"enabled":true}`
turns on ordinary chat, including private tells. This example also records
NPC speech, loot and combat and leaves private tells out of the JSON log.

```json
{
  "enabled": true,
  "tell": false,
  "tell_echo": false,
  "npc": true,
  "loot": true,
  "combat": true
}
```

The [complete settings file](../crates/eq-client-render/src/logs/eqlog.json)
shows all defaults. Each switch is independent. Omit a switch to keep its
default. A missing file or `enabled: false` leaves JSON logging off. Invalid
JSON, unknown keys or non-boolean values disable it with a warning.

| Messages | Switches | Default when enabled |
| --- | --- | --- |
| Chat | `say`, `tell`, `tell_echo` (sent), `group`, `guild`, `raid`, `shout`, `auction`, `ooc`, `emote`, `channels` (named channels) | On |
| Announcements and NPCs | `gm_say`, `broadcast`, `motd`, `guild_motd`, `npc` | Off |
| Fighting | `combat`, `pet_combat`, `nearby_combat`, `deaths` | Off |
| Spells | `casting`, `other_casting`, `healing` | Off |
| Items and progress | `loot`, `trade`, `skills`, `faction`, `rewards`, `rolls` | Off |
| Remaining messages | `system`, `unknown` (unrecognized channels) | Off |

The character's `/log` switch controls both files. The JSON switches leave
the normal text file alone. Each matching chat line appends one UTF-8 JSON
object to `Logs/eqlog_<character>_<server>.jsonl` beside the `.txt` file.
The client applies chat filters first. Messages that never reach chat, such
as a status banner alone, have no record. A line has one category. For
example, turning on `system` won't bring back a disabled loot message.

### Reading the JSON lines

Schema 1 has `type` set to `chat`. Use `category` for the switch that matched,
`channel_name` for the chat channel and `event` for a more specific action
when known. Each row has `character`, `server`, `zone`, `source`, `text`,
a UTC write `timestamp` and a `message_id` in arrival order. Treat
`session_id` as an opaque string when present. Several messages written
together can have the same timestamp.

* Speech can include `sender`, `target`, numeric `channel`, `language` and
  `language_skill`. Named channels have `chat_channel` and `slot`. Item links
  carry their own `item_id` and `text` in `item_links`.
* Formatted server messages keep `string_id` and ordered `arguments`, each
  with its own text and links. For `npc_say`, read `sender` and `speech.text`
  directly, even if the translated sentence puts the speaker last.
* A `loot_item` can have `item_name` without `item_id`. Only a link covering
  the whole item supplies that ID. Use `self_loot` and `looter` to tell who
  looted it.
* A `damage` record can include `attacker`, `target`, `source_id`, `target_id`,
  `damage_kind`, `outcome`, `amount` and `spell_id`. A dodge has no amount.
  A spell description and a numeric damage line can describe the same hit.
  Count damage from one source to avoid counting the hit twice.

Fields that the game didn't supply can be absent or null. Plain text stays
plain text. To list looted items without matching any English words, run
this command on a log with `loot` enabled.

```sh
jq -c 'select(.event == "loot_item") | {character, self_loot, looter, item_id, item_name}' Logs/eqlog_Example_Blue.jsonl
```

## Options layouts

General uses the existing autosplit and presence commands and displays the received state. Allow Auto-Duck controls automatic crouching for low passages. Fast Item Destroy starts off. Enabling it skips the cursor **item** question and keeps the current item and session checks. Coins still require confirmation. Item Dropping uses the same saved choice as `/fastdrop`.

Display offers the mode switch for the current fullscreen state. Each global fade or opacity slider overrides that property once edited, and shows on every open window at once. The fade slider sets the share of a window's own opacity that remains once the pointer has left it, as Titanium draws it (0x5a1070). One difference remains: Titanium multiplies a window in use by its own opacity a second time (0x5a0e50 fades it back to that opacity, and 0x5a1070 multiplies the two), so at 50 percent a window under the pointer draws at about 25 percent. That was read in the program and not yet seen in it. This client draws a window in use at the opacity the slider shows. Other properties still use the individual window's appearance settings. Keyboard → Reload Defaults restores the active generation's default key assignments. Titanium window shortcuts can be reassigned in Keyboard. Titanium's F10 and the existing Alt+Enter both switch between resizable windowed mode and borderless fullscreen.

Mouse → Right-handed Mouse uses Windows' current primary and secondary mouse roles when checked. Clear it to swap those roles inside the client, including which button starts the usual held mouse look. An ongoing mouse gesture keeps its roles through release.

### General and Load UI Skin

With **Use Tell Windows** enabled, the first tell from or to a character opens a conversation. Its Send button addresses that character. Each conversation keeps its own draft, and the Tell tab retains the full history. Incoming tells leave the keyboard in the window where you were typing.

**Allow Context Menus** enables the window menu on a secondary click on a draggable frame or title. Use it to reset that window’s position or minimize and restore windows that support it. **Target Click Shows Help** starts on unless the installation or character settings turn it off. It displays the target description and action hint from the installed string table when you select a character with a primary click.

Clear **Keep Your Layout** in Load UI Skin to return skinned windows to the selected skin’s placements when the skin loads. The equivalent command is `/loadskin name 0`. Leave it checked to retain the current placements.

## Colors

Open Options → Colors. In a Titanium skin, select a chat color and click Change Selected Color, or click its sample directly. TAKP skins can present numbered buttons for the same chat colors. Click the small swatch beside either floating combat text color to edit it. Choose a hue and shade, or enter six hexadecimal digits and press Enter. Click outside the picker or press Escape to dismiss it. Chat colors use full RGB precision. Combat text colors use the same percentage channels as older profiles. Reset Default Colors clears chat overrides and restores both combat text defaults for the current profile.

## Server filters

On Titanium, another visible caster’s spell beginning uses **PC Spells** for players,
**NPC Spells** for NPCs, **Pet Spells** for an NPC with an owner, or **Bard Songs**
for a Bard. **Group only** includes a caster in your current group. The caster can
be visible without being your target. The ordinary line names the caster. A Bard’s
song uses the wording in your installed spell table when present.

Options → Filters lists the original Titanium client's filter rows, in its
order: the chat channels, bad words, players' and creatures' spells, bard
songs, critical hits, spell damage, misses and hits, damage shields, damage
over time, pets, focus effects, heals over time, item speech, strikethrough
and stuns (read in the program, recording checklist 6.494b). Each row's
button steps through that row's choices in the original's order (show and
hide, and for some rows mine only or group only), and a label says the
current one. A row the generation's packet has no word for is hidden, so
Mac-era servers list 16. The row and choice words are this client's own.
`/filter` shows the Options window on this page, as the original's does; it
reads no words and sends nothing.

The rows are kept under the original's `eqclient.ini` `[Options]` keys
(`Channel00` to `Channel09`, `BadWord`, `PCSpells`, `NPCSpells`,
`BardSongs`, `CriticalSpells`, `CriticalMelee`, `SpellDamage`,
`HideDamageShield`, `DotDamage`, `PetAttacks`, `PetMisses`, `FocusEffects`,
`PetSpells`, `HealOverTimeSpells`, `ItemSpeech`, `Strikethrough`, `Stun`,
`SwarmPetDeath`), each the index of its choice, with the original's
defaults: every row shown but bad words, whose filter starts on. An index
outside a row's choices gives the row's default. **Per character, this
client's choice:** the original keeps one set per install in
`eqclient.ini`; this client keeps them in `options-<world>-<character>.txt`,
seeded from `options.txt` like the other options. Swarm pets' deaths have no
row in the original's window either; the file keeps the key and the packet
sends it.

Choosing a character at the character list gives the session that
character's saved rows, so its first zone-in carries them on every server
type. On Titanium servers (EQEmu and P99) a change is sent at once, as the
original sends it again on every change; on Mac-era servers it goes with the
next zone-in, as the page's note says. A character entered automatically at
connect starts from the defaults until its saved rows are sent after it
enters.

**What a hidden row does today:** it asks the server not to send those
lines, so it hides them only where the server honours that row (stock EQEmu
sends some lines, such as creatures' shouts, without checking). On Titanium
the original also hides some kinds itself, and so does this client for the
lines it prints. Within 75 units of a fight’s target (sum of the absolute
X, Y and Z distances), **Others’ hits** and **Others’ misses** control
third-person melee. A miss includes blocks, parries, ripostes, dodges,
invulnerability and rune absorption. Your own pet uses **Pet attacks** and
**Pet misses**. **Missed me** covers attacks that miss you. **Stun** controls
the stun and recovery lines without changing movement or the stun itself.
**Damage shields** hides nearby shield, burning and freezing lines. Drowning,
falling and trap lines remain visible. Critical and damage-over-time reports
retain their separate server filters. Mac-era clients rely on the server’s
filters. The packet's
first word, an ini-only switch, is sent as 0, the original's default.

Scripts read a row with `filter.<kind>` (`show`, `hide`, `mine` or `group`)
and step it with `click("filter", "<kind>")`, by the kind's stable name
(`ooc`, `shouts`, `bard_songs` and the rest).

## Display and audio

Display → Max FPS changes the in-game frame cap in both a resizable window and borderless fullscreen. Windows supplies the display resolution and refresh rate. Options also provides Far Clip Plane and Mouselook Sensitivity.

Display → Gamma adjusts the rendered world image, with 1.00 neutral. Level of Detail reduces distant actors' skeletal update rate. LOD Bias increases the distance at which they retain their normal rate. Sky offers a flat background, a directional daytime gradient, or the gradient with drifting cloud layers. Loading Screen offers Loading Art or a blank cover, both timed to the same zone admission and loading steps.

Display → Spell, Env and Player have separate particle controls. Density changes how many particles an emitter starts. Near Clip hides particles close to the camera, and Opacity changes their transparency. The Spell filter follows the caster, including effects drawn on someone else when the spell lands. The Player filter follows the owner of the emitting model or equipped item. On Titanium, supported installed EQG models can start continuous effects and effects attached to the animation they draw. The latter start after their authored delay and stop starting particles at their deadline. Character settings take precedence over installed particle preferences.

To trace Titanium spell and actor appearances, start the client with
`RUST_LOG=info,eq_spawn_effect=debug`. The `decoded` phase identifies the
application event delivered to the client. `network_gap` reports the network
worker's rejected-record counts for those opcodes. Later phases show whether the
world accepted the event, the renderer found its actor and installed definition,
and the particle mesh became visible. A missing trace line alone cannot establish
what the server sent.

To see where your hit points, mana and endurance come from, start the client
with `RUST_LOG=info,eq_pools=debug`. `Own pools message` is one message from
the server: the numbers as received, and those shown before and after it.
`Own pools changed` is a shown number that changed for another reason, such as
a jump, damage or an item, which `reason` names. `Own pool inputs` lists what the
maxima are worked out from, whenever any of it changes: your class, level,
attributes and what items, spells and alternate advancement add. The lines hold
no names. Off by default.

Display → Advanced uses the installed skin's layout. Actor Clip Plane hides distant actors and their names without unloading them. Shadows enables sun shadows on the scene, and Shadow Clip Plane controls how far the sun's shadow cascades extend. Sky Reflection Size and Sky Reflection Update Interval control the directional texture used by Better Water. The size applies on the next zone admission, as the Advanced dialog indicates. Use Advanced Lighting controls the original-style placed and carried light passes on native interior surfaces, and the zone's light on characters. Rich Lighting has its own controls. The list of the card's features names the graphics card, the graphics library in use (Vulkan or Direct3D 12) and the driver's version.

General → Font lists locally installed families. Select one and press Accept to apply it to client UI text. Choose Client default to restore the installation's usual face.
The frame cap starts from the installed `eqclient.ini` `MaxFPS`, or 60 if absent;
`--max-fps` overrides it, and the character's saved Options choice takes priority.
Zero leaves pacing to vsync. `--camera-distance` sets the initial distance,
25 at a login and 120 in the offline viewer by default. The distance and tilt
you choose in the world stay until you close the client, also when you log in
again;
`--entity-distance` optionally limits model loading in EQ units.

`--ui-skin <name>` selects a skin under the installation's `uifiles`, otherwise
the character's compatible installed skin/settings can be used. Missing or
unsupported controls may use this client's own presentation.

In General, choose **Load UI Skin**, select an installed folder, then press **Load Skin**. Closing the dialog keeps the current skin. The browser applies the selected Keep Your Layout setting.

`/loadskin <name>` switches to another skin under `uifiles` in game, as the
official client's command does, and the windows redraw at once. A trailing `0` restores the skin’s window placements. A trailing `1` keeps your layout. The choice is kept per character in this client's settings folder
(`skin.v2-…txt`), never in the installation's `UI_<character>_<world>.ini`.
It applies each time that character enters the world, unless `--ui-skin`
names another skin for that run. A skin loaded in game wins over `--ui-skin`
until the player camps or plays another character or world.
Skins differ in what they show. The Velious skin's inventory holds the bags
alone: its equipment sits in Hot Button window 1, and it shows no statistics or
hit point and mana numbers anywhere. The default skin's inventory shows all of
them.

Sound enablement starts from the installation's `Sound` option. The Sound Volume
slider starts at 50% on this client's scale. Titanium sound assets are loaded on demand;
Mac-era sound loading is not implemented.

Music and sounds play on the system's default output. If you unplug it, if it
is a monitor that goes to sleep, or if you choose another default, they move to
the new default within a few seconds. With no output at all the client goes on
silently, and is heard again once there is one.

Titanium uses Sound Volume for weapon swings, combat impacts and creature
voices. Weapon models select swing and deflection sounds. The installed
`RaceData.txt` and `SoundAssets.txt` select each body's attack, pain, death
and ambient samples. Sound falls off with distance from the actor. A miss can
have a swing without an impact. Missing samples stay silent. Combat Music
controls music, and Environment Sounds controls the zone's ambient emitters.
An installation's `nosound.txt` also silences combat and creature voices.

Titanium door and lift transitions use the installed sound for that mechanism.
A hinged wooden door has distinct opening and closing sounds. A portcullis or
drawbridge can also sound when it reaches its closed endpoint. These spatial
effects use Sound Volume and fade with distance within 80 world units.

Named Titanium cues can play installed WAV and MP3 files. MP3 lookup uses the
file name in the installation root or its `sounds` folder. Cues play once,
with limits on pending requests, concurrent voices, and playback time. World
resets clear pending cues and stop their playback.

Zone music and ambient sound come from each zone's own files in the
installation: `<zone>_sounds.eff` places the sound emitters and music regions,
`<zone>_sndbnk.eff` names their sounds, and `<zone>.xmi` holds the music.
Emitters follow the original program's reading of these files (item 6.503,
read R49-7 first pass and its engine follow-up):

- A record whose day and night settings match, or a type-2 record, is one
  sound that plays day and night. Any other record is a day sound and a night
  sound, each with its own sound, type, delay and volume.
- A radius below 0 reaches 10,000 units; a radius of 0 is heard nowhere.
- The files place their sounds with x and y the other way round from the
  server's coordinates (`/loc`); the client swaps them (an estimate from a
  local look).
- A delay above 0 repeats the sound after the delay plus 500 and up to the
  record's random extra. A positive volume is an attenuation in millibels:
  2,000 is a tenth of full volume, and above 10,000 is silent. Otherwise a
  type-0 sound plays at a fifth of full volume and any other at full.
- The sound bank's `EMIT` list is numbered from 1 and its `LOOP` list from
  162; carriage returns and spaces are taken out of each name.

Still this client's estimate until a later read: that loudness falls in a
line from the centre to the radius, that delays are in milliseconds, that a
delay of 0 loops, that a bank name without a dot ends in `.wav`, that the
numbers between the two lists (32 to 161) name the installation's numbered
sounds, and that a new track starts at once rather than fading in.

Music plays through a synthesizer on a SoundFont (`.sf2`) that you name with
`--soundfont <file>` or `EQ_CLIENT_SOUNDFONT`, the labelled
departure `music-sound-font`: the instruments are your file's, and how the
original program plays its music is unread. An installation may ship `.sf2` files of its own, but this client's
synthesizer refuses them as they stand, so name another, such as a General
MIDI SoundFont. Without one, or with a file that is missing, unreadable,
refused or larger than 512 MB, music is silent and the log says why once.
A music region plays its zone's sequence by number, counted from 0, as the
original program does. Where regions overlap, the smallest one you stand in
plays; outside every region no zone music plays. Night (hours before 5 AM
and after 6 PM) takes a region's night track where it has one. A change of
track fades the old one over 1.5 seconds, and leaving every region fades it
over the region's own time, at most 20 seconds. A region with a negative
music number plays the corresponding MP3 in the installation's
`mp3index.txt`.

These options are saved for each character, under Options → General where the
skin has the controls. A character with no choice of their own starts from the
installation's `eqclient.ini` when it supplies the key.

- **Music** (`music`, on) enables zone and combat music. `Music=0` in
  `eqclient.ini` starts it off; its scale is unread, so other values leave it
  on.
- **Music Volume** (`music_volume`, 50): the music's own volume, separate
  from Sound Volume.
- **Environment Sounds** (`environment_sounds`, on): plays the zone's ambient
  emitters at the Sound Volume. As in the original client, turning it off
  also silences the zone's music regions. `EnvSounds` in `eqclient.ini` is read as TRUE
  or FALSE, which is this client's estimate; its reader is unread.
- **Sound Realism** (`sound_realism`, 5) sets spatial reverb in 5% steps,
  seeded by `[Options] Realism` in `eqclient.ini` when present. Music and
  interface sounds stay dry.
- **Combat Music** (`combat_music`, on) starts from `CombatMusic` in
  `eqclient.ini`. The `/combatmusic` command turns it on or off. With a Titanium installation, auto-attack
  plays one of the installed combat themes at Music Volume. The legacy MIDI
  fallback uses the configured SoundFont.

A `nosound.txt` in the installation folder turns all sound off, as it does
for the original client; this client takes that to silence music too.

Turning **Sound** off silences the emitters along with every other sound; music
follows its own Music option. The emitters use at most eight voices of their
own, nearest first, so they never take a voice from a spell, combat or
interface sound. A zone change, a camp, a logout or a lost connection stops
all of them.

### Player models (Luclin or classic)

Three lines in the options file choose between the classic player models and the newer ones that came with Luclin. No window in the client sets them yet, so close the client before you edit the file.

| Line | Meaning |
| --- | --- |
| `luclin_models = HUM,HUF` | Draws these players with the Luclin models |
| `classic_models = ELM,ELF` | Draws these players with the classic models |
| `all_luclin_models_off = true` | Draws every race but Vah Shir with the classic models, whatever the other two lines say |

Each code names one race and gender: `HUM` is a human male and `HUF` a human female. A code in both lines is classic, so take it out of `classic_models` when you add it to `luclin_models`.

As in the original client, two races also follow others. Humans are drawn with the Luclin model when the Erudite code of the same gender is on, and Wood Elves when the Dark Elf, Half Elf or High Elf one is.

A model that neither line names is chosen in this order:

1. The matching `UseLuclin…` key in the installation's `eqclient.ini`, such as `UseLuclinHumanMale`. When the client saves the character's options, it writes these choices into the two lines, so `classic_models` can hold codes you never typed.
2. The server, where that key is missing too: Luclin models where it offers Luclin or Planes of Power, classic ones elsewhere. Vah Shir are Luclin on every server.

`all_luclin_models_off` starts from `AllLuclinPcModelsOff` in the same way. A character's own options file is used instead of the shared one. A change shows from the next zone you enter.

A Luclin model is drawn in its base look with the items it holds. Worn armor doesn't show on it yet.

### Direct3D 12 on Windows

The client draws with Vulkan, or with Direct3D 12 where the best graphics card
has no Vulkan driver. For Direct3D 12 a released client unpacks Microsoft's
shader compiler (`dxcompiler.dll`, about 22 MB) into `shader-compiler` in this
client's settings folder. You can delete that folder: the client writes it again
when it needs it. A graphics card without shader model 6 uses the compiler that
comes with Windows, and the world then appears several seconds later. The log
names the compiler in use. Set `WGPU_DX12_COMPILER` to `fxc` to always use the one
from Windows.

## Pet bars

The group window shows a member's pet's health under the member's, and the
player window shows your own pet's. Right-click either window's background or
title bar and choose **Hide pet bars** or **Show pet bars**. Each window has its
own choice, as in the original, kept with the character's options as
`group_pet_bars` and `player_pet_bars`, both on at first.

## Inspect Others

**Inspect Others** (`inspect_others`, on) is the original client's
`InspectOthers` in `eqclient.ini` `[Defaults]` (read R49-16): on when its
value starts with t, T or 1, and on when the key is missing. A character
with no choice of their own starts from it; this client then keeps the
choice per character, where the original keeps one per installation.

`/toggleinspect on` and `/toggleinspect off` set it, and any other word or
none gives the original's two usage lines. Each ends with the original's
line saying where it stands. Nothing is sent, on any server.

It decides only whether your own right-click on a player inspects them
(checklist 6.644, on Titanium; see [Controls](controls.md)). It does not
stop others inspecting you: the original answers their inspections
whatever it says, and so does this client.

Inspect yourself to edit the message at the top of your equipment report.
Closing the report saves the message for that character and server. An empty
message clears it. The first inspection uses the character's installed
`[InspectText] Text` when available. Subsequent edits live in this client's
settings directory. Another player's report is read-only.

## Attack On Assist

Titanium installations keep `attack_on_assist` in the character's options file.
When it is on, the server's assist answer that sets the target also starts auto
attack, through the attack key's own refusals and line. `/assist on` and
`/assist off` set it and say its state, so a social or a script sets it as a
player does. It starts off: the program's own default is unread (checklist
6.490), and the installation's `[Defaults]` `AttackOnAssist` seeds it where
present. The Mac-era client has no such option.

## Quality of life

Options → QoL stores these choices per character. Availability can depend on the
session; a setting does not manufacture an unoffered server capability.
With no character or shared options file, **Interface scale** starts at
100% in smaller windows. Larger windows start at the highest 5% step up to
200% that leaves at least 1280 by 960 logical pixels after desktop scaling.
For a 2560 by 1440 window this gives 150% on a 100% desktop, 120% on a
125% desktop and 100% on a 150% desktop. Resizing the window leaves the
current scale alone. A saved value always wins.

The **Interface scale** slider appears with the ordinary settings. A drag on it
shows the size it chooses, and the windows take that size when you let go.
Right-click the slider to return to 100%, or type `/uiscale 150` (any 5% step
from 50 to 200) or `/uiscale` alone for 100% when the slider is hard to reach.
When you resize the game or change scale, untouched windows use the skin's
defaults for the new size, just as if you had opened them there. This also
applies when a character loads a different scale. They make room for each
other as they do at a login, and not for a window you opened for a while,
such as **Options** or a bag. **Options** keeps its position while you adjust
the scale. Saved positions and positions you set
by dragging or scripting stay yours. If a window has to move to fit, it
returns to its chosen position when there is room again.

| Setting | File key | Default | Effect |
| --- | --- | --- | --- |
| Interface scale | `ui_scale` | 100–200% by window size | Scales the interface from 50% to 200% in 5 percentage point steps |
| Skip Food With Modifiers | `skip_modified_food` | On | Leaves stat-bearing food/drink for manual consumption |
| Draw Windows the Skin Hides | `hidden_windows` | Off | Supplies a default layout for windows the skin sizes to nothing |
| Ask Before Deleting Spells | `ask_before_deleting_spells` | On | Confirms deletion where the server offers it |
| Show Times in Chat | `chat_times` | Off | Shows local arrival times for messages |
| Tracked Compass Markers | `tracked_compass` | On | Marks known tracked bearings on the compass; edge chevrons show a turn beyond the strip, and a downward chevron means directly behind |
| Show FPS | `show_fps` | Off | Shows frame rate, mean/worst frame time and hitch count |
| Flash on Tells | `flash_on_tells` | On | Requests attention for a tell while the client is in the background |
| Corpses Lie Along the Ground | `corpses_along_ground` | On | Tilts bodies to the floor slope |
| Long Chase Camera | `long_chase_camera` | On | Extends chase zoom beyond the classic 200-unit limit, up to 20,000 |
| Free Camera | `free_camera` | On | Lets a user-assigned Toggle Free Camera key detach the camera and fly it; off, the key does nothing |
| See the World Clearly | `clear_view` | Off | Lights outdoor night as noon, brightens supported Titanium interiors and the characters in them, and hides distance fog, rain and snow |
| Rich Lighting | `rich_lighting` | On | Experimental: lights every zone per pixel, with flickering lamps and torches, highlights and a soft glow; outdoors the lamps show at night. Departs from the original look |
| Torch Shadows | `torch_shadows` | Off | With Rich Lighting, your own light casts shadows all around you. Six shadow views a frame: the largest part of Rich Lighting's cost at night |
| Better Water | `better_water` | On | Draws water and lava with flowing motion, sky reflections, sun glints, depth tint, shoreline foam and an underwater haze; the original client's flat water, and its fog under water, when off |
| Live Login Scene | `live_login_scene` | On | Shows the character you last played chasing down a creature behind the login and server screens; with none played yet, a stranger does. Off, the original client's still picture stays there. The picture opens first either way, and stays when a file is missing or the computer can't draw the scene at 30 frames a second. The last played character's setting decides, as nobody is logged in there |
| Revamped Zones | `revamped_zones` | Off | When the game folder has two versions of a zone, such as Lavastorm, the client loads the one that matches the server's list of zone exits. This option picks the newer version where that list does not settle it. To keep the classic version everywhere, move the zone's `.eqg` file out of the game folder. It takes effect the next time you enter a zone. The original client always prefers the newer version |
| Loot Corpses Automatically | `auto_loot` | Off | Opens newly slain NPC corpses naming the player as killer within 20 units, then uses reply-driven Loot All; leaves NO DROP items for manual looting. While your cursor holds an item it waits and says so in chat |
| Floating Combat Text | `floating_combat_text` | On | Draws received positive damage above known targets, in addition to chat |
| Read the Spellbook Standing | `read_while_standing` | Off | Reads the spellbook without automatic sitting |
| Show Invisible Entities | `show_invisible` | Off | Draws known invisible spawns with parenthesized names; targeting rules remain unchanged |
| Answer List Presence Polls | `answer_list_polls` | Off | Answers supported P99 presence polls after a local delay; does not join a list or answer numeric challenges |
| Duel Answer Card | `duel_answer_card` | On | Asks Yes or No when another player challenges you to a duel; Yes accepts as `/duel` does and No sends nothing. The original client has no card and takes only `/duel`; turn it off to play that way |
| Use Picks Nearest | `use_picks_nearest` | Off | Lets the Use key use the nearest door, item on the ground or world container within reach, wherever you face, as this client used to. The original client uses only what lies at the centre of the view: the first character there, else a door (read R49-19) |
| Use Items While Singing | `use_items_while_singing` | Off | Lets a Bard use an item's click effect while singing. One click stops the song, uses the item and starts the same song again; the song is silent meanwhile. The original client asks you to stop singing first. |

For testing, launch with `--force-qol show_fps` to keep Show FPS on over saved
choices. The persisted option key is `show_fps`. `EQ_FPS` and `EQ_FRAME_LOG`
remain presence-based overrides: even an empty value or `0` forces the meter
on, as before. Only `EQ_FRAME_LOG` enables the meter's diagnostic logging.

To diagnose long frames, set `EQ_FRAME_TRACE` to an existing private
directory before starting the viewer. The trace keeps the last 180 completed
frames. It saves a new `frames-*.json` there when a frame takes at least
50 ms. Set `EQ_FRAME_TRACE_MS` to another whole number of milliseconds,
or 0 for manual saves only. Automatic saves are at least 15 seconds apart,
with up to eight attempts per run. To request up to four additional saves,
create `save-1.flag` in that directory, then `save-2.flag` and so on.
The viewer checks for each file about four times a second and leaves it
in place. Start with an empty directory to avoid replaying old requests.
Wait for the file to finish writing before exiting. Keep captures private.

Each row covers elapsed wall time between consecutive starts of Bevy's
`First` schedule. The eight windows measure the ordered Update stages, including
scheduling delays and concurrent work. `outside_stages_us` includes other work,
trace overhead and waits between frames. The limiter and optional
`EQ_FRAME_LOG` windows in `Last` can overlap within that remainder. Do not add
them to the total. GPU time and background writer cost are unknown. A null
value marks an unavailable measurement. The trace contains frame numbers and
timings, with no chat, credentials or packet contents.

The `background_sound` fields total sound jobs completed since the previous
frame boundary. They separate time waiting for the sound bank, reading a
loose or archived cue and starting its decoder. Missing cues count as reads
only. Parallel jobs can span several frames and their sum can exceed frame
time. These measurements exclude playback, queuing and the initial bank scan.

To look for leaks in a long session, set `EQ_COUNTERS` to a new file in an
existing directory before starting the viewer. The viewer appends one JSON
line a minute, or every `EQ_COUNTERS_SECONDS` whole seconds from 1 to 3600, and
stops when the file reaches 256 MiB. Each line holds
the time, the zone and the frame times since the line before. It counts the
entities of the main and render worlds by component, the assets in each
collection and the GPU objects the viewer still holds, and gives the GPU
memory allocated and reserved. `by_kind` splits the allocated memory by what
it holds, such as zone, character and item textures, with the 16 largest kinds
named and the rest added together. A null value marks an unavailable count.
Metal and OpenGL report no GPU memory, and some graphics built into the
processor report almost none under Direct3D 12, because their textures lie
outside what is counted.
Compare lines from equal situations, such as the same place in the same zone
after equal loading, since a first visit fills caches. Process memory and
handles are not included: sample them from outside and join the rows by
`unix_ms`. Counting walks every entity type once per line and shows in that
frame's time; `sample_ms` says how long it took. The file contains no chat, names of characters or packet
contents.

These choices take effect in the current session. Controls are unavailable where
their required session feature is absent. Walk While Winded, Move While
Feigned, Stay Sitting When Hit, Memorize Without Sitting, Walk From the
Map, Efficient Pathing, Run a Little Faster, Fly, Jesus Mode and Ignore Roots depart from the official client's behaviour, so they are offered only where the server type lists gameplay
departures; where it does not, they are greyed out and the session keeps the
official client's movement and memorization whatever the saved settings say.
Every checked server type lists them while they are under test (2026-11-06). Automatic looting requires supported
item results; receipt-only echoes cannot advance it. It attempts each observed
death once, retains corpse identity, and stops on refusal. Turning it off stops
further automatic requests while leaving the ordinary loot window available.

The **Dangerous** section sits below the ordinary settings and includes the
**Run a Little Faster** slider. Scroll down in the QoL page if needed.

| Setting | File key | Default | Effect |
| --- | --- | --- | --- |
| Walk While Winded | `walk_while_winded` | Off | Allows horizontal movement while stunned; other stun restrictions remain |
| Move While Feigned | `move_while_feigned` | Off | Feign Death without lying down: the press sends only the feign, and a Feign Death spell landing on you sends nothing, so you stay standing, other players see you standing, and you move normally while the server keeps the feign. Your next stand ends it, as a duck or a sit does, and so does your first step if you pressed it sitting. A jump keeps it: it sends no duck or stand of its own. The original client lies you down |
| Act While Casting | `act_while_casting` | Off | Allow supported manual book, bag, drop, loot and Raid-target actions during an acknowledged cast. Pending requests, Bard song rules, item/gem casts, strikes and ranged actions keep their independent holds. Hotbuttons and socials remain usable with either setting; each command still checks its own eligibility. |
| Stay Sitting When Hit | `stay_sitting_when_hit` | Off | Stay seated or kneeling to loot when hit; off stands you up as the original client does. A lying player is never stood |
| Keep Camping When Hit | `keep_camping_when_hit` | Off | Stay seated through an ordinary hit during a normal camp countdown, including `/camp desktop`. Movement, standing, stun or death can still interrupt the countdown. Stay Sitting When Hit applies as usual outside camp. |
| Walk Through Objects and Doors | `walk_through_objects` | Off | Walk through placed models (including trees, rocks and structures) and closed doors without opening them. Placed models also cease to support your feet. Zone terrain, lifts and ships retain collision. Changes apply to player movement immediately. |
| Walk From the Map | `walk_from_map` | Off | Pick a place on the map and your character walks there: around walls, through doors, and by lifts and teleporter pads. **Travel to...** on the map does the same to another zone. See [Walking from the map](controls.md#walking-from-the-map). Any movement key ends the walk; the right mouse button only looks around. Nothing fights, casts or avoids enemies for you. The original client has nothing like it |
| Efficient Pathing | `efficient_pathing` | Off | A walk your character takes by itself, from the map or a script's `walk_to`, turns to each new direction at once and runs round corners without stopping. Off, it turns at the pace of the turn keys, and stops where it has to turn far. Both take the same way. It still waits at doors and lifts. Any movement key ends the walk; the right mouse button only looks around. Following and scripted fights are not changed. Other players see the sudden turns |
| Stay in Melee Range | `melee_positioning` | Off | Approach and face the current valid auto-attack target, then circle it with bound strafe/turn actions. RMB independently rotates the camera while locked. Forward/back, two-button forward and autorun release follow; explicit attack-on, a new target choice or toggling this option rearms it. Jump suspends through landing. Uses ordinary current movement grants and stops at obstacles, zone lines and carriers; never chooses a target or enables attack. The server decides every swing |
| Memorize Without Sitting | `memorize_while_standing` | Off | Memorizes without automatic sitting or the client preparation pause; scribing keeps its normal rules |
| Ignore Environmental Damage | `ignore_environmental_damage` | Off | Withhold reports of falls, drowning, lava heat and Velious cold. The air counter keeps running and server damage still applies |
| Gills for Days | `gills_for_days` | Off | Disables the local air calculation and hides Air Remaining on Titanium sessions that offer gameplay departures |
| Fly | `fly` | Off | Use Fly only while levitating. Otherwise, other players see you fall and snap back. Bounded flight through Jump and Duck. Collides with solid geometry and passes through mapped water and lava. Turning it off restores gravity. |
| Jesus Mode | `jesus_mode` | Off | Stand and move on mapped water or lava reached from above, using ordinary ground speed and collision |
| Ignore Roots | `ignore_roots` | Off | Keep moving while rooted, at the speed your other effects give you: the movement inputs leave the root out, a snare still slows you and Run a Little Faster's cap still holds, and you can jump and keep following. The server still roots you and may notice |
| Exit at Once | `exit_at_once` | Off | Requests logout without automatic sitting or camp preparation; waits for the server outcome |
| Zone Anywhere | `zone_anywhere` | Off | Crosses any zone line whatever level the zone asks for. That the official client turns players away below a zone's level is inferred; this client blocks no crossing today, so the setting changes nothing yet |
| Run a Little Faster | `run_boost` | 1.00x | Slider from 1.00x to 1.40x in 0.01x steps. Scales calibrated forward running and the forward component of diagonals |

Stay in Melee Range keeps its existing off-by-default setting and saved value.
Previously enabled users now also get target-relative strafe/turn orbit and an
independent RMB camera once locked. Remapped native keys and explicitly held
script keys use the same controller. Opposing lateral directions cancel.
Forward/back (including an actual two-button forward gesture) and autorun
deliberately release the lock. Letting go does not pull you back: request
`/attack on` again, make a new target choice, or turn the option off/on to rearm.
Rearming does not turn attack on by itself. Jump temporarily suspends through
supported landing; typing, questions, casting, stun and other steering owners
also suspend. Background pursuit continues with physical holds cleared on
focus loss. An idle script-control connection does not own movement, while
paused scripts and scripts without explicitly held orbit keys retain priority.

Target death/loss, changed incarnation, invalid authority and distance beyond 200
horizontal units invalidate the controller; admission loss clears it. Received target
repetitions do not rearm it. A fresh local target choice waits for its actual
confirmation before approaching. No active lock persists across zoning or
launches. A stationary target retains an inward radius without generated backoff;
a moving target can require ordinary radial recovery instead of a lateral step.
Assisted steps stop before mapped zone-line triggers and loaded carrier
floors; manual crossing and boarding remain available. This guard cannot
identify absent region metadata or unloaded carrier geometry.

For stalled starts, opt in to `RUST_LOG=eq_client_render::motion::melee=trace`.
This trace is off at ordinary log levels. It records the input owner, target,
context, collision or timing gate holding the approach, and the selected speed
and sample interval for a proposal. An input-entry sequence and monotonic gap
are recorded before movement gates, even when the option or attack is off;
this distinguishes an unscheduled input frame from an explicitly held step.
Compare displacement with the request's
sample interval; the gaps between local worker results can vary with delivery
latency and do not measure the movement budget or server acknowledgment.

The run speed slider saves the multiplier in hundredths, such as
`run_boost = 120` for 1.20x. A saved checkbox value of `true` loads as 1.10x,
and `false` loads as 1.00x. Move the slider to 1.00x to restore ordinary speed.

Movement waits while the session worker applies a change to movement
permissions. While a speed-only change settles, the client uses the lowest
applicable speed.

Gameplay departures are explicit client policies, taken only where the server
type offers them. They do not establish server acceptance, permission, or
absence of detection. Movement identity, freshness,
known-speed and finite-coordinate checks remain in effect.

Display → Spell contains Show Spell Effects. Skins without a Spell page offer it under QoL. It starts from
`eqclient.ini` (`ShowSpellEffects`, with `SpellParticleDensity` as a fallback)
and is kept per character. It controls particle drawing, leaving spell sounds,
chat and server outcomes unchanged. See the World Clearly controls weather
visibility separately. The client retains the server's report while particles
are hidden, so turning the setting off shows the current weather.

On Titanium, Air Remaining shows while a resolved head probe is submerged and
the client knows the inputs to count air. The next one-second breath check
refills the reserve if the character has surfaced or can breathe underwater.
In thegrey, whose air can't be breathed, Air Remaining counts even with the
head out of water unless the character breathes water. With **Gills for
Days** enabled, the client skips the air calculation. Turning
it off starts with a fresh reserve. Because skipping the counter withholds the
drowning reports every Titanium session takes, the setting needs the session's
gameplay departures like Fly and Jesus Mode. Titanium `eqgame.exe` checks
breath at 0x4bdb3c, heat at 0x41d4ba and the head region at 0x489b0a.
Unsupported geometry and unresolved character inputs withhold the
applicable calculation.

On Project 1999 and on both public and local Titanium EQEmu servers, the
client can report drowning, lava heat and cold in Velious water when it has
the required local inputs. Heat and cold share a check at the body's origin,
independent of the air counter.
**Ignore Environmental Damage** withholds supported reports, including falls,
and is off by default. Turning it on departs from the original client's
reporting. Server health and combat updates remain authoritative. The amounts,
their timing and the chat lines after each report follow the Titanium
program (reads R49-3 and R49-3b). Project 1999's handling of the liquid
reports and their damage records is not yet checked live. With the setting
on, nothing is reported and no line prints for the player's own reports; a
record the server sends, such as a trap's, still prints its line.

The two spellbook choices are independent. Enable both to read and memorize
through the book UI while remaining standing.

Long Chase Camera extends the orbit distance and compensates the far plane
beyond 200 units so distant camera placement still shows the scene around the
character. Disabling it restores the 200-unit limit. Top-down projection has
its own range.

Mouse look always turns the chase camera around the character's eyes at its
zoom distance, up to 89 degrees above or below level, so mouse look can look
straight down from overhead or straight up from beside the feet. The floor and
walls still pull the camera in. First person also looks straight up or down.
Report commands always send nonblank text through the normal command path;
bare or whitespace-only `/bugreport` and `/feedback` open their report windows.
Neither behavior has a quality-of-life switch.

Always-on improvements:

| Name | Effect |
| --- | --- |
| Maps on Every Server | Shows local geometry and known entities, including on P99 and Quarm |
| Cap Frames at 60 | Supplies a frame-cap default; explicit settings can override it |
| Grey Out What Is Unavailable | Explains disabled controls |
| Count Down Camping | Displays the camp preparation countdown |
| Say Each Refusal Once | Suppresses repeated identical refusals for three seconds |
| Keep Hotbar Items to Their Item | Prevents activating a replacement item in an old slot |
| Show Buff Time Left | Displays estimated remaining duration |
| Show Weapon Ratio | Displays damage divided by delay |
| Open Windows Apart | Windows you have not moved avoid overlap in the initial layout; the merchant, bank, give, trade and loot windows open beside the inventory, which the original lets them cover |

The legacy `map_where_off` key is accepted for file compatibility but cannot
turn maps off.

`--auto-eat-anything` changes the launch default for modified food/drink;
the character's saved QoL choice wins. `--hide-own-helm` similarly supplies a
launch default before the character's display choice. These local appearance
choices and any server-supported helm notification are separate concerns.

Definitions, keys and defaults live in
[`eq-client-core::qol`](../crates/eq-client-core/src/qol.rs); key bindings are
described in [Controls](controls.md#keyboard).

### Social options

- **Receive Guild Invites** controls new offers to join another guild. When off,
  the client answers those offers with a decline. Rank changes in your current
  guild use the normal rank rules.
  Known server fault: EQEmu (seen on our local server) joins you to the guild
  even when you answer No or let the question run out. The original client sends
  the same answer, and this option when off sends it too. `/guildremove` with
  your own name leaves again.
- **Join General Channels** starts on unless the installation or character settings turn it off. It uses the installed Titanium `AutoChannels.txt`
  rules for automatic help, class and regional channels. The client evaluates
  the rules from your received level, class and zone, and asks the connected
  chat server to join or leave eligible channels. The chat server reports actual
  membership. Your saved `/autojoin` list works independently.
- **Player Trade** chooses who can open a trade with you. Pick Everyone,
  Party members only, or No one. Party members only uses the received group
  roster. The option applies to incoming player requests. Outgoing trades and
  NPC hand-ins follow their usual rules. When a launch enters a configured
  character automatically, the client's saved policy loads as soon as the
  server reports the world's short name.
- **Auto Consent Group, Raid and Guild** are offered on Titanium sessions
  using EQEmu or P99. Each checkbox needs its known preference from the received
  character profile. Missing values keep the checkbox unavailable. An explicit change
  requests the corresponding server preference and shows the last submitted
  choice on this visit. The next profile reports the server's value. P99 attended
  verification remains pending. Consent requires an explicit choice.
- **Fast AA Purchase** skips the question when you select an offered rank in
  Alternate Advancement, under Character in the EQ menu. This requires a Titanium session with
  rank training enabled. The worker still checks the current rank, points,
  level and class. Explicit scripted training keeps its existing behavior.
  V or the EQ menu opens the Titanium AA window when the current character
  profile includes Luclin or the received own-player GM flag is set. Opening
  the window does not enable training, activation or Set Split without their
  separate session permissions.
- **Fast Advanced Merchant Purchase** skips the question when you select a
  server-listed item from a Titanium EQEmu adventure merchant. Right-click or
  interact with a nearby adventure merchant to request its offers. The client
  sends the current item and point price after checking the reported total and
  required theme balance. The server gives the item and changes the points
  through their ordinary updates.
- **Fast Leadership Purchase** skips the question when you select the next rank
  in Leadership, under Character in the EQ menu, on Titanium with EQEmu. Group and raid points
  are separate. The displayed rank and balance update from the server's reply.

All three Fast Purchase options start off and are saved per character.

In **Leadership**, select the group or raid row for **Health of Target's Target**.
When the ability is available, **Toggle Target's Target** opens a health bar
without spending points or changing your target. The group needs at least
three members or the raid at least eighteen, including you. Use the same
button to close the window. The bar stays empty when the server has no
target to show.

The **Extra bag slots** swatch on the Colors tab sets the background of the places past a bag's reported size. They default to red. On P99 and EQEmu these places still take items, as they do with the original client and a skin that names bag slots directly; TAKP and Quarm refuse them. Auto-inventory never picks them. Moving or trading a bag keeps what these places hold, as the original client does. P99 keeps them; EQEmu deletes them when it next saves the bag, so empty them first there.

Old saved `stand_when_hit` and `take_environmental_damage` values are inverted
when read, preserving the chosen behavior. Missing values use the new OFF
defaults. Saved files use the new keys; a valid new key wins over an old key
regardless of their order in a file. Every Dangerous option defaults OFF.
A character with no options file takes over the shared `options.txt`, except the
Dangerous options and the run speed: each character chooses those for itself.

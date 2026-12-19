# Support and validation

[Documentation index](docs/README.md) · [Gameplay guide](docs/gameplay.md)

Three separate questions determine support:

1. **Implemented:** a codec, reducer or UI path exists.
2. **Offered:** the session advertises a capability under its server policy.
3. **Verified:** a named scenario passed against a specified server and revision.

An offered capability is a policy decision, not proof that all its scenarios
have been tested live. Some provisions are source-derived and still need live
checks. Shared Titanium/EQMac layouts do not imply identical P99/EQEmu or
Quarm/TAKP behavior. Frontends use runtime capabilities, not server-name flags.

## Server policy snapshot

The following summarizes the networking dependency selected by
[Cargo.toml](Cargo.toml) and resolved in [Cargo.lock](Cargo.lock). Its
`crates/eq-network/src/client/session/servers.rs` policy and tests are the source
for this table. The [networking source](https://github.com/eq-p99-tools/eq-network)
and documentation links below may advance; select the lockfile's revision when
checking this application's behavior. **Yes means provided by that policy**,
not a live certification, and individual operations still validate their
prerequisites.

The networking library handles EqMac level-rise updates. Character
level continues to govern AA and other eligibility checks; an own-spawn level
appearance changes only the displayed level. Inventory level labels, local
`/who` and the map's own-player details use that displayed value. Lifecycle
reports name both values. See [EqMac levels](docs/eqmac-levels.md) for the consumer
mapping and profile-reset behavior. The level path has offline synthetic
regressions. Live level-up coverage is tracked separately.

| Area | P99 | EQEmu | Quarm | TAKP |
| --- | --- | --- | --- | --- |
| Protocol / installation | Titanium | Titanium | EQMac / TAKP | EQMac / TAKP |
| Login, character selection, world state and chat | Yes | Yes | Yes | Yes |
| Character appearance preview at selection | Yes | Yes | Yes | Yes |
| Luclin player models in the world (checklist 6.554) | The viewer's eqclient.ini keys; a missing key follows the server's expansion mask (classic on P99); base look | Same | Same, the Mac mask's bits inferred | Same, the Mac mask's bits inferred |
| Movement and falling | Yes | Yes | Yes | Yes |
| Drowning, lava heat and Velious cold reports | Yes, with resolved inputs | Yes, with resolved inputs | No | No |
| Jumping | Yes | Yes | Yes | Yes |
| Sitting, standing and ducking | Yes | Yes | Yes | Yes |
| Casting and basic spellbook | Yes | Yes | Yes | Yes |
| Beneficial-buff cancellation | Source-backed, public verification pending | Yes | No | No |
| Move / delete book entries | Yes / No | Yes / Yes | No / No | No / No |
| Read the spellbook standing | Local preference, every server | Local preference, every server | Local preference, every server | Local preference, every server |
| Memorize without sitting | Yes (opt-in) | Yes (opt-in) | Yes (opt-in) | Yes (opt-in) |
| Run speed multiplier, flight and movement while stunned | Yes (opt-in) | Yes (opt-in) | Yes (opt-in) | Yes (opt-in) |
| Item/coin moves and personal banking | Yes | Yes | Yes | Yes |
| Cursor-item destruction (Titanium inventory policy) | Yes | Yes | No | No |
| Cursor ground drop (Titanium inventory policy) | Offered (attended validation pending) | Local-only pending live validation | No | No |
| Merchants | Yes | Yes | Yes | Yes |
| Merchant quantity picker | Yes | Yes | No | No |
| Exchanges/giving | Yes | Yes | No | Yes |
| Supported abilities | Yes | Yes | Yes | Yes |
| Targeting | Yes | Yes | Yes | Yes |
| Combat and considering | Yes | Yes | Yes | Yes |
| Corpse looting | Yes | Yes | Yes (manual) | No |
| Door interaction | Yes | Yes | Yes (ordinary) | Yes (ordinary) |
| Ground-item state and pickup | Yes | Yes | Yes | Yes |
| Camping and zone transfers | Yes | Yes | Yes | Yes |
| Groups | Yes | Yes | No | Yes |
| Coin splitting and banker change | Yes | Yes | No | No |
| Friends-online lookup and guild requests | Yes | Yes | No | No |
| Ordinary assist, dice and emotes | Source-backed, public verification pending | Yes | No | No |
| AFK, anonymity and roleplay | Source-backed, public verification pending | Yes | No | Anonymity and roleplay |
| Raids | Offered, attended validation pending | Yes | No | No |
| Skill training | Source-backed, public verification pending | Yes | No | No |
| Read inventory books and notes | Yes | Yes | Yes | Yes |
| Tradeskills | Carried combines and ordinary forge candidates. Live forge validation pending. | Yes | No | No |
| Answer list presence polls | Yes (opt-in) | No | No | No |
| Pets and corpse commands | Yes | Yes | No | No |
| Server dialogs and player inspection | Source-backed, public verification pending | Yes | No | No |
| Resurrection / translocate answers | Source-backed, public verification pending | Yes / Yes | No / No | No / Yes |
| Character creation UI and script | Yes | Yes | Yes | Yes |

The P99 policy offers the existing Titanium paths in the networking
[checklist of 21 features](https://github.com/eq-p99-tools/eq-network/blob/main/docs/p99-feature-offers.md).
Attended checks remain pending. Offering a feature does not
send a request or establish a server outcome. Chat channels still need an
actual world offer and connected link. Auto-consent changes require an explicit
choice and a known received preference in this client.

Bazaar/trader browsing, bandolier/belt actions, task journal, titles, AA purchases
and Sacrifice remain excluded on P99. Spellbook deletion retains its observed
refusal. Moving entries remains available. Bind Wound can target
yourself or a nearby player. The bandages still come from your inventory.
Support for Hold, Feign, NoCast and Focus pet orders remains outside this
update. These limits do not establish server refusals.

Quarm additionally offers ground movement, jumps, falls, posture, camping and
zone transfers through the shared EQMac path, plus target selection/clearing.
It also offers casting, basic spellbook actions, the supported EQMac abilities,
and guarded item/coin moves. Normal attack toggles and considering are now offered;
local submission/refusal is not an authoritative combat outcome. The Quarm
policy offers merchants and meals. Exchanges remain unavailable. Valid item moves
send immediately in order, without a pending-move hold or pacing timer;
predictions retain their uncertainty until server evidence resolves it.
Contradictory updates require a complete
snapshot. Coin transfers remain a local ledger until server updates replace it.
These confirmation limits also govern movement readiness.
Posture controls use `Capability::Posture`, independently of `Moving`. The newly
enabled combat, loot and ground-item paths are source-derived and tested with
synthetic fixtures; their live validation is tracked separately. Swimming, boats
and client-reported bleed-out remain Quarm gaps. P99 still does not offer deletion
of spellbook entries.

The merchant quantity picker is available with the Titanium installation. The
Mac-era merchant controls buy one unit or sell the selected stack directly.
The movement and memorization options are offered on all current server
policies for testing and start off. Reading the spellbook standing is a
separate preference. The P99 list reply is off by default and applies to
supported presence polls without joining a list.

Quarm offers individual corpse-item requests; TAKP looting remains unavailable.
An EQMac receipt retires only the corpse-view row and matching manual pending
request. Ordinary inventory/coin updates alone establish holdings, including
delivery after the loot window closes. Automatic EQMac loot-all is unsupported;
Titanium retains its existing automatic path. See
[EQMac loot receipts](docs/eqmac-loot-receipts.md).

Both EQMac policies offer ground-item state and guarded pickup. An object removal
or an unrelated inventory change does not establish delivery. Quarm and TAKP
offer ordinary door use with an empty cursor, within the generation's reach and
with a settled hinge; specialized, static and unknown mechanisms stay visible
without use, and sending a click does not open the door.

On EQEmu and P99, doors move and return by the Titanium program's own rules:
lifts and sinking floors step by their type's travel and speed, slides go
their type's distance, and each door returns after its type's delay counted
from its arrival. A door is a floor or a wall only where the program says, so
a hinged door holds no one up. A rider standing on a rising lift is carried,
even stunned, and the movement guard allows that rise only for the floor-solid
lift the client names, within its reach, by what it rose. At a lift whose rest
floor lies inside zone geometry, the rider is carried up and rests on the
lift's floor under the deck until their first step, when the ordinary floor
sweep stands them on the deck; the lift does not carry them down from there,
and a rider at its origin rides into the zone's own column. What the program
does at the top and how its rider goes down are unread (checklist 6.440).
A Titanium door clicked with the mouse is reached from the point clicked on
it as drawn, within the player's size and 20 in 3-D, as the program measures
(read R16b, R16e; checklist 6.530); out of reach, the session says the
program's line 1462. The Use key and scripts still reach a door at its
origin, within 20, which is stricter, since the Use key's own ray is unread
(R49-19). Zone-in states 2 and 3, the rider radius, a changed door field and
walking out of a door that moved into the player stay labelled (checklist
6.423-6.426, 6.428, 6.439); Quarm and TAKP keep their own doors as before.

Titanium carrier support stands on an available installed actor's authored
solid geometry and carries the rider with its shared received-report pose.
The exact race/gender actor registration is read at `eqgame.exe` 0x48c8af;
no missing actor gets a guessed deck. Models load from zone and global character
archives, including explicit installed zone imports. Model collision and rest
poses are inferred (6.467), as are the fixed-step between-report path (6.468),
600-unit rider reach and bounded frontend pose history (6.469), and zero own
velocity/yaw/animation on a still rider's ordinary tick (6.470). Unit scenarios
cover attachment, carry, turning, walking off and identity cleanup. A prior local EQEmu run observed support on a launch canopy,
translation/yaw carry and short relative movement. That observation does not
verify ordinary deck boarding, dock walk-off or this successor's collision
refactor. Missing actor models retain the ordinary visible/nameplate/target
representation under existing visibility/range rules, without an invented
floor; actor placements share authored geometry and its BVH. Pitch and boat zoning remain unsupported. P99 boarding,
ride, turn and walk-off still require attended validation.

On EQEmu and P99, the class tools are the Titanium program's: Fishing's
checks and cast line, Pick Pockets and Begging with their answers, the trap
skills at a treasure, and Tracking with its window, which the skin draws
where it has one. The track list keeps the server's order and colours each
name by the track window's rule; Cancel stops tracking as `/stoptracking`
does. Each Actions window ability button holds what the player chooses
from the skills picker, as the program has it (reads R17 and R17b); until
the first choice they use the installed client's saved choices where present,
and nothing is saved. Unassigned Abilities buttons show 1 through 6 and stay
empty until chosen; learning skills does not fill or reorder them. Combat
keeps its existing defaults (checklist 6.448). Labelled:
the row text and columns, and the numbers the client cannot use yet, the
specials 111, 114 and 115 and skills 16, 71 and 72, kept on a button but
left out of the list (6.449); Harm Touch and Lay on Hands offered by class
and level where the program reads profile bytes this client does not
have, 111 not offered for the same reason, and disciplines on the pages
until a combat-abilities window exists (6.450).
A press while a class tool's wait runs sends nothing and says the client's
own line, where the program says nothing (a chat-only departure,
checklist 6.447). On Titanium, outstanding Begging or Pick Pockets replies
hold spell, knight ability, hotbutton, item, loot, merchant and coin-split
actions (6.452). Each reply lowers the count. Zoning clears it. Bank Change
remains available. Coverage of other window actions and the separate trade
counter is unverified. Labelled: the song state's item-flag test (checklist 6.429),
Begging's unseen check (6.430) and reach (6.431), the trap skills'
treasure match (6.432), Pick Pockets' PvP level range
(6.438), the bearing's side word (6.441), the Bard's song state without a
spell table (6.442), the mount gate (6.443), light blue and the green
threshold's rounding (6.444), auto attack at a zone change (6.445), and the
Ranger's sort, filters and players choice and the close box (6.446).

Movement starts once the load/STR/buff inputs are complete at zone-in. After
that, nothing but a root (which keeps the player's input, so they turn and,
on Titanium, run again by themselves when it ends), a stun, a freeze, death,
zoning or not standing stops it, as in the original client (reads R7, R18): a buff, a song pulse, a spell
landing, a level, a change in belongings or a server's move asks for the
inputs again while the speeds in force go on, and a server's move keeps
autorun and held keys. Where a term cannot be proven, the client reports the
terms it can prove: a term it can evaluate now is taken as it is now, slower or
faster, one it cannot evaluate is left out, and a term comes from its last
report only where the client no longer knows it (buff membership or belongings
not known). The session takes that as reported, and starts a grant from it
where none is in force. This can be
faster than the original client would allow until the inputs are proven, by
Adam's decision of 11-10 (checklist 6.451). Bounded passive falls remain
available. Supported spell values scale by caster level. Equipment, food,
bag reduction, coins and EQMac fatigue contribute where established; unsupported
effects and affecting or unknown equipment histories remain unavailable.
Provably stat-neutral equipment history can remain usable without confirming
placement. The HUD explains movement
waits; clearing one requires current local input acceptance and a positive grant,
not a server acknowledgement. See
[movement limits and the deferred live matrix](docs/movement-input-readiness.md).

P99 spell mechanics use effective definitions from the installed base and the
current server registration/replay. Incomplete or invalid provider state keeps
affected mechanics unavailable while chat remains usable. See [installed spell
providers](docs/spell-providers.md). These source and synthetic checks add no live
compatibility certification.

The networking [combat](https://github.com/eq-p99-tools/eq-network/blob/main/docs/quarm-combat.md),
[loot](https://github.com/eq-p99-tools/eq-network/blob/main/docs/eqmac-looting.md) and
[world-object](https://github.com/eq-p99-tools/eq-network/blob/main/docs/eqmac-world-objects.md)
contracts record their limits and controlled live checklists. The
[P99/Quarm gap report](https://github.com/eq-p99-tools/eq-network/blob/main/docs/public-server-gaps.md)
separates the source/policy inventory from earlier inspections and their
scenario-specific evidence.

### Public-parity checks, 2026-11-02

Against networking `d713d0b4` and the desktop changes based on `9be679a`:
these historical observations predate the current spell/ability/inventory/
movement-input integration and do not validate those additions.

- Local TAKP with Quarm policy: character selection and a rendered appearance
  preview passed. Further local testing was interrupted by Docker shutdown.
- Public Quarm: appearance preview, admission, authoritative inventory/coins,
  self-targeting, brief forward/backward/left/right movement and jump/landing
  were exercised while connected. HP increased during the recorded checks;
  no movement-proposal rejection or stamina decoding error was logged. Guild
  chat was received. Local acceptance is not an independent server-side speed
  measurement or proof that position persisted after reconnecting.
- The operator subsequently relocated the character to a safer area and closed
  the client. NPC targeting/clear, walking/turning, camp cancellation, zone
  handoffs and death/bind remain unverified at this head. P99 previews/jumping
  still need the integrated-client live check.
- The operator reported that `/camp desktop` appeared to return to selection.
  The log records a desktop-camp exit followed by application status 0; the
  visible transition remains a focused retest item, not a reproduced defect.

Native Windows formatting, strict workspace/all-target Clippy and 1,299 tests
passed. The 32 ignored asset/live probes were not counted as passes. The
networking stack separately passed 791 tests and warnings-as-errors API docs.
Private scripts, screenshots, logs and credentials are not published.

The subsequent networking pin `182e99dd` adds Quarm casting and basic spellbook
support. All 797 networking tests pass, including six new synthetic Quarm
assembly checks, alongside strict Clippy, formatting and API docs. These new
spell actions have not been tested on public Quarm; the earlier session does
not validate them. The desktop was rebuilt and rechecked against this exact pin:
1,299 tests passed (32 ignored probes excluded), alongside strict Clippy and
formatting.

The combined spell/ability/inventory/movement-input integration pins networking
`ba81b4216195851a53cbb8b729f3037172edcb31`, the merge of that stack with the
reviewer's fixes. All 1,308 offline client workspace
tests pass (32 existing asset/live probes ignored), with strict workspace/all-target
Clippy and formatting. The networking pin passes 850 tests and warnings-as-errors
API documentation. Regression coverage includes unknown cursor coins versus a
known empty cursor, irrelevant bank balances, prediction uncertainty, scaled
buff values, fatigue, revision recovery and bounded passive falls. These are
offline checks; the dedicated live batch remains pending.

Maps, free camera, key editing, chat-link presentation and the script editor are
local client features. The map shows received entity positions on every server
without requiring `Capability::Map`. Its explicit Target action still requires
normal targeting support. A script can manipulate local UI anywhere but does
not bypass gameplay capabilities or attended-run restrictions.

## Evidence and remaining boundaries

On Titanium, starting Bind Wound while standing makes you kneel and
blocks voluntary movement. The standing option has been removed.
An unanswered attempt releases that kneel after 12 seconds without confirming
a heal or a stock update. If you start seated, moving can still
stand you up.
Project 1999 can interrupt an attempt for movement or damage.

**Act While Casting** is an off-by-default Dangerous choice where gameplay
departures are offered. Only a matching local worker application enables the
manual courtesy override; a queued setting does not. It covers manual
memorizing, scribing, bag opening, book reading, ground dropping, looting and
Raid-row targeting without queuing a hotkey to fire after the cast. Unanswered
cast requests, item/gem casts, strikes, ranged actions, independent inventory/book
work and existing Bard song rules keep their holds. Automatic looting, book-opening
posture and saved spell-set automation keep their original behavior. Ordinary
spellbook-slot Swap/Delete do not acquire a cast hold, independently of the
option; gem Forget retains its pending-request checks. Bandolier has no client
command/UI implementation here. Worker admission and local UI activity do not
establish server acceptance or that an ongoing cast survives an action; the
attended P99 checks remain separate.

Hotbuttons and bound socials remain usable during casting, even while a cast
request awaits acknowledgement, with either Act While Casting setting. This
is an intentional departure from Titanium's general mid-cast hotbutton hold.
Each dispatched command still enforces its own hard restrictions; this does
not queue a refused gem, item cast, strike or ranged action for later. The
independent outstanding Begging/Pick Pockets ability-reply guard still holds
hotbar input and is not a casting guard. Pet orders, auto-attack toggles and
ordinary chat can therefore run from a social while the current cast continues.
Bare `/attack` toggles through the ordinary combat owner in request order;
`/attack on` and `/attack off` remain explicit, idempotent choices. Refusals
never queue a toggle to replay later.

On Titanium, Bind Wound keeps separate input rules: a direct Actions skill
button and its hotbutton have no casting veto, while `/doability` checks the
active spell, the verified installed class-8
exception and Act While Casting. Other skills and generations keep their
existing behavior. Missing installed spell metadata never grants an exemption.
No broader native pending-counter lifetime is inferred. Inventory and target
admission remain the worker's responsibility; attended server checks are
separate from local dispatch.

A previous successful login/chat or individual action test is useful evidence for
that scenario and revision, not a full current-client certification. Synthetic
protocol/reducer tests, official-client observations, offline asset renders and
live custom-client runs are different kinds of evidence. Do not label an entire
server either fully tested or wholly untested based on one of them.

The native client still has incomplete model/UI coverage and some
cooldown/resource information. Supported P99 same-zone pads use installed
boundaries, with deployed crossings awaiting an attended check. Bounded swimming
in mapped classic water is available on Project 1999 and Titanium EQEmu.
The Titanium air meter requires resolved local inputs. The client can report
liquid damage on P99 and on both public and local Titanium EQEmu servers.
Live checks of P99 swimming and the server's handling of these reports remain
open. EQMac swimming also remains open. Character
creation has UI and scenario paths on all four policies; named deletion with an
explicit confirmation is offered on all four, and an absence from a refreshed
list never claims permanent deletion.
The creation form includes the appearance choices supported by each policy,
with a model preview from the user's installation. Classic/Titanium names come
from the world; EQMac uses a local generator. Titanium also offers tutorial
entry. [Gameplay](docs/gameplay.md) and [Assets](docs/assets.md) describe practical
limitations outside creation.

Creation choices were checked against the installed clients' functional rules.
Synthetic tests cover all offered race/class combinations, deity/city choices,
expansion limits, all offered cosmetic values, both packet generations,
refusals, repeated submissions, stale lists and delayed name suggestions.
Offline checks cover all 30 playable race/gender models and the creation UI.
Quarm creation was checked against its own published world handlers and record
layout. These checks add no live-server creation certification.

For live checks, record the client and network commits, server policy, steps,
duration and result. Test initial admission, continued connection, movement,
zone-line transfer, server relocation, death/respawn and reconnect separately.
Keep assets, raw packets, keys, credentials, account/character identifiers and
installed-client text private. Public regression fixtures should be synthetic.

### Consolidated UI validation, 2026-11-02

The client changes through `69157ab`, combined with the networking revision above,
passed native Windows checks against local EQEmu and TAKP. Live coverage includes:

- Character-creation pages, appearance, name paste, duplicate refusal, refreshed
  selection and new-character admission. Tutorial entry was checked on EQEmu.
- Script editing, diagnostics, clipboard and undo/redo, nested files, external
  edit conflicts, help navigation, run controls, held-input cancellation,
  continued execution with the window closed, and real zone handoffs.
- Free-camera controls and saved bindings, window/menu stacking, chat paste,
  actual HTTP(S) browser launches and item-link coexistence.
- Map pan/zoom/opacity, target eligibility, tracking with the map closed,
  reconnect persistence, and real remote-player heading changes. A real EQEmu
  pickup removed its ground-item marker; TAKP exposed no ground-item state at
  that pin (EQMac ground objects are decoded since the 2026-11-03 stack).
- Terminal disconnects during held input: both protocols retained a failed run
  with `Session ended` and skipped the remaining actions.

P99 and Quarm each completed an attended two-minute script while connected and
receiving server state. These compatibility checks used existing characters,
without sending chat, moving them or creating characters. The final Quarm
stamina-layout fix still requires a public retest. Consult the PR descriptions
for later results; this is not a certification of all gameplay on either server.

## Dependency integration and CI

Cargo.toml pins the reviewed networking integration, and Cargo.lock selects that
exact commit. Use `cargo metadata --locked --format-version 1` to inspect it. A newer
network README may describe work this client has not integrated. For an intentional
update, review old/new revisions and lockfile changes, run local checks, then
validate affected server scenarios with authorization.

Automatic Windows checks cover formatting and API documentation. The manual
workflow runs strict Clippy and workspace tests on the selected platform and
defaults to Windows with Rust 1.99.0. Desktop input, GPU rendering, installed
assets and live servers require separate checks. See [Development](docs/development.md)
for the local commands and workflow options.

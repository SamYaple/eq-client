# Gameplay

[Documentation index](README.md) · [Server support](../SUPPORT.md)

These are implemented client paths, not a claim that every action is available
on every server. Disabled controls explain whether the server policy lacks a
feature or this client lacks the UI. The session validates actions again before
sending them; queueing a request is not proof of a successful game action.

## Unconsciousness on Titanium

Zero or negative current HP holds movement, turning, swimming, jumping and
manual posture changes, independently of the stun and feign movement options.
The existing posture owner lies the player down once and stands them after a
positive HP refresh. Casts and item clicks then use their existing lying-posture
restrictions. Unconsciousness never creates a death, corpse or bind transfer;
those still come from the server.

Successfully submitted environmental damage reduces local HP until the next
own-HP report replaces that local count. The original received report remains
available separately in script reports. Equipped HP must be known before a
control transition can be counted; a raw negative report can still describe a
living player wearing HP gear. Positive 1 HP can round down to 0% without being
unconscious.

Script reports distinguish `hp_control_basis`, computed from the host's current
facts, from `hp_accepted_basis`, echoed by the session's posture owner. A fresh
HP receipt clears the accepted basis even when the numbers repeat. The
`unconscious` input hold can begin before the first acceptance and remains
through a positive HP refresh until the worker's wake arrives. These values
establish no server death or damage acknowledgment.

The control basis reconstructs the received packet's current HP using its
declared item-bonus convention. It uses the received maximum, rather than
replacing it with a class or stamina estimate. This does not model the native
HP-bonus field's unread writer or the unread class/stat coefficients of the
native maximum-HP formula. Missing or unresolved equipped contributions, and
a nonpositive reconstructed maximum, withhold that control basis.

Both HP gauges use Titanium's signed per-mille value. Negative values below
-9 use the separate purple reserve scale; this is a display rule rather than
a death threshold. The effect-328 damage cutoff is applied only where its
absence is proven from complete current inputs; an unresolved effect total
stays unknown. The native forced camera view and negative HP number-label
behavior remain unread and are not inferred from the gauge.

## Server banners

Received Titanium marquee notices appear above the scene and fade using the
supplied times. The client interprets the duration as hold time between fades
and applies the packed opacity. This timing is inferred from the native
overlay API (recording checklist 6.397). The client uses a short arrival-order
queue and a single fade cycle. Queued banners expire after ten seconds. World
resets other than the player's death clear them.
[EQEmu marquee fields](https://raw.githubusercontent.com/EQEmu/EQEmu/master/common/eq_packet_structs.h#L5962-L5974)
[Native overlay caller](https://raw.githubusercontent.com/macroquest/macroquest2/master/MQ2Main/MQ2Utilities.cpp#L4670-L4688)

## Movement, falling and zoning

Movement is available when the admitted session grants it; there is no separate
P99 opt-in switch. Local movement uses collision checks and bounded simulation
steps. The display interpolates accepted movement instead of waiting for each
remote position update. Speed, elapsed time and admission checks constrain the
outgoing requests; corrections replace the predicted position.

For ordinary movement on flat, dry ground, releasing the controls uses a 50 ms
display finish window while preserving the remaining path. Facing and movement
requests keep their usual timing. A quick re-press can still wait for the next
movement sample.

A standing Titanium walk climbs onto an edge it runs into. The official
client sweeps the body as a sphere lifted over its origin, so an edge under the
sphere's bottom passes beneath it (program reads R49-25 and R49-25b). The lift
is at least 1.9, and half the stand height for barbarians, trolls and ogres.
The sphere's radius isn't yet taken from the model files, so no body climbs
more than 1.25 above its origin here, as a human of size 6 was seen to climb
a pier rail and its 5-unit posts. A body taller than that human and not of
those races climbs a little less. A ducking walk, or one whose origin is in
water or lava, climbs only what the floor sweep reaches, and so do feet that
land, fall or are placed under a floor. Wading with the origin above the water
climbs as on dry ground. The body's width is unchanged (recording checklist
6.482). The zone's navigation mesh is shared by every body and steps up to 2
units, under every standing body's climb; a small body ducking, or with its
origin in water, climbs less than that, so a route may lead it to an edge
its walk refuses until it stands or leaves the water.

A route also strides up edges higher than that step where no floor leads up: as
high as this player's own walk climbs, less half a unit, so 4 for a human of
size 6. Nothing is pressed but forward. The mesh keeps such edges up to 7.5
high where the body has room to pass over them. An edge that does stop the
player is left out of the way found next. Another player being followed or
attacked is not chased up one.

Rungs are no floor of the mesh, so when it is built, a walker's own steps are
tried up from the edges of its floors, each step higher than the last. Where
they reach another floor and lead back down, as on a ladder or a short steep
ramp, routes go that way, up its middle where there is room. A canyon's wall,
one even slope steeper than the mesh keeps, is not tried.

A zone's own ladder objects are climbed instead: the build presses a body into
each from the floor at its foot, and off it to every floor it passes. A route
goes to the foot, into the ladder until it is high enough, and off. It never
comes down one, since who backs off a ladder falls; it steps off beside it where
the drop is harmless. A ladder that doesn't take the player up is left out of the
way found next.

When a scripted walk starts in a gap in the navigation mesh and the
destination is mapped, the client first looks for a short walk back onto
mapped ground. It checks each step, including any doors on the way. On a
steep slope it prefers a way down over climbing or crossing the hillside.
If that approach fails, the usual search starts from the player's original
position. The choice of route never changes which drops are allowed.

Scripted walks can connect mesh islands beside a modeled usable door. Each
connection must pass the ordinary collision walk with only that door removed;
static walls, missing ground and other closed doors still block it. Following
approaches the door, uses the existing interaction, then waits until its actual
collider allows passage. A rejected or nonopening door is excluded from the
replanned route. Every door that swings, slides, rises or sinks out of the way
is supported, a portcullis included; a lift, and a mechanism whose motion the
client does not know, remain obstacles. A door request is not
confirmation that the server unlocked or opened it. When no other way is left,
the walk's reason for stopping says that a door on the way may be locked.

A raised drawbridge is planned over as it lies lowered, together with the other
half its end meets. The walk lowers each half with the same interaction where
the floor before it ends, and waits until the half has come down far enough to
walk on. It sets out over a bridge that is already down only with time to
get across before the bridge goes up by itself. Otherwise it waits at the edge
until then and lowers the bridge afresh.

A walk on foot turns at the corners of its route. One movement sample is often
longer than the way left to the next corner, so the sample is cut to end there.
Running on past it would have the player turn too far and come back. The turn
itself goes at the turn keys' pace, and the player stands while the way they
face so far leads into something. With **Efficient Pathing** on, the player
faces each new way at once and never stands to turn. A sample that would end at
a gentle corner then goes on along the next leg instead, where the straight line
there passes the corner within a unit and holds. Swims, pads, lifts and climbs
keep their own rules.

A walk to a zone line goes on into it and ends when the server takes the player
on to the next zone. If it stands in the line and the server does not answer in
15 seconds, or no way leads there, it stops with that reason. A walk that begins
in the air, as on entering a zone over its floor, is planned from the floor
below.

A walk to another zone goes through the zones between, one exit walk at a time.
The server lists the lines of the zone the player is in and no others, so the
client keeps what it listed in each zone visited, a file to a world. For zones
not seen yet it goes by the installed maps' labels, and by the way back over a
line that is known. The server's list always wins over those, and the way is
found again in every zone, so a wrong guess costs a detour.

Scripted walks also take the zone's own teleporter pads. A pad is a line of
the installed zone that the session says lands within the same zone, so no
zone or pad is named in the client. The route walks onto the floor under the
line and holds there until the player is moved, then plans again from where
they really arrive. A pad that never fires stalls the walk as a wall does. A
pad counts as a short detour, so a walk takes one where it saves more than
that or where nothing else leads on. One that lands over no floor, in lava, in
water to swim in, or above a drop that could hurt is left out. A walk planned
by the grid search takes none, and neither does a chase.

Scripted walks ride lifts the same way. The lifts are the doors the server
places that carry a rider up or down, and where to get on and off comes from
the lift's own model set at each end of its travel, tried with the ordinary
collision walk; no lift or zone is named in the client. The route waits beside
the lift until its floor stands there, walks on, rides standing still, and
steps off at the other end, from wherever on it the player stands. A player on
a part of the lift that leads to no way off, such as the wheel it hangs from,
steps down from it where that is safe. A lift at its other end is called with
whatever is in use reach, the lift itself or one of its levers, and one already
on its way is left alone, because a use would turn it round. One that can't be called and
won't come back by itself is left out, and the walk plans again without it. One
away from its rest that goes back by itself is planned round as if it had gone,
and a walk it stands in the way of waits for it to leave. A ride counts as a
longer detour than a pad. A place on a lift's own floor, as it lies at either
end, is walked to as well: the walk gets on there once the lift has come. Neither
the grid search nor a chase takes one.

Ducking lowers the movement collision top to the program's ducked room:
S + 1.5 on Titanium, S + 0.5 on Mac, where S is the model's stand height
including the zone's classic scale. The existing capsule radius and base
lift stay the same, and the top never undercuts S plus the estimated native
sphere radius, shared with the standing sweep (0.65 for this human). This
raises Mac's mapped top to S + 0.65; the Mac sphere bound remains inferred. The
needs and zero ducked lift are read in both programs; mapping their sphere
or actor shape onto this client's capsule is ours. RoF2 uses Titanium's
rule provisionally; its ducked sweep is unread. The standing shape,
position origin and liquid probes do not change.

A manual stand under a low ceiling silently keeps the player ducked and
sends no posture request, whether pressed, typed or scripted. Titanium
also tests a duck-to-sit request; Mac lets that sit through. The test uses
the new posture's strict room requirement and needs at least S above the
origin. Headroom uses separate downward floor and upward ceiling spheres,
with the existing estimate of Titanium's model radius. A coalesced movement
sample tests candidate spheres at this client's existing [I] 60 Hz program
frame spacing. It does not fill a continuous capsule between those spheres;
the original's frame rate is uncapped, so this remains a frame mapping.
Tangent and separating initial contacts do not count as an underside or floor;
an approaching real underside still counts. Exact model radii and engine contact handling
remain incomplete. A successful unobstructed cast retains its end bound,
which keeps open sky and ordinary falls distinct from a failed query.

Titanium's ceiling radius is [I]: `max(0.65, 0.65 * S / 3.75)` for every
race, using the received size and zone model-scale policy. This is an
estimate from the existing human edge-climb control, not a per-race model
measurement. At default size in an unreduced zone, the estimates are:

| Races | S | Radius [I] |
|---|---:|---:|
| Human, Erudite, High Elf, Iksar | 3.75 | 0.65 |
| Barbarian, Vah Shir | 4.375 | 0.758333 |
| Wood Elf, Dark Elf, Froglok | 3.125 | 0.65 |
| Half Elf | 3.4375 | 0.65 |
| Dwarf | 2.5 | 0.65 |
| Troll | 5 | 0.866667 |
| Ogre | 5.625 | 0.975 |
| Halfling | 2.1875 | 0.65 |
| Gnome | 1.875 | 0.65 |

Other races and nondefault sizes use the same formula, including the minimum
0.65 after classic-zone scale reduction. Reading each loaded actor model's
virtual +0x28 radius (fallback 1), instance scale and CDisplay +0x2d14 factor
at the call into 0x43a0a0 would settle the estimate. Those values are not yet
available to this host.

A refused standing move can arm automatic duck on Titanium when Allow Auto-Duck
is enabled. The installed setting is `[Defaults] AllowAutoDuck` and defaults
on. A scripted walk along a route ducks whatever the setting, since nobody is
at the keys to do it. Allow Auto-Stand controls getting up from sitting to move. The client also
checks for a passable ducked continuation before arming at a wall.
The reported required room includes the strict 0.5 margin. For an ordinary
human with S = 3.75 the opening must exceed 8.0 standing or 5.25 ducked.
Mac retains its existing rule, arming on every headroom refusal. Queued posture is not treated
as observed posture. Automatic standing waits past two seconds and requires
the candidate's return clearance plus its ordinary stand test. The host also
checks the lifted standing probe at that position and along the continuation
of the current input. This extra consistency check is a host choice: the native
return branch at 0x48be15 tests the current candidate, not a future frame.
The probe retains observed standing rates from before the automatic duck,
so its horizon does not shrink with the slower ducked grant. It follows the
current input direction and stays at the same position when input is released.
These queries grant no movement: new obstructions and later speed changes
still pass the ordinary collision and worker checks on the actual next step.
Holding forward
under a gallery that still fails those tests keeps the body ducked. A scripted
route can continue through this recovery, using the observed ducked height;
an unarmed or ducked refusal stops it. Swimmers retain the existing exemption.
A same-admission server placement or water entry drops only an unobserved
automatic request. An observed automatic Duck keeps its original return
deadline and tests clearance at the new place, including while swimming.
Titanium permits ducked swimming; water entry does not force an immediate
Stand. Manual ducks have no automatic return cycle. A queued Stand remains
a request until the session observes it.

A ducked move stays ducked on Titanium and Mac, at the session's ducked
speed grant. At jump launch the host makes one stand-clearance decision:
room permits a stand before the jump and the standing shape in that frame;
otherwise the jump launches ducked, with no posture request or chat line.
The worker executes that answer rather than deciding a stand without geometry.
The existing 500 ms standing-still wind-up and backward-jump cancellation
remain separate; cancelling a wind-up when its duck is refused is still a gap.

A standing Titanium jump or fall passes over an edge whose top the floor
sweep reaches, 3.375 above the feet for a human of size 6, and lands on
it with no vertical speed left, where the move ends on that top. A
rail thinner than a stride still stops the jump, and an edge never adds
height to it. A running jump from the Erud's Crossing
planks clears the docked ship's side and lands on its deck, and a
standing jump mounts a ledge up to its own rise plus that reach, about
8.3 for a human. The program sweeps the air with the same raised body as
the walk and has no test below it (read R42). Using the floor sweep's
reach rather than the origin is the stricter reading (recording
checklist 6.484). Ducking, an origin in water and the Mac-era generation
keep the old behaviour, where an edge at the body stops it.

A swimmer looking up slides along the surface: while its middle is out and
its feet are still in the water, a rise slower than one unit a tick is
cleared (0x4c08ad). A stronger rise, as a hop gives, leaves the water.

A swimmer stroking forward with the view pitched up, with dry ground just
ahead and a little below the origin, hops: at most once in 1500 ms the
program adds 10.125 to the rise and half a unit a tick along the heading
(0x48a793 and 0x48a026, read R33b). The lift is fixed with the body
(0x47fc51), so health and weight, which scale a jump, leave it alone. The
wet step ends on the frame whose travel takes the origin out of the water,
and the fall that follows carries the velocity it left with, so the hop
lifts the swimmer clear. A fall whose origin has left the water, the feet
still in it, passes over what the walk would climb (origin + 1.25), so a
pool's rim, as at Temple of Life in North Qeynos, or a river bank lands the
swimmer on it (recording checklists 6.483b and 6.483c; the pitch the test
reads is inferred). Sliding along the bank on the way up doesn't end the
rise; only a move that goes nowhere or is refused does (0x48b3cd, as for a
jump). A body that falls back into the water keeps the speed it fell
with, so a wall that stopped it doesn't stop the stroke. A swimmer that
surfaces under a ramp or deck over the water, its head inside it, drops
back into the water: a fall straight down is led by the lower body when
the whole body's sweep is refused where it starts (ours).

A local movement proposal completes when the worker returns a result for
its admission and request stamp. That result describes the worker's
working position. A pending proposal can defer a due air or lava check
until the worker position is usable. The Air Remaining gauge is hidden
after 250 ms without a result, and a late result allows one due check
against the current sample.

Local EQEmu breathing uses received AA selections and definitions alongside
parsed equipment and received buff effects. Every selected definition must be
known before its signed water-breathing contribution can participate. A known
positive total resolves breathing independently of reserve capacity. Missing
definitions, unconfirmed buff replacements and unsupported effect inputs remain
unavailable. AA breath-level percentages are supported; AA changes to effective
stamina, stat caps or invulnerability still withhold unprotected reserve/damage
calculation. Modelled landing contributions require a known non-Bard caster and
an unambiguous native refresh decision; their duration remains modelled.
Other server policies retain their existing calculation limits.

Movement initially waits for usable inventory, coin, attribute and buff inputs.
Once a grant is in force, ordinary belongings changes, buff updates and spell
landings ask for fresh inputs while the existing speeds continue. A usable new
report updates the speeds without clearing held keys, autorun or a jump already
under way. A server correction also preserves those controls at the corrected
position.
Unresolved terms use the bounded-input rules in the
[readiness guide](movement-input-readiness.md); they do not confirm inventory
placement or server acceptance. This deliberate policy can temporarily allow
more speed than the original client until all inputs are proven.

A root stops travel while preserving turning; on Titanium, autorun resumes when
the root ends. Stun, freeze, posture, death and zoning still apply their movement
holds. When input is withdrawn, autorun, taps and queued jumps clear while
supported passive falls continue. The readiness guide records calculation
limits and deferred live checks.

Use the current [key bindings](controls.md#keyboard). Autorun stops on the relevant
movement/posture input or when free camera takes control. While you type, the
movement keys are not read, but opening the chat line
[keeps you moving](controls.md#keep-moving-while-you-type) the way you went.
Switching to another window lets go of the keys you hold. Autorun, a follow and a fall go on either way, by the same physics. The
viewer does not impose a fixed safe-area bounding box.

Falling and jumping are separate capabilities, both offered by all four server
policies. P99 jump notices are capture-backed; Quarm's movement and transfers
reuse the source-checked EQMac path. New public-server scenarios still need live
verification. Physics uses installed-client
rules and zone gravity where available, with an explicit provisional fallback
when those data cannot be read. The original client slows a body in the air,
and ramps the turn keys, once a rendered frame with no frame cap by default,
so its falls and turns depend on the machine's frame rate. This client takes
60 frames a second for both whatever its own frame rate, three of the
program's frames in each 50 ms step (inferred, checklists 6.416 and 6.419):
its falls and jumps go as the original's at 60, the same for every player,
and never gentler than the original running faster. Project 1999 and Titanium EQEmu sessions
offer bounded swimming in classic water marked by the installed zone.
Titanium keyboard facing is observed every rendered frame with that same
turn ramp (0x4a1d74; the 60 Hz mapping remains inferred). Releasing a turn key
consumes no extra turn frame and stops the drawn character and chase yaw,
including on a supported boat. Ordinary paced samples report the facing
already reached; queued position playback does not play that turn again.
Forward/backward translation keeps its existing controller. Natural carrier
yaw and genuine server corrections can still change the world-space facing.
Mouse look and deliberate camera orbit keep their existing ownership.
Wet movement starts when the character's body origin enters that region.
On Titanium, water moves the body as the original client's own water step
does: velocity carries from frame to frame, the water damps it, and gravity
still pulls, so **an idle swimmer slowly sinks**, about two thirds of a unit
a second, until they rest on the bottom. Once the head goes under, Air
Remaining counts down and a character who can't breathe water drowns;
**Gills for Days** is the switch for those who don't want to. Characters
in water swim when they move across it and tread water otherwise, sinking,
still or resting on the bottom, as the original does; a swim or tread
carries on while wading out with the body above the water. Wade or fall
into water, move in any horizontal direction, and swim up or down by your
character's look pitch with forward or backward input: the pitch adds a
climb or a dive without taking anything from forward speed. Look Up and
Look Down (Page Up and Page Down by default) tilt that pitch in every
camera view, and first-person mouse look moves it too; in the chase views
the mouse moves only the camera, as in the original client. The chase view
does not show the pitch, so after Look Up a later stroke still rises:
Center View levels it in first person, and each zone entry or mouse-wheel
change between first person and the chase view levels it too. A strafe or
standing still gives no climb. Jump pushes up for half a second, and
holding it keeps pushing.

Swim speed is the land speed plus the Swimming skill: at a run speed of
0.7, level swimming goes 7 units a second untrained and 17 at skill 100, and
looking straight up also climbs at about twice that rate. Sneaking or
ducked swimming keeps the land speed. The client steps water 60 times a
second, where the original steps once a frame, so the sinking rate matches
the original at 60 frames a second (recording checklist 6.483). On
Titanium every liquid kind the original swims counts as water: plain
water (`WT`), slime (`SL`), Velious water (`VW`) and the second and third
waters (`W2`, `W3`), with their `A` forms (read R49-26). Slime, lava and
Velious water damp the stroke harder, as the original's slower set does, so a
swimmer there goes about two thirds of water's speed; a swimmer crossing
from one kind into another takes the new kind's set on the next frame. A
swimmer
entering water starts within the water's speeds. Rising out of the water
carries the climb on as an ordinary fall back in. Unknown regions and dry
gaps still hold the stroke. A supported bank returns the swimmer to
ordinary movement. At the surface, look up and swim forward toward a nearby
bank to use Titanium's shoreline boost.
The client checks that the capsule can reach a supported landing. Automated
ground routes and EQMac-era sessions retain the deep-water guard.

On Titanium your own moves enter lava as the original's do: walking or
falling into it, by your keys, autorun or a script's held keys, swims there
with the slower set while the heat burns (read R49-26). `/follow` and a
script's `walk` route keep this client's guard and stop at lava's edge, a
safety of this client's, not the original's. A body already in lava keeps
swimming whatever moves it, so a follow or route started there carries it
on. On EQMac-era sessions every move still stops at lava: the Mac-era
program's liquids are unread, an open gap, not a choice.

Group-member `/follow` keeps its horizontal input when entering water, including
while typing in chat or the window is unfocused, and uses the ordinary swim rate
and stopping distance. It supplies no vertical stroke; manual movement ends
following.

The shoreline profile is derived from Titanium movement code and checked with
synthetic traces. Attended P99 shoreline traversal is still pending; it does not
claim identical trajectories across frame rates or water depths. Its damping
runs once per frame and each frame counts for at most 50 ms, so a slow frame
rate gives a lower arc, never a higher one; the frame bound, the 1.5 s arc
lifetime and the per-frame damping are inferred (recording checklist 6.407).
As with ordinary swimming, the session trusts the client's water and ceiling
checks for each frame.

**Jesus Mode** is an opt-in QoL setting where the session offers gameplay
departures. Walk from shore or land on mapped water or lava to use the
surface as ground. Your usual movement speed, solid collision, and falling
rules apply. A placement inside lava uses ordinary movement and recovery.
Turning the setting off restores ordinary movement on the next sample.
Scripted ground route finding uses solid terrain.

The session bounds each axis of a Titanium swim by the water's steady
rates; EQMac-era sessions keep a conservative single bound. Live P99 wet
movement and a side-by-side check against the original client's sinking
and swim speeds remain to be done. The Titanium air meter samples the character's
model-dependent head reference separately. P99 and Titanium EQEmu offer drowning
and lava reports when their required local inputs resolve. Attended P99 checks
remain separate. See [settings](settings.md).

On Titanium, Velious water (`VW` regions) at the body's origin is cold, as
the program's liquid routine reads the origin's region kind: lava's heat
and Velious water's cold share one once-a-second check, so a check reports
at most one of them. The cold amount is 50 less a third of the cold
resist, never under 10. The cold resist is the program's own total: the
profile's base (25 on EQEmu; a Barbarian's is 35, an Iksar's 10 lower), cold and
all-resist effects, the Ranger and Beastlord bonus and worn items' cold.
Rune absorbs aren't taken off any hazard's amount yet, so the server
applies its own; that's labelled departure `rune-absorbs-unmodelled`. A report always goes
out, as the program's does. Where the client can't read something that
changes the fire or cold resist (a buff's spell, an item's resist, an alternate
advancement rank), it leaves that part out of the total, so the amount can
differ from the program's (labelled departure `unread-resist-left-out`),
counted in the gap log each time (checklist 6.632). Water's other kinds,
including slime, report nothing. Ignore Environmental Damage suppresses cold reports when enabled,
along with the other supported hazards.

A received placement replaces the local movement projection. A worker can
accept a movement sample and hold it for pacing. Server position and health
updates remain separate observations.

Installed WLD boundary regions supply zone-line detection. Numbered boundaries
resolve through the server's destination table; older absolute boundaries carry
their own destination. Their tags are read field by field as `eqgame.exe`
0x489cc2 reads them, a decimal point included; a boundary whose tag names no
zone is logged when the zone loads, and crossing it does nothing. Crossing
queues a request and the server decides whether to accept it. Arriving inside a
boundary does not immediately retrigger it, and standing in a rejected boundary
does not continuously resend requests.

Server-directed transfers and death/bind offers suspend old-zone actions, use
the world/zone handoff, and install a new admission with its own placement and
state. Same-zone server relocations and rejected-zone rewinds update the local
controller without unnecessarily reconnecting. If a fresh Titanium placement
is below a nearby installed floor with neither a lower landing surface nor
mapped liquid below, travel pauses. Turning still works at the received XYZ
when the session grants movement input. The client warns once for the held
location. The local safety hold can persist for the admission while the
installed geometry offers no way down. A different received location gets
its own check. A later collision probe can release the hold when it finds a route.
A server using different zone geometry can cause this conflict. On P99,
supported same-zone pads use installed boundary geometry and the current
zone-point table where required. `report("label")` exposes the local crossing
as `last_local_pad`. On local EQEmu, ordinary movement can enter a server-owned
same-zone pad. A received reposition supplies the absolute landing and resets
movement there. The received relocation report is separate from the local
pad crossing.
Initial login, boundary crossing, teleport, death, and respawn each need
their own validation.

## Bind Wound

On Titanium, starting Bind Wound while standing makes you kneel. Normal
movement pauses until a result arrives or the 12-second wait expires.
If you are still kneeling then, you stand up. If you start seated, you
stay seated. Movement keys and damage do not cancel the attempt locally.

There is no standing-bandage option. Starting seated sends no extra kneel
and leaves the usual movement controls active. Moving can stand you up. The server can still interrupt an attempt for movement or
damage, as observed on Project 1999. A local posture or timeout never confirms
a heal or a stock update.

On Project 1999, select yourself or a nearby player to use Bind Wound.
The button has an eleven-second wait. The client tracks your bandages and
the result of your attempt regardless of who receives the bandage. If an
attempt expires, the notice distinguishes missing stock evidence from a
missing bandaging result after stock was received.
A missing result holds the next P99 bandage request until the reply arrives,
or for about 10 seconds more. Unrelated inventory actions can continue.

### Requests the server never answers

A server can refuse a request without a word. Practicing, spellbook edits,
buying and selling, crafting stations, combines, `/assist` on Project 1999,
bandages, poisons, begging and picking pockets each wait a limited time for the
answer, between 3 and 30 seconds, and then let you go on. None needs you to
leave the zone. Where asking twice could spend coins, use an item up or act
twice, the same request can go again only about 10 seconds later, and the
client says so if you try. An answer that comes late still counts, but a late
`/assist` answer selects nothing. The client never sends a request again by
itself, and an outage of the connection doesn't count as a missing answer.

The original Titanium client keeps spells and items on hold after a beg or a
pick pocket until the answer comes, however long that takes. This client ends
that hold after 10 seconds.

## Bandolier

A bandolier set is a name and what you wore in your primary, secondary, range
and ammo slots when you saved it. An EQEmu server keeps four for each
character. P99, Quarm and TAKP have no bandolier: there the key does nothing,
the EQ menu doesn't list the window, and `/bandolier` says so.

- B, or Bandolier under Actions in the EQ menu, opens the window. Add asks for
  a name and saves what you wear now into the highlighted row, over what was
  there, unless another set already has exactly that name. Use swaps to the
  highlighted set, and Delete empties it without asking.
- While Auto Swap is checked, picking a row swaps to it at once. The choice is
  kept for each character.
- The four pictures are the highlighted set's items: green for one you carry,
  red for one you don't, white for an empty place. Point at one for its name.
- The last button puts a hotbutton for the set on your cursor.
- `/bandolier add NAME`, `/bandolier delete NAME` and `/bandolier activate NAME`
  do the same without the window. Put a name with spaces in quotes, as in
  `/bandolier activate "Sword and board"`. `add` saves over the set of exactly
  that name, or into the first empty one.

A swap waits for no cast, trade or merchant. What it takes off goes back to
your packs, and to your cursor when they are full. With no room at all, nothing
moves and the chat says so. An item of the set that you no longer have leaves
its slot empty.

## Inventory and banking

Inventory shows equipment, carried slots and bags together. A bag and its
contents share a tinted group; the small **+** control opens its color palette.
Colors belong to storage slots and last for the application session. They are
presentation only, not item data sent to the server.

The inventory opens with a merchant, the bank, a give or trade window and a
corpse you loot, as in the original, and closes with it if it was closed
before. If one of those opens while another is still open, the inventory stays
until the last one closes. You can still close or open it yourself meanwhile.

- Left-click an item to pick it up onto the real EQ cursor, then click a slot to
  place, swap or merge it. Escape does not discard the cursor item.
- With an empty cursor, click a stack or its count to choose a quantity.
  The picker starts at the full stack. Shift-click takes the whole stack and
  Ctrl-click takes one, skipping the picker. Shift wins if both are held.
  In the merchant skin, clicking an eligible item selects it for sale
  even with these keys held. Selling takes a separate action.
  The quantity picker supports its slider, number input and confirmation/cancellation.
- **Auto inventory** fills compatible stacks and then empty carried slots. It
  waits between requests and stops on manual intervention or an error.
- On an EQEmu server, an NPC's task offer opens the skin's task window.
  Choose a task to read about it, then accept it or decline them all; closing
  the window or walking away from the NPC declines too. The Quest Journal
  (Alt+Q) lists the tasks and quests you hold and those you have finished.
  Remove asks before it drops one, and its progress is lost. Every finished
  one is marked Q, as in the Titanium program: the server's list of them does
  not say which were tasks.
- On an EQEmu server, the bandolier keeps four sets of what you hold in your
  primary, secondary, range and ammo slots. See [Bandolier](#bandolier).
- Right-click a note or book to request its text where reading is offered;
  the reading window opens when the server replies. A right-button tap on a
  worn or top-level carried item uses its click effect where available, by the
  same target rules as a [cast](#whom-a-cast-is-aimed-at). Hold the right
  button over an item for more than 750 ms to inspect it. Releasing over that
  slot closes the inspection.
- Filled bags carry their contents. Equipment eligibility, bag capacity/size,
  quivers, dual-wield requirements and two-handed conflicts are checked.

The window's numbers are worked out as the Titanium program does (program read
of 2026-12-22): the seven attributes, the five resists, AC, ATK and the weight,
from your profile, worn items, food and drink, buffs and alternate advancement.
The skills behind AC and ATK are the server's values, as the Skills window shows
them. The program also holds them to a cap of its own for each class and level,
which matters only on a server that lets a skill rise further (labelled departure
`server-skill-values`): EQEmu gives a level 21 Rogue 84 in hand to hand, the
program counts 66.
A **~** marks a number with a part the client can't read, such as an augment in
a worn item. An item you move counts where you put it at once, before the server
has answered, as in the original. A label with two
numbers in one, like Velious's "214/268", has no room for the mark. Green is above what is your own, red below it; what your class adds
to a resist shows green too, and for AC, ATK and the maximum health only buffs
and worn spells count as lent. The weight shown is for
you alone: running goes by the server's own heavier sum. The maximum health is
the server's, and so is the sum behind the maximum mana and endurance, which on
EQEmu can be up to 14 points under Titanium's (labelled departure
`server-resource-maxima`), so that a full bar is full. Tribute items, the leadership abilities
that raise ATK and an item's own growth percentage aren't counted. The server
fights by its own numbers, whatever the window says.

The personal bank appears only while alive and connected near a visible banker.
It exposes the eight classic bank slots and their bags while carried equipment
remains accessible. Leaving range, death or disconnect hides banking; the worker
also rechecks proximity for bank actions. The client's 20-unit range is a local
guard, not a claim about every server's maximum range.

Coin boxes support purse, cursor, personal-bank and give-window moves where the
session offers them. Click to choose an amount, or Shift-click to pick up all;
click another box with coins on the cursor to place/convert them. Shared banking
has no client action yet.

With coins on the cursor and no item there, **Destroy cursor item** destroys
the coins instead on P99 and Titanium EQEmu when the session offers this action.
Other sessions refuse the action. The P99 path awaits an attended check.
As the Titanium program does (read R49-11), it asks first, with the installation's own question, and
an unanswered question closes as a No after 10 seconds. On Yes it destroys the
first kind on the cursor, the most valuable first, in one go. **No**, Escape,
closing inventory, or any change to the cursor's coins cancels it. No answer
comes from the server, so the coins leave the cursor at once. If the server
says the cursor holds more than one kind, the others stay shown there, as the
server still holds them; the program would hide them (checklist 6.512c).
Scripts use the same control and dialog.

On P99 and Titanium EQEmu, release a short left click on the world view
with an ordinary eligible item on the cursor to ask before dropping it.
Visible UI and spawns take precedence. The fallback **Drop cursor item**
button uses the same confirmation. It asks before dropping one
ordinary, verified droppable item or whole stack. The server chooses the
location. The session offers this action by provider because the protocol
has no negotiated drop flag. If the item lacks a verified instance serial
or droppable flag, a click cannot authorize a drop.
A click that drops nothing says why in chat, for example while the server's
answer to your last item move is still awaited.
A known item moved onto the cursor can be dropped after the ordinary
move settles. The cursor attachment clears after enqueue. A definite refusal
before submission restores the unsent cursor presentation. Successful submission
projects local removal so ordinary inventory use can continue; that removal is
not a received item receipt. A nearby object appearing does not identify the
item that left the cursor. A different identified cursor item can be dropped
through the same checks. Use ordinary ground pickup with a known empty cursor.
A drop requires current item and carried coin information. The submission queue
holds conflicting cursor actions until the worker reports its result. Retained
mass keeps movement and fall calculations conservative until received instance
or snapshot data replaces it. An uncertain transport result keeps the item
removed locally and withdraws inventory readiness, without automatic restoration
or retry. If a landing needs weight and the bound is unknown, the client shows
that in chat.
Choose **No**, press Escape or let the 20-second question expire to cancel.
Closing Inventory also cancels a question started by its fallback button.
Typing `/fastdrop on` turns the question off, so the world gesture drops at
once through the same checks and the same one-at-a-time hold.
`/fastdrop off` restores the question, and `/fastdrop never` refuses drops.
The saved original option is `NoSafeDrop`, default 0 for the question,
1 for fast drops, and -1 for refusal. Destroy still asks.

Where the inventory policy supports it, **Destroy cursor item** asks before
destroying the whole cursor item or stack. **No**, Escape, closing inventory,
a new admission or any change to that item cancels the confirmation; other
items changing does not. Place queued cursor items and empty containers first.
A submission removes the item only as a local prediction. It is never retried,
and elapsed time does not confirm destruction. Until a received cursor update or
new inventory snapshot, the original item's weight remains in a conservative
load bound and another destruction is unavailable. Re-entering the world obtains
a fresh inventory snapshot when no such update arrives.

After a move the server has about two seconds to refuse it. **Destroy cursor
item** pressed before it is sure which item the cursor holds waits for that,
then goes on for the item it was pressed for, with its question as usual (none
with Fast Item Destroy on). The press is dropped if that item changes or leaves
the cursor, or if Inventory closes. After five seconds it gives up and says so.

Inventory requests carry the admission and expected item state. Sent moves can
be predicted, but server corrections override them. Contradictory or unsupported
updates can mark inventory stale and stop further moves/autoinventory. If the
server cannot restore a coherent snapshot, reconnect instead of retrying an
uncertain move. No application-level retry silently repeats inventory actions.

On Quarm, submitting an item move does not confirm it: prediction labels and
origins persist until covering authoritative updates or a full snapshot. A
contradiction requires a complete snapshot. Coin moves use a local ledger because ordinary transfers have
no acceptance reply; compare authoritative balances after re-admission when
uncertain, rather than resending a transfer.

### Apply Poison

Right-click a poison (item type 42) in a top-level slot, the cursor included, to apply it, as the Titanium program does it (recording checklist 6.493):

- Without the Apply Poison skill, you are told so and nothing else happens.
- Standing, you sit down. If you still aren't sitting (ducking, lying or feigning), you are told to sit.
- Your poison starts going on, with the program's line. After 10 s seated, the request goes to the server.
- Standing up, or any other posture change before then, stops it with the program's line, and nothing is sent. Zoning drops it without a line.
- A click while one is going on or waiting for the server's answer is ignored, as the program ignores it.
- The server decides whether it takes (class, weapon, level) and removes the poison either way. Its answer prints the program's line for success or failure.

The lines come from your installation's `eqstr_us.txt`: the start, the refusals and the stop in the program's colour 0x111, and the answer in colour 0x10e. A poison inside a bag isn't applied by a right-click, because the program only uses top-level slots this way. Item hotkeys keep their ordinary item use.

The program's wait is effect 234's total in ms, from your buffs (a type-4 record's taken away) and the AAs your class may use at your level, when that isn't 0; worn items don't count (read R49-1f, 6.493b). This client sums the same and tells the session, which then waits that long. Where it can't know the total (a buff whose spell your installation lacks, a formula or bard modifier it doesn't evaluate, an AA not yet described, or a spell that landed without a slot), the wait stays 10 s. A total below 0 never ends the wait, as in the program. The EQMac servers (Quarm, TAKP) take the same flow; that is inferred, because their program isn't read.

## Spells, buffs and the hotbar

The spellbook supports scribing from a cursor scroll, memorizing into eight gems,
and forgetting. Moving book entries and deleting spells are separate capabilities:
P99 offers moving entries but not deleting them; EQEmu, TAKP and Quarm offer
both. On TAKP and Quarm these edits come from each server's source and are not
yet checked live.
When Titanium uses the installed spell table, a cursor scroll with a known
class or level restriction is checked before sending a scribe request.
Whether the official client makes that check locally is unread (inferred,
recording checklist 6.394). Server rules and received book and inventory
updates govern the result.

Select a spell and destination gem to memorize. Left-click a populated gem or
use its binding to cast, and right-click the gem to forget it (a press and
release over the same gem, as the official client is seen to do; its source is
unread, inferred, recording checklist 6.405). Movement and posture changes can
interrupt a cast. The cast timer estimates progress while the server reports
the result. On P99 and Titanium EQEmu, Bards can type `/stopsong` during a
song's cast or while the song is pulsing. The next gem or item can go at once,
as in the original, without waiting for the server to answer the stop. If you
stop a song, sing the same one again within a second and miss a note, the gems
stay held for up to a second longer. Song buffs and gem timers follow the
server's updates. On P99 and Titanium EQEmu, a song with no recast time can
be played again when it stops. Stock Titanium clears shared recovery for Bard
songs. When either server interrupts a Bard's song or cast, its line shows in the
song colour and follows the Bard songs filter, like the song stop line.
While a song is up, using an item's click effect is refused with the official
client's line about stopping the song. Food, drink, poison, books, bags and
item moves still work.

With **Use Items While Singing** on (Options, QoL, off by default), that click
stops the song, uses the item at the target you had when you clicked, and then
sings the same song again at its own target. The song is silent from the stop
until its cast finishes again.
A `/melody` sings the interrupted song again and goes on from there. The song
comes back whether the item works, fails or is interrupted. It stays off if you
press a gem, type `/stopsong` or `/melody`, sit, duck, die or zone first;
standing up again does not bring it back. It also stays off if its gem no longer
holds it. A song
that can't be sung again then, such as one still on its timer, says why as any
gem press does. The option leaves the refusal in place while you sit and for a
song that an item started, since no gem can bring it back.

### Whom a cast is aimed at

On P99 and Titanium EQEmu, gems, songs and clicked items follow the original's
target rules (its cast start, 0x411f3d):

- With nothing targeted, a spell that needs a target is refused with the
  original's line and nothing is sent. It never falls back to you.
- Self, group and caster-centred spells need no target.
- A spell for your pet goes to your pet, whatever you have targeted. Without a
  pet it is refused.
- With yourself targeted, a spell the original won't cast on its caster is
  refused with its line. The spell file marks most of them (field 150); the
  others call temporary pets (effect 152).
- A clicked potion whose spell needs a target goes to you, whatever you have
  targeted.
- Both move your target, as the original does: to the pet, or to no one without
  a pet, and to you for a potion. The server is told, so in a fight on EQEmu
  your swings stop until you target the creature again; auto attack stays on.
- A few rare area spells, most of which EQEmu centres on the caster but refuses
  without a target, still name you when nothing is targeted (labelled departure
  `area-spell-names-caster`).

The Mac-era program's rules are unread, so on TAKP and Quarm a cast with nothing
targeted still goes at you.

On P99 and Titanium EQEmu, a bash from a player, or a kick from a Warrior above
level 54, can also stun you or interrupt your cast or song on your side alone,
as the official client rolls it (read R49-50). Ogres and Oggok citizens are
spared. Nothing is sent, so the server may still finish the cast or keep the
song going. An interrupted song ends with the program's own line and resets the
gems as any song stop does, and an interrupted cast drops the cast bar with no
line. When a stun resist saves you instead, its line shows in the official
client's colour. Your buffs' stun chances and resists count; worn items do not
yet. There is no setting for this.

On P99 and Titanium EQEmu, a Bard can type `/melody` followed by gem numbers,
such as `/melody 1 3 2`, to play those songs in turn, as the official client
does. The first gem is pressed at once. Each time your own gem refreshes after
a song, the client stops the song and presses the next gem, going back to the
first after the last. Every press goes through the same checks as a click, so
a gem on its timer, short of mana or without the target its song needs says why
and the melody moves on at the next refresh. Nothing else moves it, so a melody
whose press was refused with no later refresh stops there, as in the official
client. `/melody` with no numbers clears the list, and
while a song plays it only stops the song. Clicking a gem also clears the
list, whether or not a song is playing. Gems 1 to 8 are taken; the official client also takes 9,
which this client has no gem for, so a 9 is passed over. Elsewhere, and for
other classes, `/melody` does nothing. Scripts can run it as typed, for
example `slash("melody 1 2")`.

Spellbook operations wait for matching answers one at a time. After 30
seconds without a matching reply, the session reports the edit as unconfirmed
and allows edits whose replies it can tell apart. The same edit can go again
about 10 seconds later. An interruption can leave the
client waiting for the session's result on the same admission. Late updates
still change the affected slots as reported by the server. The skinned
spellbook reports a worker timeout as unconfirmed and keeps a pending receipt
across a temporary link interruption in the same admission. A timed-out scribe
holds inventory actions until a received cursor update accounts for the
scroll, or for about 10 seconds more. Deletion confirmation is invalidated when its
selection or admission changes.

Click **Search spells** in the book to filter learned spells by name. The
search ignores case and fills each results page in original book-slot order.
Unknown names are shown as **Spell** followed by the ID and can be found by that
label. Select a result to inspect or memorize it. Clear the search to return
to the previous page and rearrange or delete spells where supported.

Open **Spell sets** next to the book search to manage this character's saved
gem layouts. Enter a name and click **Save current** to store all eight gems.
Use the arrows to choose a set and hover its name to see its slots. Edit the
name field and click **Rename**, or use **Delete** and **Confirm delete** to
remove the saved layout.

**Apply** restores the selected layout one gem change at a time, including
clearing gems saved as empty. The client checks that replacement spells are
learned before starting and follows the usual memorization rules, including
your **Memorize While Standing** setting. Progress counts slots that match the
saved layout. Moving, casting, changing posture, closing the book or clicking
**Cancel apply** stops subsequent requests. The current request may still
finish, and confirmed changes remain in your gems. Death, a transfer and a
temporary link interruption stop apply and keep the panel's selection and
draft until the admission changes. Apply again from your current layout
once the outstanding edit settles.

The 5-by-2 hotbar holds ten actions. Click or use the number bindings to activate
them. Hold a gem, supported item or Actions button to pick up its hotkey, then
place it on a hotbutton. This hotkey cursor is distinct from the EQ item cursor.
Ctrl+number binds the hovered gem/item and Ctrl+Shift+number clears the slot under
the default bindings. Per-character hotbar files retain assignments; compatible
official-client hotbuttons can seed a character's first layout. Item hotbuttons
stay bound to their original item rather than activating a replacement silently.

Spell metadata and icons come from the user's installation. Keep its spell file
matched to the server patch; the client does not receive a general era selector
that chooses among arbitrary spell-file versions. Local spell information is an
input to presentation and validation, not authority over the server.

On P99, a repeated spell can start when its cast time would carry it through the
remaining recast. With a 10-second recast and a 4-second cast, the gem becomes
available 6 seconds after the previous cast completes. Another slot containing
the same spell shares that deadline. An unrelated gem has no global refresh
delay. A pending or active cast and a received linked reuse timer can still
prevent a new request. The server decides whether the cast succeeds.

Stock Titanium uses its own gem and shared recovery clocks. Admission can
restore per-gem timers. The client also decodes Quarm’s saved gem cooldowns.

Buff icons and resource calculations share the core buff tracker: explicit slot
updates/removals take priority over locally inferred unslotted effects. Known
effects can contribute to resource-capacity estimates; unresolved replacements,
unknown modifiers or stale inventory can make those estimates unavailable.
HP/mana/endurance values, maximums and estimates are not interchangeable. A
missing bar percentage can mean a missing reliable denominator. Quarm does not
supply Titanium endurance data.

On Titanium servers offering buff cancellation, right-click a known beneficial
buff in the Effects or Songs window to request removal (the right button is
inferred, recording checklist 6.387). Harmful effects, effects
with unavailable spell data and effects whose server slot is unknown cannot be
cancelled. Right-clicking an effect with no known slot explains this in chat.
A buff stays visible until received state removes it. If the selected
slot changes while the button is held, release cancels the selection. The buff
may expire on its own during a request. With no matching fade, the client
reports the request as unconfirmed. Requests are never retried automatically.
P99 uses the native two-record request for a known server slot. A clear
record with only an empty-slot sentinel cannot identify which buff faded.
The P99 exchange awaits an attended check. Titanium EQEmu uses its
single current-record request.

## Ordinary social commands

The Project 1999 and EQEmu sessions offer `/assist`, `/random`, `/emote`,
`/afk`, `/anon` and `/roleplay`. These commands use the capabilities
reported by the current admission.

- Use `/assist` with a selected entity or `/assist Player` with an exact
  player name. Under a Titanium installation `/assist Name` takes any spawn
  whose name starts with the word, the shortest such name first, without
  changing your target; no match says nothing, and your own name says the
  installed line and sends nothing. `/assist on` and `/assist off` set
  [Attack On Assist](settings.md#attack-on-assist). Wait for the returned selection before using an action that
  depends on it. On P99 an unresolved request holds the next assist until
  its reply or zone entry. A reply that arrives after the five-second local
  selection window can release the hold.
- `/random` rolls from 0 to 100 by default. `/random high` rolls from 0 to
  that endpoint, and `/random low high` uses both. P99 orders the endpoints
  and accepts values from 0 through 32,000. Chat shows received rolls.
- `/emote words` displays a local line after submission. Plain emote text
  must fit in the P99 wire field after escaping. Received emotes arrive in
  chat independently.
- `/afk`, `/anonymous` (also `/anon`) and `/roleplay` toggle presence
  and listing. On P99 only an AFK request prints its requested value.
  Anonymity and roleplay follow the listing received at admission or in
  an appearance update. Chat shows the server's response when it arrives.
  Turn one mode off before enabling the other. Custom away messages and automatic
  tell replies remain outside this feature.

The P99 paths follow Titanium source and await attended checks.

## Surname

`/surname Name` asks the server for a surname, as the Titanium program
asks (read R49-10). It runs these checks in order and sends nothing when
one refuses:

- Under level 20, a line says so.
- `/surname` alone shows its usage. With a surname already set, the
  program asks a different question whose answer hasn't been read yet, so
  this client says that in its own words and sends nothing.
- Words after the command 32 bytes or more long are refused as too long.
  The whole argument is measured, not just the first word (inferred).
- Otherwise the first word, with `'` or `"` quotes taken whole, is cut to
  19 bytes and kept in its case. A question names that exact word for
  10 seconds. Yes sends it and says the request went. No, the time running
  out or the session ending sends nothing.

The server's answer is always shown: a refusal, or the line naming your
new full name. The name tag follows the zone's own last-name update.
Scripts run the same command with `slash("surname Name")` and answer the
question with the confirmation window's buttons, as a player does.

The Mac-era client's `/surname` isn't read yet. Its servers' handlers say
the client refuses under 20 and cuts to 19, as Titanium does, so the same
flow runs there (inferred). Project 1999 also offers the Titanium path, with
attended verification pending. A quoted surname's spaces go as typed.

`/ttell message` sends a tell to your target, as `/tell Name message`
would, and `/whotarget` lists the target's name in the zone's `/who`. On
Titanium servers both follow the original client (read R49-18, recording
checklist 6.528):

- **No words or no target:** `/ttell` says nothing and sends nothing.
- **Which targets take a tell:** the name is the one the server sent. A
  creature's corpse is taken whenever it has a name, as it stands, and the
  server answers for it. Any other target is taken only when its name has
  no `#` and no `_`, and is cut at its apostrophe, so a player's corpse's
  tell goes to its owner. Any other target gets the original's refusal
  line. Most creatures' names have a `_`, so they are refused.
- **Yourself:** a tell that would go to you (your own spawn or your own
  corpse) gets the original's line for that and is not sent.
- **One difference, labelled:** the original counts a creature that dies
  in view as a player's corpse and so refuses it; this client keeps it a
  creature's corpse and sends the tell, which the server then answers.
- **`/whotarget`** lists any target, you included, as a typed `/who` of its
  name would, passing over any words after it. With no target it says
  nothing.

On Mac-era and RoF2 servers, whose clients are unread, a tell goes only to
another player whose name is letters alone, and this client's own lines
answer the rest. Socials and a script's `slash` step may run both.

## Petitions, bug reports and feedback

`/petition words`, `/guidehelp words`, `/bugreport words` (also `/bug`) and
`/feedback words` send a report to the server's staff. A typed line sends
it, whoever types it: the keyboard, a social's line or a script's `slash()`
step, each with the same checks and pace. A button's game command answers
that the client does not take the command that way yet.

On Titanium, the petition behavior and report windows follow read R49-23
(recording checklist 6.511), using the installation's own lines. Typed
bug/feedback routing is this client's own rule:
- `/petition` sends its words and echoes them in the official line. With no
  words it prints the official line for that and sends nothing.
  `/guidehelp` is the same, with its own two lines.
- Where the world turns the petition window on, `/petition` opens it and
  ignores the words, as the official client does.
- Bare or whitespace-only `/bugreport` and `/feedback` open the installed
  skin's bug report and feedback windows. Nonblank text submits a report
  directly; the original client opens the windows and ignores those words
  (labelled departure `report-words-sent`):
  - Opening the bug report fills its three place labels with where you
    stand, each cut to a whole number, and clears its four check boxes and
    the target's name. The place and heading go with the report as shown.
    This client clears it on every open (inferred).
  - **Location** fills the place again. **Target**, checked with a target,
    names it and sends it; with no target it stays unchecked. **Dup**,
    **Crash** and **Flags** go with the report as the official bits.
  - The drop-down picks the category. The official client names the
    categories from its own table; this client lists them in its own
    words, the names the servers use.
  - Click the box to type in it; Enter or Escape gives the keyboard back.
    The box takes up to 1024 bytes, as the official one.
  - **Send** first asks the official question in the skin's confirmation
    dialog, with Yes and No, and the window stays open behind it. Every
    answer sends, and so does the question's own close after 60 seconds.
    It is asked on every Send, unless the installation's `eqclient.ini`
    has `SendSystemInfo=1` under `[Defaults]`; this client reads that
    setting and never writes it.
  - After the answer, an empty box prints the official empty-box line and
    sends nothing. Otherwise it sends, clears the box and prints the
    official sent line once the session says it went. The window closes
    either way.
  - Yes, or `SendSystemInfo=1`, has the official client add your
    processor, video card and driver to the report. This client never
    sends anything about your machine, so the report is the same for
    either answer, and it prints a line of its own saying so
    (labelled departure `no-machine-details`).
  - **Cancel** prints the official cancelled line and closes the window;
    the box keeps its words. A question already up stays up, and its
    answer still sends what the box holds, as the official client does.
  - A second Send while the question is up does nothing (labelled
    departure `one-report-question`: the official client would ask again in
    a second dialog).
  - If you leave the world while the question is up (zoning, camping, a
    disconnect, `/quit`), the question goes away and nothing is sent, as
    with the official client. The official client then still clears the
    box and prints its sent line; this client keeps the words and prints
    no sent line for a report that never went (labelled departure
    `lost-report-kept`).
  - The feedback window's **Send** sends the words with your place and
    heading, clears the box and closes, with no line; empty, it only
    closes. Its **Cancel** clears the box and closes.
  - If the installed skin has no such window, a line says so and points to
    typing the report after the command (the original client always has its windows).

On every server that offers the report:
- A bug report's first word may name its category with a colon, such as
  `/bug pathing: the guard walks into the wall`. A word that names no
  category, one without its colon, or a category with no following body,
  leaves the whole line as the text under Other. For example,
  `/bugreport pathing:` sends `pathing:` as Other. Only a blank literal
  command tail opens the window. Bug reports and feedback carry the player's place and
  heading, and a bug report the selected entity where there is one.
- On Mac-era servers, whose official client is unread, an empty `/petition`
  sends nothing and answers `Use /petition with what to say.`, and
  this client says `Your petition was sent.` or `Your bug report was sent.`
  in its own words.
- One report of a kind is sent at a time: another of the same kind within
  ten seconds is refused with a line asking to wait. Text too long for the
  server's field is refused, never cut.

Project 1999 and stock EQEmu sessions offer all three. Stock EQEmu drops
feedback from both clients. On P99, submission alone cannot confirm
staff receipt or a server response. First public report checks remain
attended. Quarm and TAKP offer petitions and bug reports.

## Social hotbuttons

On first use, the Titanium client settings reader imports named socials from
the character's `[Socials]` section in `<character>_<world>.ini`. It retains
their names, color indices and five line positions. A first-time hotbar import
links social shortcuts to those same entries. Existing social and hotbar files in
the viewer's settings directory take precedence independently. Subsequent edits
stay in the viewer's files. Imported lines use the usual social command checks
when you play the social.

Type `/social set Greet | /pause 10,/say Hello! | /stand` to save a social
with two lines. `/social bind 1 Greet` puts it in slot 1 on the current
hotbar page. Click the named button, press its hotbar key, or type
`/social play Greet`. Use `/social list` to see your names and
`/social show Greet` to see its lines. Set the same name again to edit it,
or use `/social delete Greet`. Editing keeps the same hotbar bindings.
Deleting leaves any existing bindings inactive.

Open **Actions → Socials** to see twelve buttons on each of ten pages.
The arrows wrap between pages 1 and 10. A click runs the named social. Hold
the left button on its name and release over a hotbar slot to place a shortcut.
Empty cells stay blank. The active skin supplies the button colors.

Right-click a populated or empty Actions social button to edit that slot.
Click the name or one of the five command fields to type. Clicking a color
changes the name preview. **Clear** empties the six text fields and keeps
the selected color. **Accept** saves the slot and closes the editor. Accepting
a blank name deletes the slot. Closing the editor discards unsaved changes.
Renaming keeps existing hotbar shortcuts. A newly created social receives
its own binding ID, even when it occupies a previously deleted slot.

Each character can save up to 120 socials. A social has one to five lines.
Separate them with a pipe surrounded by
spaces when you enter them in chat. A standalone `/pause 10` waits one second. On a combined line such
as `/pause 10,/say Hello!`, the command runs first. The pause accepts
1 to 600 tenths of a second. Every action uses the client's ordinary
slash-command checks. For example, use `/sit`, `/stand` or
`/say Hello`. Select the target before starting a social that needs one.
The runner refuses `/target` and `/assist` because their results arrive
after submission. The runner stops on a local
refusal. A delay measures time after dispatch and carries no server result.

One social runs at a time. Use `/social cancel` to stop its remaining
lines. An admission reset or an edit to the running definition also stops
it. The editor accepts ordinary slash actions and pauses. Nested socials,
camp and exit commands are refused. Social definitions and bindings are
saved per exact world and character in this client's settings files. Older
hotbar files supply their ordinary bindings. Recreate and rebind socials
from legacy files to establish the exact profile that owns them.

Lines run a tenth of a second apart, as the original's social runner steps
them. A social or the chat also takes these Titanium commands:

- `/yell` calls for help from the players near you.
- `/cast 1` through `/cast 8` press the corresponding memorized spell gem,
  using the same targeting, readiness and posture checks as its ordinary input.
  Gem 9 remains unsupported in this client.
- `/loot` opens the selected corpse through ordinary looting. It never chooses
  a nearby corpse, loots all items, or closes an already open loot window.
  Extra words are ignored.
- `/stopcast` ends your own cast, or a Bard's song. It's refused while you
  ride a mount or have a buff whose effects the spell data can't name.
- `/doability 1` to `/doability 10` press the Actions window's ability
  buttons: 1 to 6 on the Abilities page, 7 to 10 on the Combat page.
  Unassigned Abilities buttons show their slot number and remain empty until
  you choose a skill. Learning a skill never assigns or reorders those buttons;
  saved choices and Combat defaults are retained.
- `/memspellset 3` or `/memspellset Heal` memorizes a saved spell set, by its
  number in name order or the start of its name. It opens the Spellbook.
- `/hotbutton Name 4 /say Hello` makes a social named Name, or rewrites the
  first line of the one with that name, and puts it on the cursor to drop on
  the hotbar. The number is the button's colour and can be left out.

Where the installed client has no string for a line, the line is in this
client's words, such as "You yell for help." or "Use /doability 1 through
10.".

The pause order follows the [EverQuest social hotbutton guide](https://www.everquest.com/news/imported-eq-enus-51004).

## Chat server channels

On P99 and Titanium EQEmu, the session opens a chat-server link only when the
world actually offers one. These commands use the connected chat link.

- `/join channel` joins a channel. Several can be given with commas, and a
  channel can take a password as `channel:password`.
- `/leave channel` and `/leaveall` leave one channel or all of them. `/leave`
  alone goes to the chat server as it is.
- `/list` lists the channels you are on, and `/list channel` lists who is on
  a channel.
- `/announce` (or `/announce on` and `/announce off`) asks to be told when
  someone joins or leaves a channel. It goes as typed (inferred: the official
  client's handler for it is unread).
- `/1` to `/10` followed by text say it on the channel in that slot. The
  first channel joined is `/1`.
- `/autojoin channel` (with commas and passwords as for `/join`) keeps the
  channels to join each time you log in, and sends nothing now. Each time the
  chat server takes the login, the client says "Autojoining channels: ..."
  and joins them. The list is the one you set here, kept with your character's
  options; else your character's `ChannelAutoJoin` in the official client's
  own file for them (`[ChatManager]`); else `eqclient.ini`'s `[Defaults]`
  one. `NONE`, the official default, joins nothing. This client never writes
  the official client's files. Its lines about the list show each channel's
  name but never a password.
- `/chat words` sends the chat server's own channel words, after a `/` as
  the other commands go (inferred: what the official client sends here is
  only partly read): `join`,
  `leave`, `leaveall`, `list`, `listall`, `announce`, and the owner and
  moderator words (`setowner`, `oplist`, `invite`, `grant`, `moderate`,
  `voice`, `kick`, `password`, `toggleinvites`), which are passed through
  unchecked for the server to judge. Any other word is refused and nothing is
  sent. That includes the chat server's mail, friends and ignore words and
  `set`, which saves the channels joined at login.

Typed lines, socials, hotbuttons and script `slash()` calls share the same
send limits across zones. The client allows up to 10 chat sends in 5 seconds.
Shouts, auctions, out-of-character chat, tells, channel messages and most
channel commands also share a 12-send limit in 60 seconds. When a limit is
reached, the client reports how long to wait. Retry the line after that wait.
Channel and player names from the chat server print without control
characters, so a name can't start an item link.

A line on a channel reads `Name tells channel:2, 'text'`. The slot comes from
the last list of joined channels the server sent. Before any list names the
channel, the line shows the channel's name alone. A member who joins or leaves
reads `Name has entered channel trade.` or `Name has left channel trade.`, and
the chat server's own lines print as it sends them. The client remembers the
joined list across zones, and forgets it when the link ends or you camp.

When the server offers no chat server, or the link has not come up, a command
says "You are not connected to the chat server." and nothing is sent. The
official client says nothing then; the line is this client's, always on. The
link ends after more than 30 seconds in which the chat server sent nothing,
as the official client's does. When the link ends, the chat says "The chat
server link has ended." There is no reconnect: a new link only comes from
the world's next offer.

The commands go to the chat server as the Titanium program sends them (read
R49-12, recording checklist 6.616): `/join`, `/leave`, `/leaveall` and
`/list` as typed, slash and all, and `/N text` as `;N text`. The program
checks nothing else first. Its usage lines are its own text, not its string
table, so the usage lines here are this client's words, in the colour the
program uses for its own. Which of the official client's files for a
character keeps `[ChatManager]` is inferred.

These lines show in the System tab and are not a chat filter of their own.
How the official client prints channel lines, joins and leaves is still
unread (R49-12 b), so those wordings, colours and slot forms are this
client's and are inferred.
Quarm and TAKP open no chat-server link. P99 channel verification remains
pending. A session needs both an endpoint and a connected link.

## Spoken languages

Each chat window speaks a language of its own, chosen with `/language` in that
window. The choice lasts for the session and is never saved, as in the
original. A new session starts every window on the first language your
character knows, the common tongue.

- `/language` says the language the window speaks and its number.
- `/language help` (the installed word) lists the languages your character
  knows, numbered from 1 in the original's order.
- `/language N` chooses the Nth of that list. Any other number, or a word, is
  refused with the installed line.

Every line you send goes out in the active window's language, on every
channel: say, shout, group, tell, out of character and the rest. The servers
turn out-of-character and some other chat back to the common tongue
themselves. The skill sent with a line is your skill in the language less a
quarter of your intoxication, as the original sends it. A game master sends
100. Your intoxication is read from your profile when you zone, so a drink
after zoning isn't counted until the next zone (a known shortfall).

A line heard in another language names it in the place the installed speech
line keeps for a tongue: the installed tag with the language's name when you
know it past 24, or the installed "unknown" tag. Language 0 has no tag. A
heard line is garbled once, as it arrives, as the original garbles it (reads
R49-4 and R49-4b):

- **By the speaker's skill.** Short words may be dropped or said plainer,
  then letters may change. The word list is this client's own, written fresh.
- **By your own skill**, but only where the server turns it on. EQEmu leaves
  it off; TAKP and Quarm turn it on.

Lines from a game master, lines to a game master, broadcast lines and item
links are never changed. Neither are your own lines (inferred).

While you are AFK, a tell gets the installed away reply back, in your window's
language, unless the tell is itself an away reply. A sender on your ignore
list gets none.

## Item links in chat

Our Titanium chat shortcut, Ctrl+right-click, inserts the displayed item into
the chat draft. The selected item supplies the link metadata, including while
an item move is pending. Items with incomplete or unsupported link metadata
can still be linked by forwarding a received tag.

Shift-click a received item link retained in chat to add it at the caret in the
current draft. A regular click opens item details. A cached definition for the
same link can open while another inspection is waiting for a reply. Left, Right, Home and
End move the caret. Backspace or Delete removes the whole link when it meets
one. Choose a chat tab or use a channel command such as `/auction` or
`/tell Name` before sending. Item links belong in the message, after the
channel and any recipient. The client keeps the draft if the routed
message would exceed the chat limit, including EQEmu's link expansion.

Forwarding preserves the received link body. A link copied as plain clipboard
text remains plain text. Retained links and drafts can follow a known world
and character through zoning on the same connection and dialect. When that
scope ends, the draft keeps its text and link labels as plain text.

## Targeting and interaction

Click a rendered entity to target it, or press F1 for yourself. On Titanium
servers Tab swaps between yourself and your last target: from another target it
selects you, and from yourself it goes back to the one Tab last left, not one
you left with F1 or a click. With no target it selects you. **Target Next** and
**Target Previous** cycle the nearby rendered set. They have no default key on
Titanium; on Mac-era servers Tab is Target Next. Escape clears the target after
higher-priority UI actions. The target panel shows identity and known HP. The
map's explicit Target button shares these checks; selecting alone does not
attack or cast.

Titanium See Invisible can reveal an ordinary invisible player or NPC when
the worker knows the effect and the spawn's appearance. Unclassified
invisibility values remain hidden. Titanium zones without a sky are lit as the
original lights them: by each vertex's baked light, the zone's ambient, the sun
where the zone follows the time of day, and nearby carried lights.
Characters there take the zone's lamps too (see [Zone lighting](zone-lighting.md)).
Known race and buff effects can change low-light vision. **See the World Clearly** and **Show Invisible Entities** are local
presentation settings.

On Titanium EQEmu and Project 1999, received server popups show the supplied
button layout and expiration. A supported response submits the selected reply.
An expired or replaced dialog cannot be answered. Right-click a nearby player
to see the received equipment names, icons and note (see
[Controls](controls.md)).
An unanswered inspection holds the next request to the same player for up
to five seconds (inferred, recording checklist 6.400).
Automatic inspection replies use the known inspect note from the installed
character settings when available. Note import reads profiles up to 256 KiB.

Considering, hailing, auto-attack and class abilities use the target and session
rules. Loot lists received corpse contents; Loot all takes items sequentially.
The original has no such button, so this client adds it to the skin's loot
window, above **Done** where the items scroll and below it elsewhere.
On Titanium servers a click on a NO DROP item asks before looting it, as the
original does, unless the corpse is your own. `/lootnodrop always` always asks
(the default when the installed `eqclient.ini` keeps no `LootNoDrop`),
`/lootnodrop sometimes` asks only about items your class or race can't use,
and `/lootnodrop never` never asks. The installed client's own words for
these choices work too. A question left unanswered for 20 seconds loots
nothing. Loot all leaves an item that would ask for its own click, and says so
in chat.
Merchants support selection and buy/sell requests. Giving to NPCs and trading
with players have separate interaction state; a trade is not complete merely
because its window opened. Ground pickups and doors use reach checks. World
tradeskill containers and combines exist where `Tradeskills` is offered, rather
than being universally unsupported.

Titanium Paladins and Shadow Knights can use Lay on Hands or Harm Touch
from the first Combat ability button in Actions. Bind the button to the
hotbar the same way as a skill, or use `/layonhands` or `/harmtouch`.
Select the target first. Paladins can select themselves for Lay on Hands.
Sending starts a local recovery estimate, which the hotbar labels separately
from received profile recovery. The stock EQEmu estimate uses its 4,300-second
constants. Project 1999 uses a 72-minute local estimate, inferred (recording
checklist 6.399) from classic daily reuse and a P99 player's report of a Harm
Touch wait over 70 minutes; it is not a cited P99 value.
A valid ability-slot recovery from a profile replaces the estimate. The
client also preserves Titanium's ten-second button hold (`eqgame.exe`
0x411f3d). The server decides the cast result and actual reuse.
[Stock EQEmu timer constants](https://github.com/EQEmu/EQEmu/blob/4aceae18b94ffaafc08e2b17bc41cd72c77f795d/common/features.h)
[Classic Lay on Hands discussion](https://groups.google.com/g/alt.games.everquest/c/5NdS-bggNek)
[P99 player timing report](https://www.project1999.com/forums/archive/index.php/t-221620.html)

Titanium Warriors can use Evasive at level 52 and Defensive at level 55
when the server lists the discipline as learned. Both act on yourself and
share one reuse group. Use the Combat page buttons, bind them to the hotbar,
or type `/discipline evasive` or `/discipline defensive`. The hotbar shows
received recovery and active discipline slot changes. A named fade ends
the matching observed discipline. An explicit empty replacement of
Titanium slot 37 also clears it (`eqgame.exe` 0x45f095). The one-second
duplicate guard is local. An unreported timer remains unknown. EQEmu's
positive-reuse activation sends a timer. Post-use timer delivery on Project
1999 awaits wire verification. This client places these actions on its
Combat page. Titanium dispatches the class ability at `eqgame.exe`
0x41f4a0 and the named discipline through 0x46fc1b and 0x4bb39d.
[EQEmu discipline timer](https://github.com/EQEmu/EQEmu/blob/4aceae18b94ffaafc08e2b17bc41cd72c77f795d/zone/effects.cpp#L856-L885)
[Titanium buff slot limits](https://github.com/EQEmu/EQEmu/blob/master/common/patches/titanium_limits.h)

P99 takes disciplines by name instead (not yet checked there). `/discipline`
and a word uses the first spell in the spell file whose name the word begins,
that costs no mana and that your class gets, always on yourself. Quote marks
hold several words, and every word of the usage line works. The Combat
Abilities window and its hotkeys do the same with their discipline's name.
Your level is checked here and the rest by the server, so a row dimmed by its
timer can still be pressed. If the server lists no disciplines, the window
shows the ones from your class's usage line that you have the level for.
`/discipline` alone shows that line and asks the server when you can use one
next. P99 has no `/shield`: the chat says so, and nothing is sent.

For a single Titanium ranged attack, equip a bow and arrows or a throwing
weapon and select a target. Click Ranged Attack in Actions or type `/ranged`.
The Actions control can be bound to the hotbar. The request checks the current
target, loadout, reach and local recovery. Recovery uses the current weapon's
delay and the first confirmed eligible quiver in general inventory for a bow.
Haste and slow are outside this local estimate. Damage and projectile
consumption appear when reported by the server.

Received arrows and thrown items can appear briefly in flight if both actors
are known and the installed files contain the item model named by the server.
The visual follows an estimated straight path, usually for 0.12 to 1.4 seconds.
Native flight angles, arcs and timing remain unverified. This first set
covers item flights. A despawn, replacement or zone transition ends the visual.

With Titanium, Buy and Sell open the existing quantity picker when more than
one unit is available; a single unit goes directly through the same checked
submission. The picker starts at one and is bounded by the received stack,
stock and known purse. The selected name and quote follow its count. Cancel,
closing the merchant or changing its catalog, inventory or admission discards
the selection. Only one merchant action can be pending. An action unanswered
for 3 seconds shows an unknown outcome and leaves the purse unknown until the
server answers after all, states the coins, or stays silent for about 10 seconds
more, which means that it refused. The window lets another trade go meanwhile,
but not the same one. It is never retried automatically.

Selecting a carried item for a merchant keeps its inventory square highlighted
when the pointer leaves. Titanium shows its local sale quote before submission;
its listed buy prices are already rated. A matching received sale produces the
native sale line after the result arrives, even if the item has already left the
inventory display. The line does not spend or credit coins itself. Missing base
metadata or unretained augment prices remain unknown.

On Titanium EQEmu and P99, supported resurrection and translocate offers open
a Yes or No dialog.
An answer applies to the displayed offer. If the question changes while a
button is held, release and click again to answer the replacement. The dialog
closes on death, a zone transfer or a lost connection, and an offer left
unanswered past the session's deadline is declined for you. The server's
movement and recovery messages determine what follows a Yes. On P99 a
named translocate completion must match the accepted offer. A wire-identical
prompt already issued during the same zone visit stays withheld. Bind
translocates need an explicit server-directed destination. Attended P99
verification is pending.

Interact with an in-reach guildmaster of your class to open Training. Ordinary
skills and languages share its list. Language rows use received proficiency
and the same estimated price formula as skills. EQEmu permits language IDs
0..25 up to proficiency 100 when the current offer enables the language;
P99 follows Titanium's racial level table and
class exceptions. Native race/class/level rules do not restrict EQEmu's separate
server policy. Unknown proficiency stays blank and cannot be practiced.

On P99, select a skill or language from the received Training list and press
Train. Following Titanium, an accepted local submission spends one practice
point and its local price immediately. An ordinary skill already above zero
increments locally; first skills and languages wait for received values.
Native press-time and received skill-up lines remain distinct. Received
updates replace local values and never spend again; absolute point/coin news
or a new profile replaces projected balances. These projections are not server
receipts. Further practice and reopening the same guildmaster work without
zoning while normal eligibility, points and coins permit. Done closes the
window; a fresh offer reopens it, including between-frame close/reopen. Skin
reloads rebuild the view from the same model rather than refunding or spending
points. Gameplay validation of this change remains separate from unit/CI checks.

EQEmu retains its existing point and purse projection after a matching received
skill or language increase. The update contains no point or cost receipt;
re-entering the zone supplies fresh profile balances for verification. A
practice left unanswered for 5 seconds keeps its point and its cost back from
other practices for about 10 seconds more, and the balances shown stay as they
are. A guildmaster who doesn't answer can be asked again after 5 seconds.
Silence never reports success.

Grouping, raids, pets, training, reading and consent dialogs have separate
capabilities by server. Pet Info can hold an early buff snapshot while the
spawn table identifies your pet. It keeps an unresolved snapshot for up to one
second from local receipt. It shows buffs once there is one living
owned pet with the matching spawn ID. A despawn, replacement, death or
ownership conflict invalidates the old snapshot for that ID.

Camp uses timed preparation and acknowledgement where offered. The local
`--demo-trade` mode previews loot, merchant and trade UI.
See the [policy matrix](../SUPPORT.md).

Your own jump's pose follows local velocity at the point being drawn. A
moving jump briefly uses its moving-rise clip, returns to the walk/run near
the apex, and uses the fall clip on a sufficiently fast descent. A jump
from still uses a different rise clip and thresholds. This changes only
presentation; movement, jump requests and endurance actions are unchanged.
The Titanium selector is read; EqMac and RoF2 follow it provisionally. See
[own jump animation](own-jump-animation.md) for the rules and remaining reads.

A boat carries whoever stands or jumps over its deck. As in the Titanium
program, the floor under the feet links the player to the boat however far
down it is, so a jump on a moving ferry comes down on the deck where it
left. Walking off its floor, despawn or unavailable geometry ends your
link. The nearby update radius does not cap it. Other players and NPCs
on a moving boat are drawn moving with its deck between their reports,
by their own motion across it, and one moving only up or down plays its
jump or fall, with the same unbounded floor link (read R49-27, recording
checklist 6.611).

On P99 and EQEmu, take a race-141 boat you stand on by right-clicking it, as the
Titanium program does; right-click it again to let it go. A right-click on a
boat you are not standing on does nothing, and considers nothing. `/boat
acquire` and `/boat release` are this client's own shortcut to the same
request, and a script's `interact` step on the boat makes it too. Both need
the current accepted floor link to identify the vessel.
An acquire remains pending until its unambiguous server echo. An unresolved
same-ID acquisition needs a release echo before retrying; completed ordered
releases permit ordinary reacquisition. A late acquire cannot undo release
intent or timeout. Walking off requests release. P99 acquire/release still
needs attended validation. EQMac boat control is unavailable. Steering and
control across zone admissions remain unsupported.

## Read-only Bazaar search

On supported Titanium sessions, `/bazaar` opens the search form and Alt+A
toggles it. Opening and closing send nothing. Choose a criterion, then Query;
Welcome explicitly requests received counts. The form uses installed skin
controls, with a fallback if none is available. Item requests, Find Trader,
browsing and transactions are not supported by this form.

The default maximum price is **no limit**, which differs from Titanium's stock
Reset value; default maximum level is 70. Empty or zero price fields mean no
bound. Explicit whole-platinum bounds must be at most 4,294,967; received result
prices keep their exact copper. Clearing level bounds uses 1–100. Reset changes
only the form, and Refresh Traders only rebuilds local choices from received
trader signs.

Query works only while you are in the Bazaar, on a server that offers the
search, and an empty Bazaar just finds nothing. When Query or Welcome can't be
sent, it is greyed out and a press says why in the chat. Subsequent queries
wait for received completion and at least three seconds. An incomplete
ten-second wait discards partial rows and allows an explicit retry. It does not claim success or retry itself.
Stock EQEmu servers offer the search; P99 does not.

## Zone music and ambient sound

Each zone plays its own ambient sounds near you, such as water, wind and
birds, by day or night, and the music of the region you stand in, which
fades when you leave it. The ambient sounds follow the original program's
reading of the zone's files (item 6.503, read R49-7 first pass and its
engine follow-up), and so does the music: the smallest region you stand in
plays its track, by day or night, and a change fades the old track out.
Zone region music uses a SoundFont you name. See
[Display and audio](settings.md#display-and-audio) for it and the sound
options. `/combatmusic` turns combat music on or off and keeps the choice.
On Titanium, auto-attack plays the installation's combat theme and yields
to zone music when auto-attack ends.

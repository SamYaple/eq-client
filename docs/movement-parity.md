# Movement parity

`[R]` identifies a static program read. `[I]` identifies an inference or
offline comparison. Offline results do not establish live compatibility.

## Which physics moves the player

The swim frame, the surface run and the ground frame each follow the program's
own motion. The ordinary path takes every frame that none of them may.
`State` in `crates/eq-client-core/src/movement/physics.rs` is the one table of
which state (stunned, on a lift, jumping and so on) rules out which of them. A
new state is a new row there.

[I] The program has one owner and never hands a player over. Where a player on
the move leaves the ground frame (a jump, a ledge, the water's edge), the
ordinary path goes on from the place they are shown, a frame at a time, and
tells the session every 100 ms, or 50 ms after a jump and at the water's edge
(`crates/eq-client-movement/src/stride.rs`). The ground frame takes a player
who runs on back on the frame after such a word, answered or not, from the
place it told and at the speed they had. After a sample of the ordinary path
itself (a jump from standing, a step off a lift) it does so once that sample is
drawn, a quarter of a second later at most. A new speed changes nothing of
this: the next frame goes toward it as the program's does. The states
`Physics::Stride` rules out, such as a follow or a script's route, still start
from the place the session has. The first stroke in water and the first step on
a boat's deck take a cycle of their own; the body is drawn slower into its
place meanwhile, for up to about 0.2 s. A run with a strafe goes faster than
the run, so a jump out of one waits a frame or two with its word, and slows to
half for that time.

[R] Gravity acts on a walk on every frame, and only the floor under the body
stops it (`0x4c0391`, `0x48b6c5`). The body is on the ground while its feet,
moved by the speed they fall at, are within 0.501 of that floor (`0x48a2f4`).
The ground frame does the same, so a player running downhill comes down a
little behind the floor and stays on the ground frame. On a slope so steep
that the feet leave that reach, or over a ledge, the player falls by the
ordinary path. The ordinary path moves the body down once in 50 ms.

The program stands the feet on a floor over them at once, however far that is
(`0x48b6c5`), and it looks for the floor from the raised body. A wall that
leans back, as a tent's does, is met from its front only, so a body goes out
through it from behind; once the middle has passed it, the wall is a floor up
to five units over the feet. No read shows a limit on how steep a floor may
be. The session takes a rise only by the walk's reach in 50 ms, so the client
climbs the rest in the frames after (`VerticalPhysics::most_rise`). It is the
same wherever a floor is that far up, a server's placement included.

[I] A crossing can keep the old zone's height and put the player under
the new ground. The original searches down from the body on entry
(`0x479e37`, `0x48a0fc`). We have yet to see the result in the original
at the crossing into East Commonlands.

Labelled departure `zone-entry-ground`. If the player arrives below the
underworld limit, the usual check for a return to the safe point takes
precedence. Otherwise, once the falling body and collision are ready,
a Titanium zone entry takes a floor below
even if an upper storey is nearer. A floor below the zone's underworld
height would send the player to the safe point, so it does not count.
Without that height, every floor below counts. Where none counts, try
the first ground directly above, unless a ceiling blocks it. The usual
body sweep, room check and rise per step still apply. A stopped rise ends
the attempt. A change of speed or a server update that repeats the current
position keeps the unfinished climb. On Titanium the first position
update can give the entry in signed eighths. We also accept that one
point if all three coordinates are the entry cut toward zero to eighths
and the player is still there. A different point, however close, ends
the entry. Later updates must repeat the current position exactly.
Rest, swimming and flight spend the entry too. A later fall or a move
inside the zone cannot start this search.

When the first step after loading leads onto flat ground, the client has
no previous send time for that step. It uses the longest interval the
session counts (250 ms) to bound the speed carried into ground movement.
The first step still covers at most 100 ms of input.

Kept departure: where a door overhead leaves no room for that rise, the body
would hang between the two. The program's ceiling probe skips doors (`0x42d123`,
`0x42cf5c`), and its sweep doesn't, so by the read it takes such a step. [I]
Nobody has tried it in the original. Ours came to rest there under the lift
platforms that a server hangs over Greater Faydark's orc tents, and neither the
way on nor the way back had room. Such a floor doesn't lift the body: it goes on
over the floor at its feet. Where there is none, the step is refused, as one
without headroom is.

Only doors count there, with lifts and platforms. The edge of one of the zone's
upright walls over a stair is in the sphere's way up too, and the program's
ceiling probe finds no ceiling in it: the body rises past it.

A zone file gives the space inside its solids no region. A step up a stair cuts
through the corner of the tread, so a point in no region says nothing against
the ground frame; only water or lava on the way does. A zone that marks none is
dry throughout.

A step that ends in no region is refused. The program asks about the point the
body was swept to, with the step's lift still on, and takes the lift off after
that (`0x48b1a5`, `0x48b390`). So a body can lean on an edge with its origin a
little inside the solid, and there it is dry (`0x43a292`).

A player who rests stays where they are, by the same test the ordinary path
rests by: their own next step would leave them there. Where faces meet on a
slope, the floor found from one frame to the next differs by a hair.

A step ends where it meets a zone line, on either path, and the player waits
there until the session has the place. The crossing is asked for from it: the
session refuses one from a place the player has gone on from. The line is
looked at once a frame, before anything moves the player, so it does not
matter which path does. A teleport pad is a zone line too. A line in the water
may mark no water of its own. A stroke ends at the water's edge, but goes on
into such a line, as the program swims from any region into the next.

No frame, on foot or in the water, goes further across than its own speed takes
it. A wall the body touches turns a move aside, a fall or a swimmer's sinking
included, and can make more way across of it than the player had. The session
counts that as speed, so the rest is left to the next frames.

The renderer's debug log says what moves the player and why, whenever that
changes and at most once a second: `RUST_LOG=eq_client_render::motion::physics=debug`.

Window focus does not matter to any of this, and nothing may change when it is
lost except obvious cues that ask for attention. While a text field has the
keyboard the movement keys are not read, but autorun, a follow, a fall and a
swimmer's drift go on by the same physics.

[R] Opening the chat line latches the run and the turn whose keys are down, in
the word that holds autorun (`0x494051`, `0x4630fc`, `[0x923860]`): forward or
back, a turn either way, and a strafe under way in place of the turn. They go on
with no key held, as if it were. A forward or back press ends the whole latch if
it runs the player, and a turn press if it turns or strafes them; the autorun key
and a change of posture always do. A release, a strafe key and closing the line
do not. Here the latch is `ChoiceControls::latched`, and `frame::autorun` is the
rule. A held turn replaces an autorun there; here autorun goes on under it
(labelled departure `chat-keeps-autorun`).

## 6.670 — ordinary ground movement and release glide

[R] Titanium samples input before its motion step. On release it clears
Forward immediately, while owned horizontal velocity decays by 0.625 per
frame; input contributes 0.8 while held (`eqgame.exe` `0x4a1d74`,
`0x4bfe0f`). The following pass's ordinary report block samples current
position and velocity, subject to its existing more-than-280 ms gate
(`0x4aba14`). A gated start and stop can coalesce. There is no special final
endpoint or stop report.

[R] The ordinary own report passes the spawn's stored coordinate block at
`+0x30` to `0x465244` (`0x4ac561`–`0x4ac565`). That packer copies its
`+0`, `+4` and `+8` coordinates at `0x465279`, `0x465287` and `0x465293`;
it does not add velocity or a future time to those positions. The handoff
is `0x4ac5f0`, before the next input call at `0x4ac9cd`. Thus this is the
stored position left by completed motion, not a projected endpoint. The
executable instruction bytes were checked independently of the decompile.

The client owns these completed frames separately from local admission. It
shows each collision-resolved step immediately, tells the session of it as soon
as it is over, so that no frame, however long, is too old by the time it is
told, and never replays an admitted prefix. Local refusal or server placement retires prediction. A refusal keeps
the existing mouse heading; a genuine placement retains its existing reset
semantics. A handback to an owner that starts from the session's place waits
for a genuinely admitted prefix rather than rewinding accepted movement or
catching up missing time.

[I] An unchanged docked-carrier handover uses ordinary, guard-checked
completed observations at 50 ms local spacing. It retains genuine floor
support and does not wait for an earlier result before queuing another
observation. This changes no network report timer. In the normal-dispatch
60 Hz replay with zero or six frames of delayed receipts, horizontal
display lead is at most 2.489 units at 29.8667 units/s; the stricter tested
bound is 100 ms of calibrated travel. The three-dimensional deck-step
lead is tested separately against the existing 150 ms physics frame cap.
Their prediction alone grants no packet position or movement authority;
each reported point is separately checked. The existing 250 ms uncertainty
timeout still handles a stalled worker or result stream.

Each processed observation equals its recorded rendered waypoint. While
input continues, the live display has already advanced one more frame;
that residual is not reported as zero. The current display and accepted
position settle to the same point after the actual stopped prefix is
processed. A 150 ms frame cap is distinct from one 16.667 ms render frame.

Send-boundary checks use a separate guarded session and recorded completed
render waypoints. They distinguish a timer release of already committed
motion from a prepared, guard-checked send: the actual sender commits that
transaction only after its send callback succeeds. The pre-call committed
position is recorded separately; an unchecked queued proposal is never
substituted for acceptance.

[I] The host's precise observed frame duration replaces the native whole-ms
clock. Input is normalized to the existing independently calibrated steady
speed; the 150 ms cap, movement guard and packet pacing remain unchanged.
The per-move stationary-delta test is not inferred from distance.

**Current scope.** Running, walking, backing up, strafing and their diagonals,
on positively known, static, dry geometry with ordinary grounded support.
`GroundMotion` in `eq-client-core` takes where the keys push the player as one
vector, so every way goes by the same step, up slopes and risers too, with the
existing Titanium walking body physics and body-specific reach.

- [R] The steady speeds are the granted ones. The sideways part of a diagonal
  is half the base speed, and the way ahead keeps its own; nothing is
  normalized to one length.
- [R] Of two keys held against each other the one read last counts: the right
  strafe key over the left, and Back over Forward and autorun (`0x4a1d74`).
- [R] In the program a frame that turns the player, by key or by mouse, takes
  no sidestep while they go forward or back (`0x4bfe0f`). This client departs
  from that on purpose (labelled departure `strafe-through-turns`): a strafe
  goes on at its own speed through any turn, alone or with forward, back or
  autorun, from the player's keys or a script, and on the ordinary path as on
  the ground frames. A diagonal of the ordinary path tells the heading it has just turned to as it is, as the mouse's
  headings are told, because the session measures both of its parts by one
  heading. A generation without such headings goes straight until the turn
  ends.
- [R] With no forward or back input, each axis of the velocity is dropped once
  it is under 0.01, after the input is added. That holds for a strafe alone.
- [R] A ducked player goes by the same step: half the walk ahead and back and half
  the strafe alone, while a diagonal's sidestep keeps its own (`0x4a1d74`).
  Each frame is checked against the ducked body's room, and one that goes tests
  the return from a duck the client took itself, as each move does in the
  program (`0x48bd31..0x48be35`).
- [I] A wall the body overlaps pushes it off on top of its own step
  (`EQGraphicsDX9.dll` `0x1018f80d`). The session lets no frame go further
  across than its speed, so the ground frame goes that far and leaves the rest
  of the push to the next frames.
- [R] A jump asks only for forward input, so out of a strafe alone it crouches
  first as from rest (`0x4aca17..0x4acbd3`), and backing up cancels it.
- [I] The program does not turn the player for a mouse move that is almost all
  up or down (sideways under a fifth of it). Ours turns by the sideways part.

Per-sample rise/drop budgets are checked against both the received basis and
every posted observation that could already have been admitted, without assuming
acceptance. Unsupported edges, moving support, water,
flight, a jump and its crouch, boosted run, routes, follow and melee
positioning's own steps retain their existing paths. Only a run goes over the bridge onto a deck
below; the other ways hand over there. Slippery-region friction is not
separately modeled. Zero vertical wire velocity at this horizontal-only seam is
inferred, not a native slope-velocity claim.

Uncertain or moving
support still uses the admitted-prefix handback above; a static riser replay
does not establish a moving-carrier transfer.

Native dry frames retain the ordinary headroom rule. A starting origin or
candidate refused by the existing probe hands back to the ordinary posture
controller before that candidate is drawn or submitted. The standing scale,
mount terms, zone exceptions, probe lift and linked-carrier suppression are
shared with the ordinary path; this adds no new ceiling margin or duck rule.

[R] Key-command handler `0x4619cd` writes the forward state; input `0x4a1d74`
reads it once per frame, before `0x445243` calls `0x4bfe0f` and `0x48ba76`.
A held state observed in several frames can therefore move before a 100 ms
legacy sample opportunity. [I] A complete press/release handled before any
input pass is expected to read up, but the original handler's possible latch
remains unread. This producer conservatively uses current held state only;
it does not manufacture a frame from an unobserved press edge. An observed
60 ms pulse and an unobserved same-pass tap are separate cases.

Offline release/re-press and whole-ms-reference comparisons are distinct
from gameplay validation. The native target includes a short decreasing
glide after release; an instant stop is not the selected behavior. The local
look remains required before merge, and the first public-server movement
check is attended.

### Movement report boundaries

Each script `report` captures its scene state, then queues one read-only
`MovementPacketSnapshot` command for the same admission. Its movement report
is logged when that worker answer arrives, joining the original scene to
`movement_packets.sent`, the count of successful player-position application
packet submissions to transport in that worker attempt. An accepted local
proposal or `MotionSent` receipt is not a packet count; socket delivery and
server acceptance are not established by this counter.

The report carries the typed `run_id`, admission, request identity, worker
wall-clock coordinate and monotonic scene/worker milliseconds relative to
this client's first report request, plus the scene-to-worker interval. The scene and
worker observations are separate boundaries; input may run between them.
Compare two counts only within the same run and admission, using the two
worker monotonic boundaries for elapsed time; wall-clock time is only a log
coordinate. No periodic polling, movement send,
timer reset or forced final update is introduced. Unavailable/full/ended
requests report a null count, never a guessed zero. Pending reports are
bounded and discarded as unavailable on an admission reset; late or duplicate
answers cannot relabel a new report.

## 6.660 — ship rigging, sail and rail as walking walls

[R] Titanium's ordinary walking move (`eqgame.exe` `0x48acef`) uses object
filter `0x42cf6e`, which skips NPC spawns before testing their faces. The
ship is therefore not a lateral body wall; floor filter `0x42d05f` retains
it. Ordinary boarding uses actor `+0x158`; it does not set `+0x160`,
the mount/rider link managed by `0x483958`. Walking off the deck edge is
expected once floor support ends.

[R] The ceiling probe (`0x43a0a0`) uses `0x42d123` and `0x42cf5c`, which
also admit the NPC carrier and its down-facing faces. Unlike the floor
filter, these do not exclude mount/rider links. They exclude doors,
collision-mode-2 objects and one model identity; the identity being the
own model is [I]. This carrier change does not add those general ceiling
rules to the client's other object classes.

Titanium applies the same lateral filter during an on-foot jump or fall.
The downward floor query includes NPC carrier faces, so a rider can land
on a deck or rigging. An unsupported back face cannot hold the rider in
the air. Rising bodies still test overhead geometry. Viewing rays,
voluntary flight, doors, placements and carriers of other received kinds
keep their existing collision rules.

[R] The separate upward ceiling query starts at the actor origin, so low
rigging below that origin does not become a wall again. [I] Its radius and
top retain the client's body estimates and authored facing; the shape
remains an approximation. The collider and
drawing share the current rest pose and rigid carrier transform. Native
membership of every authored face, and animated rigging
floor poses, remain unconfirmed. Rope or sail support still depends on
floor winding and step reach. EqMac and RoF2 retain their previous behavior;
the Titanium walking rule has not been read for those programs. A local
ride remains the before-merge visual check; the first public-server ferry
check requires attended validation.

## 6.676 — the view after a move within the zone

[R] Titanium's trailing view uses the actor's current heading on each update
(`eqgame.exe` `0x56fea2`–`0x56ff0e`). The same-zone placement route writes
the received heading, but this does not establish a universal reset of native
user-view offsets.

[I] Whatever moves the player within the zone and sets their facing, a server
placement, a local pad or the return to the safe point, turns the view with
them in one place. First person looks the way they now face, also after an
earlier look aside. A perspective chase orbit is carried relative to the last
rendered actor facing, preserving deliberate orbit, pitch and zoom. The stored
return-to-chase orbit follows while detached; the detached world transform
stays put. A pad's completion settles only the height and turns no view.
Orthographic and custom projection policies, local movement receipts and
zone-entry behavior are unchanged.

## 6.657 — jump arc at the assumed frame rate

[R] `eqgame.exe` `0x4bfe0f`, called from `0x445243`, scales gravity and travel
by elapsed time but applies the 0.99 air factor once per rendered frame.

[I, harness] At 60 frames per second, the client's physical apex is 5.245
units against 5.243 for the read's operation order; both are unsupported
for 500 ms. This matches the assumed 60 fps arc without changing launch
strength or gravity. At 30 and 100 fps the read's apex is 5.169 and 5.046,
while the client stays at 5.245: a labelled frame-rate difference, up to
0.2 units in these rows. Drawn and reported sampling remain separate from
this physical arc comparison.

## A jump off a slope

[R] `eqgame.exe` lets a moving jump go (`0x4ac9f3`-`0x4acb3d`) by its test for
a walk on the ground (`0x48a2f4`): the feet, moved by the speed they fall at,
within 0.501 of the floor. It asks on every frame, after that frame's gravity
(`0x4c0391`), so a run downhill passes nearly always.

[I] On the ordinary path the client's body falls once in 50 ms, and a run
downhill is over its floor by all the ground fell away since. `AirborneController::near_floor` therefore
asks the program's question of the feet and the speed that the step ends with.
Difference: a floor more than 2 units under the feet never counts, and a fall
under way ends on the floor before the jump, at its full harm. The program has
no such limit and adds the jump to the speed of the fall.

## 6.657 and 6.659 — drawn and recorded jump positions

Ordinary unsupported dry samples retain their collision-resolved position
slices with the same relative times as the local velocity/pose snapshots.
Drawing follows those vertices instead of the single chord to the last
endpoint. Queued samples keep their own paths; refusal/reset discards them.
Clipped zone-line, water, flight and moving-support samples keep their existing
paths. The release translation cursor cannot accelerate an airborne path.

The same bounded actor-origin trace accompanies the ordinary movement request.
After the existing endpoint guard accepts it, the session checks its anchors,
span and vertices against the proposal's existing budgets. Accepted cause-1
history frames sample the trace on the existing counter clock. No higher arc,
extra airborne hold, packet cause, update counter rate or extra apex update is
introduced. The final actor position, `0x14cb` packet fields and eligibility
gate stay unchanged; `0x6a1b` frame positions and duplicate suppression may
change because the missing intermediate positions are now present. A transport
failure or rejected request commits neither movement nor its path.

[R] Native motion runs once per rendered frame using whole elapsed milliseconds,
with per-step drag and a capped timestep; this does not establish a fixed
native 60 Hz tick. [I] The current port still groups airborne physics in 50 ms
steps with three assumed damping frames. This change records/draws that existing
trajectory; it does not change launch, gravity or the shared controller.

## 6.666 — grouped-clock diagnostic retained

[I, offline diagnostic] Three 1/60-second dry slices produced a 0.000424-unit
horizontal lead over the per-slice reference. A separate steep-exit handoff
after a 217 ms prefix produced a 1.7815865-unit endpoint 3D displacement over
the following 100 ms, versus a 1.5383435-unit continuous checked path. The
approximately 0.24324-unit difference is mostly vertical; it is not a measured
standing-jump height or complete-jump result. The endpoint-versus-full-path
metric distinction and inferred reference rate matter. Neither short interval
alone establishes a whole-move tolerance result. These are known controller
diagnostics; presentation/history changes do not tune or conceal them.

## H2 — fall start across a same-zone pad

[R] Pad placement keeps actor `+0x4c`, the fall-start height; landing clears
it (`eqgame.exe` `0x48aaa6`, `0x48b6c5`). The client keeps the old peak through
placement and clears it when the first-step landing is consumed. A floor
at or below the soles keeps the previous fall until an actual landing. This
matches the original; no new jump or fall-height adjustment is implied.

## 6.664 — door types 50 and 51

[R] Walking object filter `eqgame.exe` `0x42cf6e` skips door types 50 and 51.
Difference: the client's current Titanium door classification keeps their
walls. This remains a separate gap; the carrier filter does not change
doors or lifts.

## Ladders

**[R]** An object whose model's name starts with `LADDER` is a ladder
(`eqgame.exe` 0x479295). It blocks like any solid. Its touch marks the step
(0x42cdb1), the next step that moves clears the mark (0x48af62), and a marked
body gets no gravity and keeps 0.625 of its speed (0x4bfe0f, 0x4c032c). Nothing
else lifts it: a walk into a ladder that leans away slides up its face, so a run
climbs by the sine of the lean, and a body whose keys are let go hangs there.
One that backs off falls, and so does every way down: a step back leaves the
face, and nothing else that reads or writes the mark moves a body down.

**[R]** A click on a ladder takes the player to it, facing it, at rest and with
the mark; from too far away it prints string 12008 instead (0x48c285). Ours
doesn't do that yet.

The program slides once in a step, off the first face it meets, which stops a
body at a rung, between two rails, or between a rail and the wall of a shaft.
In the original the second ladder of Ak'Anon is not climbed, and the program
hung for some 20 seconds there. **Ours**, and the same for every ladder:

- its collision is the least solid without gaps around it (`smooth_ladder`);
- a push into it, up to 45 degrees askew, leads straight up it, with no drift to
  the side, and on past it where the way up is shut, by a ceiling or the top's
  floor;
- the step then goes on along the walls it meets, over six faces at the most, so
  a step on a ladder has a fixed bound of work;
- a ladder is no ceiling over the body on it;
- a fall that starts on a ladder starts there: harm counts from where it held
  the body, and one that only brushes a ladder counts from where it began. That
  is the counted height, which decides the harm for RoF2 alone: Titanium's and
  the Mac client's go by the landing speed, which a ladder brakes as read above.

Our own ground frames keep the mark too. Without it a walking pace, whose rise
in one frame is less than the fall in it, never leaves the floor.

A routed walk on a ladder ducks only where it stands still under a ceiling and a
ducked step goes higher, as at the top of both ladders in Ak'Anon: a standing
Human needs a little over 8.0 units there, and the halls are 8.0 and 7.97 high.
The map tries every way off a ladder at a walk's stride and with the program's
falling speed, and keeps for each size of walker one that ends where it has
room: in Permafrost the nearest landing has room for the short alone. A walk
that stalls is planned again for the walker's own body, which may be wider than
the one the map was built for.

## Ledges on automatic walks

**Ours**; the original walks nowhere by itself. A zone's map holds every drop up
to 31 units deep, a little more than a character who carries nothing takes unhurt
by Titanium's own rule of landing speed, load and skill. Each walk then takes only
those that do the player no harm with what they carry just then: about 30 units
for one who carries nothing, less for a heavier one. One whose load isn't known
takes only what hurts nobody. A script that allows damaging drops takes them all.

Titanium checks whether the character can use Safe Fall before subtracting
the skill from an ordinary hit (0x420edd to 0x420f37). It reads the full
value, including 254 and 255. The walk and the landing use the same skill
check as the Skills window. When the character's eligibility is uncertain,
we count no reduction. Safe Fall does not reduce the flat 20,000 hit.
The other clients keep their existing cutoff at 254.

The map measures a ledge from its brink to its foot. On a hillside the player leaves
the ground a little over the brink and lands past the foot, so the fall is deeper.
Before each step the walk therefore follows the player's own fall to where it ends,
also from the middle of a run downhill. It counts on landing a little further along
than that, and a little harder where the brink held the body up, since one frame
isn't cut as the next is. A step whose fall would do harm is taken slower, by half
the stride down to an eighth: who runs over the crest of a hill flies on and lands
far down it, where a slower one keeps to the ground. If the slowest does harm too,
they come to stand and try once more from there. If it still would, the walk leaves
out ledges as deep as that one and looks for another way. One who flew past the
brink and stands under it already goes on from there.

A step round an open door's leaf is planned for the player's own body, which may
be wider than the one other ways are looked for with.

## Gaps on automatic walks

**Ours**; the original walks nowhere by itself. A walk jumps a gap only where
nothing else leads on, water, doors, pads and lifts included. The search flies
the player's own jump, at their speed and strength, once over nothing and lays
that arc over the gaps at the end of what it reached. It takes a gap where the
arc comes down on the far floor and meets nothing on the way. A body that meets
the far edge a little below it is often lifted onto it, but not at every frame
length, so nobody counts on that. The jump sets out only where the player's own
body has room beside walls.

What a miss may cost decides which gaps count. By default a fall from the
highest point of the jump to the floor of the gap may cost at most a tenth of the
health the player has just then, by Titanium's falling damage with their load and
skill, and a way has to lead out of the gap on foot, back or to the far side. The
far side itself may lie no deeper under that highest point than a drop off a
ledge may be, less one unit: at its top the body still rises a little, so it lands
a step later than one that drops from there.
Water breaks a fall of any depth. A script that allows damaging drops
(`with_drops(True)`) takes a gap of any depth, with or without a way out. Nobody
jumps over lava, or where a miss would find no floor.

The walker goes to the place the jump sets out from. The script presses for it
only once their own movement, tried from where they stand at the speed they have
just then, ends within 4 units of the landing, unhurt unless the script allows
harm. The step that takes the press looks once more, at the very sample it sends:
a sample that would leave the brink without landing over there stays where it is,
since a long frame or a slow can come between the two. Until a jump goes they
stand still, and after a while the walk is planned again without jumps. Who did
jump and missed walks out of the gap and tries once more. The far zone line of
Lower Guk leads to the rest of the zone over one such gap, 14 units wide.

## Walls with one side

[R] The Titanium wall sweep (`EQGraphicsDX9.dll` `0x10185660`, visitor
`0x10192400`) skips every face whose normal points along the move, whatever
its material. The sphere test it hands the others to (`0x1019d160`) gives no
hit for a face the sphere's centre is behind already and the move goes further
behind. A move exactly along a face still meets it. So a wall drawn from one
side only stops a walker from that side, and a walker whose middle is past it
is not held by it. Howling Stones needs this: its four wings lie behind such
walls.

[I] Doors, placed objects and carriers go through the same sweep and follow
the same rule.

[R] The program works out where the sphere touches a face, an edge or a corner
(`0x1019d160`). So does the client (`movement/sphere_contact.rs`): a search that
stops when it is near enough takes a body on its way along a wall, a hair off
it, for one that touches it, and the body halts. Difference: at an edge or a
corner the program slides along the face's own plane, and the client along the
sphere there. [I] The ceiling probe goes through the same test, so the back of
a wall that leans away from the body is no ceiling to it.

Kept departure: the program slides once in a step (`0x48b0ce`) and ends it at
the second face. A body pushed into a corner then stays where it is, on the
floor or in the air. Ours goes on along both faces.

The body sweep (`movement/facing.rs`) offers a mover those faces alone, for the
program's body sphere and for the raised capsule that checks a route's legs.
[I] A face's normal comes from its corners' order, which the program's stored
plane is taken to agree with. The older client's capsule still meets both
sides: its program isn't read for this.

Kept departure: a body that is in a wall already, as one the server puts too
close to it is, doesn't meet that wall on a straight fall along it. By the read
(`0x1019d160`, `0x1018f6d0`) the program meets it at once and pushes the body
off, and where a ceiling or another wall is in the way the body hangs in the
air. [I] Nobody has seen that in the original. Ours falls. A body that also
moves across is pushed off, as the program's is.

[R] A move that goes nowhere clears the body's vertical speed, falling or
rising (`eqgame.exe` `0x48b3cd`), so a body held off its floor gathers no speed
and doesn't land there again and again.

## 6.665 — other players as walls

[R] `eqgame.exe` `0x42cf6e` includes a player only when model slot `+0x1c`
passes and actor `+0xebc` is within 12,000 ms. Difference: the client has no
general player collider registration or that qualification. A player using
a carrier race can enter the existing carrier collider path; player and
unknown-kind carrier instances retain their previous behavior here rather
than receiving the NPC exclusion. This remains a separate gap.

## 6.663 — surface swimming

The clear-water surface continuation uses the existing native swim calibration and frame clock. It uses ordinary calibrated movement input, supported Titanium calibration, known immutable ordinary-water regions and a body off its feet. Forward with keyboard turning, mouselook turning, strafing, pitch changes, camera-relative input and autorun share the ordinary wet input rates. Walking and backward input use their existing calibration; a zero-rate stroke does not create a new continuation. Water, W2 and W3 keep their exact region kind. Each physical frame move and final partial is checked by the original collision world; a proved numerical no-update tail can share the preceding move in the same request at the same velocity and stored medium.

| Evidence | Behavior | Program location |
|---|---|---|
| [R] | One dynamics update per frame: gravity, select the stored medium, drag, negligible clear, input, then move. Horizontal forward input is not multiplied by the pitch cosine. | `0x4bfe0f` |
| [R] | Unsupported dry surface frames keep 0.99 on both axes, add gravity and no new input. | `0x4bfe0f` |
| [R] | Move first, then refresh liquid for the next frame; a medium crossing does not discard elapsed frame time. | `0x48ba76`, `0x489b0a` |
| [R] | A point exactly on a plane that splits a zone's regions is on its front side, in every region query: a body resting on the water's plane is on the side its normal shows. | `EQGraphicsDX9.dll` `0x1018aea0`, `0x1018af7e` |
| [I] | The client keeps its fixed 1/60 second water clock (6.483), across both media and eligible accepted requests. Rendering FPS and network cadence do not select another clock. | Clock is a client inference from the per-frame `0x4bfe0f` step. |
| [R] | While the swim or tread pose plays with the origin dry, a rise slower than one unit a tick is cleared after damping, so a swimmer looking up slides along the surface. The pose holds until the soles are dry; then the body keeps its rise until the origin is wet again. | `0x4c08ad`-`0x4c08fa`, pose from `0x44fa8f` and `0x450022` |
| [I] | The existing conservative ordinary-entry cap remains at ownership seams; internal wet/air refreshes do not add a clamp or a new update. | Client modeling choice alongside `0x4bfe0f`. |

A request ending inside a frame integrates its current velocity and carries the actual frame phase. Liquid refresh occurs only after a physical frame's checked movement completes. The continuation starts at a known ordinary wet boundary, including normal entry or admission. A carried ordinary partial frame can reach that boundary inside the request: the unchanged API must complete it without a new update, and the original collision and continuous-liquid queries must prove its entire path remains in the same water. A crossing or unknown phase declines instead of guessing a medium or resetting the clock. Passive all-wet tracking keeps the actual ordinary `WetVelocity` snapshot after local acceptance, so it can retain phase provenance while ordinary whole-medium commands remain unchanged. Phase is never reconstructed from position or elapsed request time.

The two false frame-event flags are not enough to identify a numeric tail: a genuine interior partial can have that pair too. The planner captures the actual pre-call boundary state and uses the untouched API result. At a known boundary, a successful no-start/no-complete result implies the network clock's own bound. There is no client copy of its private tolerance and no displacement threshold for classifying tails. A tail-only request declines. The program's body resolves the completed frame and the tail one after the other; without it, the combined path goes to the capsule's owner, and any contact or shortened result declines the entire trial. The next medium comes from the frame-completion point on that checked segment; its answer and the returned tail endpoint's answer must be known and equal, including when the completed frame crossed the surface.

Dry surface frames also require the same authored water-region identity directly beneath the origin, not just the same WT/W2/W3 kind. The original immutable BSP provider must prove that uninterrupted vertical column at the frame's start and end, and the original solid query must find no obstruction before the water. Another pool, a route, unknown data or an unsupported provider declines the entire interval to ordinary movement. The original terrain domain bounds the query; no water height or maximum surface height is guessed.

The body is one sphere in and out of the water, as in the program: its radius, its origin height over the soles, and a lift that is there with the origin dry and gone with the origin in a liquid (0x489a32). Swimming uses the move that walking and falling use (0x48acef) and the floor clamp after it (0x48b6c5), so a swimmer that leaves the water beside a bank is already the body's width off it and its rise clears the edge. A narrower swimmer's body let the origin come closer to the bank than the dry sphere can stand, and the bank then pushed the hop back into the water.

The run meets solids itself, once a frame, and goes on along them. The program answers a touch at the start of a move with a push off the solid as long as the rest of that move (EQGraphicsDX9.dll 0x1018f80d). That is meant for one frame's travel: a whole sample resolved as one move pushes the swimmer several frames back. The ordinary wet stroke therefore resolves its sample in the same 1/60 second parts (`CollisionWorld::wet_sample`). A sample can still end up to one frame's whole travel behind the heading, its rise included; the request says the step was turned (`MovementRequest::deflected`), and the movement guard allows exactly that much. The run ends when the body is out of the water and on its feet, and a hop toward dry ground belongs to the ordinary path.

A frame moves by the region its origin began in, whatever the one it ends in (0x445243, 0x48ba76). A swimmer's frame therefore also takes them out of the water by its side, as through an opening in a pool's wall into a dry shaft, or over a dry gap into more water, and they fall from where it ends. It never ends in lava.

A hop's first frame keeps its whole travel. Only a stroke that spans several frames stops just past the surface, because Titanium's next frame would already find the origin dry. Cutting the hop's single frame there as well left the body with too little rise to clear a bank, so it took two or three hops to get out. A swimmer looking up tries for a hop on the first frame that starts with the origin wet, and again 1.5 seconds after each try, also one that found no dry ground (0x4a2a7e to 0x4a2ac4, 0x48a793). At the surface the origin is dry on most frames, so the surface run looks on each wet one. Where it finds ground it stops there, and the hop starts the next sample.

Doors and spawns that move do not end the run. Each piece is resolved against their current places, so one elsewhere cannot change it and one that reaches the body turns it as any solid does.

Planning runs on a clone. A queued request does not commit the clock. Only its exact local movement result can commit it once; duplicate and stale results do not. Refusal, correction, zoning, changed context and ineligible or idle input invalidate continuation ownership. A late accepted queued move may transfer its raw velocity once to ordinary movement, without resuming the old continuation or integrating an idle gap. No server acknowledgment is inferred from local acceptance.

Wet handback transfers the actual velocity/phase object unchanged. With the same outer call partition, the next ordinary result is exact; different outer partitions retain the existing clock's accumulation window. Dry handback uses the existing full water-exit carry without an extra update and preserves the highest original-owner feet point since the last wet frame, so a later fall does not lose its peak. Required handbacks are immediate. The ordinary airborne controller's grouped clock remains unchanged (6.666); its steep-exit diagnostic is separate from any distance added by a seam.

The renderer follows accepted endpoints with its existing playback. It adds no submitted preview or release catch-up travel for the continuation. The existing character picker retains an already-playing swim/tread while the drawn origin is dry and the soles remain wet. Camera orientation is unchanged.

Stutter remains on ordinary fallback paths: idle or cancelled input, follow/route movement, jumps, hops and shoreline steps, carriers/lifts, posture changes, stun, pending server placement, flight, conflicting movement departures, missing native calibration, unknown phase, an uncompleted ordinary entry clamp, changing terrain, unsupported or mutable region providers, other liquid kinds, zone lines, unknown regions and a floor between the origin and the water. Without the program's body, any contact, support or shortened move does too. An interval outside zero to 250 ms also declines. Ordinary direction or pitch changes do not invalidate the clock: the existing API applies the changed input at its next full-frame update. A fallback does not retry the same request under a second mode or increase a movement budget. Ordinary jumps/falls keep their current controller.

The exact fixed-60 no-contact reference and a whole-millisecond 60 FPS reference are different. For forward input 1.7, start 0.1 below the surface at rest, 15 degrees up, without the pose's clear and ten matched seconds: fixed 60 gives about 91.508 forward units; the 17/17/16 ms trace gives about 92.435. The client model is about one percent lower in that comparison. A practical outcome band is reported separately; it never changes validation limits or licenses unexplained excess.

Validation separates synthetic/reference checks, the real local movement guard, installed-zone CPU cost, local visible behavior and attended public compatibility. Local visual checks remain a premerge gate. The first public P99 surface swim is attended.

## 6.666 — grouped ordinary airborne clock

[I, diagnostic] After two eligible surface requests (100 and 117 ms) at an
85-degree upward pitch, a 100 ms ordinary dry handback traveled 1.7815865
resolved 3D units versus 1.5383435447 for uninterrupted frame-clock swimming
(+0.243242955, about 15.81%). This is the unchanged ordinary airborne
controller's grouped-clock behavior. The handback itself is compared with
the direct ordinary path seeded with the exact same carried state; it does
not reset phase, add an update or alter the ordinary fall controller. This
diagnostic is distinct from the surface planner's no-gain bounds.

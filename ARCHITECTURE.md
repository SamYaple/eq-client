# Client extension contracts

[Documentation index](docs/README.md) · [Development](docs/development.md) ·
[Server policy and evidence](SUPPORT.md)

## Ownership

| Layer | Owns | Must not own |
| --- | --- | --- |
| `eq-client-axes` | EQ/file/render coordinate conversions | Protocol or gameplay policy |
| `eq-network` (external) | Wire codecs, connection lifecycle, server policy, command validation | Bevy UI or assets |
| `eq-client-core` | Reduced world state, calculations and renderer-independent rules | Socket I/O or widgets |
| `eq-client-assets` | Owned decoded installation data | Bevy entities or session commands |
| `eq-client-movement` | The player's own movement: a frame's decision from its inputs, phase by phase, and the state it keeps between frames | An engine (Bevy only for three derives, behind its `bevy` feature), widgets, or a queue of its own: it posts through the outbox it is handed |
| `eq-client-script` | The eqscript language, programs, run status, the workbench's document model and the local control protocol | Windows, the skin, the HUD or the scene; carrying out a step |
| `eq-client-state` | Session-wide Bevy state: the frame's system sets, the launch settings, the real clock, the rules by generation, the settings profile files, the installed string tables and spell names, the outbox, the event log, the options and the online state (world model, character list and deletion) | Windows, the skin, the HUD or the scene |
| `eq-client-world` | The 3D world: zone entries prepared off the frame, the zone's collision, terrain, weather cover and navigation mesh, doors and lifts, the camera orbit, character models and their animation, which spawns nearby are drawn, item models, ground items and projectiles in flight, static object batches, per-vertex zone lighting, day and night, the sky, Rich Lighting and Better Water, the Find Person path, GPU uploads of zone meshes and textures, model sizes | Windows, the skin or the HUD |
| `eq-client-crash` | Crash and hang reports on this PC: panic reports, the watchdog, unended runs, the recent log | Game state, Bevy, or sending anything off the PC |
| `eq-client-render` | Scene, UI, input, presentation and command intent | Raw packet encoding |
| `apps/eq-client` | Configuration, network-worker lifetime and event bridge | Duplicated server policy |
| `apps/eq-visual-check` | Offline screenshot capture and comparison with approved pictures | Any client crate; it only launches the built client |

Which crate may depend on which is in [Development](docs/development.md#crates).

Keep packet decoding and server policy in `eq-network`. Put engine-independent
world reduction, validation and gameplay calculations in `eq-client-core`, with
narrow data/lookup interfaces where installed assets provide inputs.
`eq-client-assets` returns owned decoded data; it must not require Bevy. Rendering
owns entities, GPU assets, layout, input arbitration and presentation. The app
owns configuration, worker lifetime and the event bridge.

The window and the worker share no clock. The window queues its requests
during a frame and wakes the worker once, after the frame's last request and
before the frame limit's wait (`login::wake`, through `Worker::wake`). A zone
session then takes the queue and serves its timers at once; with no frames it
looks every 50 ms by itself. Nothing may depend on a request being taken
within its frame.

`CollisionMesh` owns immutable solid geometry and its acceleration structure;
`CollisionInstance` places shared geometry with a rigid pose. Rays, contacts and
sweeps use that pose; changing translation or yaw does not rebuild a mesh.
Carrier actors are children of ordinary spawn roots, which keep the existing
name, visibility and targeting policy. Missing actors retain the ordinary
marker, and only decoded authored collision may supply a carrier floor.

Session validation state and frontend presentation state serve different owners.
Share their rules and typed records rather than letting the UI mutate session
state directly. Route commands through `Outbox`; do not add feature-specific
network channels or raw opcode dispatch to widgets.

What the player has open or under way is in `ClientWorld`, once, for the
windows, the keys, the scripts and the rules alike: the open corpse and shop,
the requests that still wait for an answer (`world/requests.rs`), whether
something holds the next one back (`busy`), the banker in reach and auto
attack. A window keeps only what is the window's, such as the row chosen in it
and what it last drew. A feature that asks for something new adds a `Request`
there instead of a flag of its own.

The rules over that state are engine-free too: whether a command may leave
(`outbox::check`), which spawns can be targeted and which one a name picks
(`targeting`), and how many one merchant trade takes
(`world/merchant_limits.rs`). They read the world, and are handed what only the
front end knows: that spell data is ready, the spawns drawn, a ware's price.

What a gameplay command needs is a capability the session offers (`outbox::offered`),
never a flag the client keeps per server. A control the server type lacks says
"Not available on this server", and one this client lacks says "Not in this
client yet". Official wording comes from the player's installed client by its
eqstr id, with this client's own words only as the fallback.
Capabilities authorize command paths; they are not a record of exhaustive live
validation. Keep those claims in SUPPORT and scenario evidence.

Local presentation needs no server capability. The map reads installed geometry
and `ClientWorld` directly, including spawns culled from the 3D scene. Its local
inspection selection is admission-scoped and distinct from the gameplay target;
hovering, pinning or tracking an entity must not send a command. The explicit
`map::target` button shares `target::select` and the existing outbox, and uses the
same visibility and zone-range checks as scene targeting. `map` owns projection and
geometry, `map::entities` owns markers and inspection, and `map::window` supplies
a standard frame when the installed skin has no usable map window. Search and
watch controls live in `map::controls`; `map::watch` owns profile persistence and
appearance alerts. Name matching, watch-file encoding and con-level estimates
are engine-independent in `eq-client-core::maps`. Watch identity survives spawn
ID changes; alert deduplication is scoped to each admission's spawn revisions.
Search claims the shared `keys::Typing` state before chat and gameplay input.
`map::motion` samples the displayed player pose after movement interpolation;
remote travel arrows use the existing dialect movement calculation and expire
when reports go stale. This presentation state never writes to `ClientWorld`.

Character creation is scoped to the world server's character list, before any
zone admission. `eq-network` offers `creation::Rules` on that list and owns name
approval, encoding, completion and timeout recovery. `eq-client-core::character_creation`
keeps the editable draft, point budget and dependent choices. The renderer's
`character_create` owns pages, focus and the pending presentation; only final
submission sends `CreateCharacter` through `Outbox`. Refusals retain the draft,
new lists invalidate it, and success selects the confirmed character without
entering. Creation claims `keys::Typing` before chat, Escape and gameplay input.

## Ordered work and asynchronous outcomes

The renderer keeps its resource registration and frame graph in `systems`,
camera input and occlusion in `camera`. GPU conversion (`gpu_assets`) and the
zone geometry and region adapters (`scene_collision`) belong to
`eq-client-world`; the renderer re-exports them. Recursive container
construction lives in `skinned::tree`, world-to-label and gauge updates in
`readouts`, and what a window's skin draws and does in the window's own module,
which `window_skins` lists. The crate root composes startup. The scene a run
starts from is in `start_scene`, `--screenshot` in `capture_request`, the
offline viewer's walking in `offline_walk` and the status box in `status_box`.
These modules keep their helpers internal rather than expanding the public API.

A feature registers itself. Its module holds a `Plugin` that adds its state
and its systems, and each system joins a `Slot` of the frame: `Answers` and
`Buttons` in `Stage::Input`, and `Ahead`, `Opening`, `Frames` and `Fill` in
`Stage::Present`. Features in one slot run in no order among themselves, and
`systems::configure_stages` places each slot between the same neighbors its
group has in the listing. Three more slots name a place others stand before or
after: `Movement`, `Paths` and `Camera`. A new window therefore adds one plugin to
`systems::features` and no line to the listing or to the resource list; a
feature whose state the windows' tests need also lists its `state` function in
`systems::FEATURE_STATE`. A system that must run before or after a named
system keeps its place in the listing, or names that system from its plugin
when it is the feature's only edge (`/fastdrop` runs before the ground drop it
rules). A feature may register only part of itself: the map's
search box and frame, the report windows' typing and the presses that share
the ability picker follow named systems, so they keep their places in the
listing while the rest of each feature stands in its plugin. The rest of the
listing moves a feature at a time; a system in an ordered chain waits until
that chain has a slot of its own. One test builds the frame's schedule with
every plugin, so an edge that contradicts the listing fails there, and
another runs every plugin together in the slots.

A new window also needs a `WindowId` and its answers in `windows/registry.rs`
(title, place, layer, how it opens and closes, its skin module), and its key in
the script crate's `WINDOW_KEYS`, which a test holds equal to the registry.

The decisions a movement frame makes before it reads a direction live in
`eq-client-core::movement::frame` as functions of plain facts: whether the
frame runs at all (`entry`), whose the movement keys are (`keys`), what the
player's posture allows (`posture`), who steers (`steering`), the heading the
mouse holds and the turn it owes the wire (`mouse_heading`, `mouse_turn`), the
autorun latch after the frame's presses (`autorun`), whether the player may
swim (`water`), whether the frame's moves are the player's own where lava is
concerned (`own_moves`), and what the jump key does (`jump`). The phases that
gather those facts and apply the verdicts are in `eq-client-movement`. The
renderer's `motion/engine.rs` reads the engine once a frame into plain values
(`InputReads`) and draws the frame that was decided; nothing in it decides a
move.

`camera` owns attached/free view state. Detaching consumes movement input for the
camera and clears character input, but does not suspend authoritative position
updates or gravity. Zone/session changes reset the view. `keys::bindings` owns
keyboard reassignment and per-character persistence; all input consumers use the
shared key map and typing gate.

`chat::links` recognizes validated HTTP(S) ranges and opens browsers in background
work. Item and web links share text-span hit testing before the shared click
tracker, so only the released link acts. Item definitions remain in the normal
session inspection path; web links never become game commands.

The script workbench is a client feature over the existing scenario executor.
`script::Program` owns validated source and line locations; `Script` owns the
active run; `RunStatus` retains progress and the terminal outcome after that run
is removed. CLI and UI launches share these types. Pause and single-step operate
at action boundaries; Stop releases synthetic input without committing a pending
click. The source snapshot never changes during a workbench run.

The opt-in `script::control` file bridge submits snapshots through the same
`Program`, `Script::for_viewer` and `RunControl` paths. It owns bounded request
IDs, receipts and status publication; the executor still owns action completion,
input release and terminal outcomes. An active run rejects replacement. Fixed
file exchanges run off the frame thread and keep their process lifetime across
game admissions and runner retirement. Local receipts never certify server
acceptance; shutdown status never certifies a clean camp.

`script_workbench::document` owns editable text, disk snapshots and bounded file
operations. File jobs run off the frame thread, use document generations rather
than game admissions, and preserve the buffer on failure. `view` owns chrome,
`syntax` owns presentation-only token colors for execution/help, and `help` renders the Markdown
pages in `docs/scripts` that GitHub also displays. Executable help examples are
tested with the real parser. The editable source uses `egui_code_editor` through
`bevy_egui`, rendered once into a texture in the native workbench. `editor::buffer`
enforces the source byte limit; `editor::input` maps pointer coordinates and
ordered keyboard events into its isolated context; `editor::surface` handles
size, scale and IME placement. Error markers use the editor's own line geometry
and `Program::diagnostics`, which shares the executor's parser. `input` adapts
the native path field's keyboard/clipboard events.
The workbench clears text focus before injected
input and uses the shared typing gate to keep editor input out of gameplay and
login. The existing local-session restrictions and pointer ownership still apply.

The frame stages (`Stage`, in `eq-client-state`) run begin, receive, settings,
scene, typing, route, input, then present. Text entry must consume keys before
gameplay acts on them; scene reconciliation must see the reduced world. Existing
chains also order focus and deferred entity changes. Preserve these edges when
extracting feature systems. `First`, `PreUpdate`, `Update`, `PostUpdate` and
`Last` each run on one thread, because their hundreds of short systems cost more
to hand out than to run. So removing a chain gains no time; put long work in a
task or a parallel query. `eq-client-world`'s `transforms` places children on
that thread too, instead of Bevy's system, whose threads spin until the last one
is done.

Raw input is ready before the stages. In `PreUpdate` the phases of `InputPhase`
stand around Bevy's own systems: `Devices`, then Bevy reads the devices,
`Player`, then Bevy finds what the pointer is over, `Claim`, `Script` and
`Presses`. A box that can hold the keyboard has a `keys::Holder` and takes its
turn through `keys::Keyboard`: `Claims` before the chat line reads, `Reads`
after it. The order of the turns is the two lists beside that type.

Two systems that share data and have no order between them can run either way
round, on another PC or after an unrelated change. `order_tests.rs` counts those
pairs in the assembled client. Its ceilings only go down, and it allows none in
raw input, after layout, or over `keys::Typing`. Give a new system a slot, a
turn, or an edge to the system it follows.

Archive I/O and CPU decoding should run outside the frame consumer, and so
should making images, meshes and materials from them: a job builds those into a
`Staged` (`eq-client-world`), whose handles are reserved in the engine's stores,
and the frame thread only installs it. Scope
session-related results to their admission, discard obsolete work, and apply the latest authoritative
placement when installing a scene. Keep graphics-resource mutation on the engine
thread. Cache owners need a documented lifetime or budget, including failed-load
entries; a process-wide map of strong handles is not an eviction policy.
Independent file/document jobs use their own generation or profile identity;
they should not be invalidated merely because the player zones.

A slash command belongs to its feature. The feature has a function that takes
its command from a typed line (`chat::commands::Line`) or leaves it, and
`slash_commands.rs` lists those functions in the order they are tried. The chat
names none of them, and a typed line, a social, a script and a button all run
through the same `Runner`. What a system asks another system to do is a type of
the feature's own, made an ask with `eq_client_state::ask!`, and it waits in
`Asks` until the feature takes it. Its line says whether a second ask replaces
the first or waits behind it, and what becomes of it when the zone or the
session ends or when the script that asked has left its world. Do not add a
field to `ChatState` for such a request.

An enqueued command is not a successful action. `Outbox` refuses what it cannot
send, such as a command while the queue is full; what it sends settles only when
the session reports the answer. The session holds what an operation uses until
the answer settles it, and where a server refuses with silence, as `EQEmu`
refuses a merchant offer, the hold ends after a timeout while a late answer
still settles the operation it answers and nothing else. A timeout never
authorizes resending a non-idempotent action. Admission reset invalidates
pending work, input prediction and asynchronous loads.

Keep the event callback bounded and fast. Do not block transport work on asset
loading or silently drop ordered inventory, cast and lifecycle events. Queue
overflow currently ends the app session explicitly; a future coalescing or
resynchronization design needs a coherent ordering boundary and tests first.

Use `Instant` for elapsed-time decisions and wall time for logs. Today the UI
reducer timestamps an update when it consumes it, which is not when the network
received it, so do not treat existing duration fields as network timings.

## Client generations

A server's own rules are neither of the two enums below: they arrive with the
character's entry to the world as eq-network's `ServerRules` and are read from
`ClientWorld::rules()` (docs/development.md, "Server rules").

Two enums say which official client a run follows. `GameDialect` (from
eq-network, re-exported by `eq-client-core`) is the generation whose packets
and program rules the session follows. `InstalledClient`
(`eq-client-assets/src/ui.rs`) is the same generation seen from the
installation: its files, and the program rules the renderer applies. One
mapping joins them: `logins::installed_client` takes a server type's
generation from the wire it speaks.

Both enums are exhaustive, so adding a generation (RoF2 is a placeholder; see
below) breaks every `match` on them, and each break is a decision the new
generation needs.
Decisions are exhaustive `match`es or named accessors whose bodies are;
`crates/eq-client-assets/tests/exhaustive_checks.rs` refuses a comparison on
one variant (`==`, `!=`, `matches!`, `if let`) in production code, for
`InstalledClient`, `GameDialect` and `ServerProtocol`. Program-rule values come
from reads of that generation's program, or are absent or labelled inferred
until one exists.

For a new generation, in order:

1. eq-network's steps first
   ([adding a generation](https://github.com/eq-p99-tools/eq-network/blob/main/docs/adding-a-generation.md)),
   then repin here.
2. The `InstalledClient` variant, listed in `InstalledClient::ALL`, with its
   marker files in `markers()`. Markers come from a listing of a real
   installation, and must not match another generation's folder (Titanium's
   `.eqg` marker will need narrowing for RoF2). The login screen's
   installation warnings name every generation from that list; their wording
   ("both") needs rewording for a third, and a test in `logins.rs` pins it.
3. Follow the compiler through every `match`.
4. Archives: every archive is found through
   `eq-client-assets/src/archives.rs`. A newer format (EQG) gets its reader
   and is chosen there, by the files the installation holds.

### RoF2 status: placeholder

`InstalledClient::Rof2` and eq-network's `GameDialect::Rof2` and
`ServerProtocol::EqEmuRof2` exist so each decision above has an answer, and
nothing of RoF2 is built:

- `markers()` gives RoF2 no files, so `detect()` never finds it
  (`detectable()` is false), and the installation warnings name only the
  generations that have markers. Their bytes stay as they were, and the
  `logins.rs` test keeps pinning them until RoF2 gets markers.
- No preset offers or names `EqEmuRof2` (`seed_name` and `type_name` answer
  `None`), and eq-network's `FromStr` has no name for it, so neither
  `EQ_PROTOCOL` nor a presets file can choose it. eq-network refuses a
  configuration naming it before anything is sent.
- Each rule without a read of RoF2's program is absent (`None`, or off), or
  Titanium's on an arm of its own commented `inferred for RoF2 (6.489)`.
  Recording checklist item 6.489 is the list of those reads: grep the token.
  Where a function carries `#[expect(clippy::match_same_arms)]` for its RoF2
  arms, the expectation fails once no arm matches Titanium's any more.

## Errors and compatibility

Use typed reasons for decisions the caller must make (queue busy, invalid
admission, missing resource inputs). Keep readable contextual errors at I/O and
process boundaries. Callers must not parse diagnostic strings to decide retries.
Unknown data should carry a reason when it affects behavior; ordinary absence
does not need an elaborate state machine.

Keep typed action enums and exhaustive internal matches. Public breaking changes
must have an explicit dependency migration and version policy; do not introduce a
generic action registry solely to reduce source lines. Networking's
[API contract](https://github.com/eq-p99-tools/eq-network/blob/main/API-CONTRACT.md)
says how its features, commands and their answers behave.

Regression tests should assert externally meaningful state: a delayed result
cannot affect a replacement item, queue recovery cannot lose movement grants,
formatted links keep their payload and UTF-8 ranges, and obsolete asset jobs
cannot install a scene. Keep live validation distinct from those synthetic proofs.

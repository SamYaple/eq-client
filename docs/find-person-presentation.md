# Find Person presentation integration

## Using Find PC

Select a living player in the same zone from the Raid roster and choose
**Find PC**. The current session must support raids and report the expansion,
a sufficient roster and the effective Find PC rank. Any raid member with
these grants can use it. If the selected player leaves and comes back, select
their row again. Changing the selection alone never requests a new path.

A successful queue operation makes **End Find** available while waiting.
It does not confirm that the server received the request. The game protocol
has no request identifier on a route reply, so the client cannot prove which
request produced a path. A newer reply replaces the preceding geometry.
The client draws the route using installed artwork when available and sends
no movement commands for it.

**End Find** in Actions or on the map clears the displayed guides locally,
including any pending raid route. The client ignores late geometry until
the next explicit request. The separate local `/find` planner still handles
`/find off` independently. Leaving the zone clears the raid route.

## Presentation API

The Raid plugin calls `eq_client_render::find_path::register(&mut App)` explicitly.
This helper installs only the module's resources, asset job and presentation
system in the existing presentation stage, after daylight reconciliation.
It does not register normal input, dispatch requests, choose a target, update
the core world or replace the local `/find` planner.

Before `find_path::PresentationSet`, send ordered `find_path::Action` messages:

- `Admission(Option<u64>)`: replace or leave the current scene admission.
- `Request { admission }`: deliberate request intent, reopening acceptance.
- `Geometry { admission, destination, points }`: the separate received
  destination and remaining raw `(world Y, world X, up)` rows in received order.
  The consumer reverses the remaining rows exactly once. There is no token.
- `NoPath { admission }`: clear active/waiting visuals while retaining current
  acceptance. It cannot reopen acceptance after an explicit End.
- `End { admission }`: clear locally and ignore late geometry until Request,
  including while waiting or without any ready image. No chat line is emitted.

Keep `PlayerSnapshot` current for the same admission: measured `feet_raw`,
current model `scaled_roffset`, and `skip_floor: Option<bool>`. The graphics
consumer treats unknown inputs as unavailable and infers no role or permission.
The native position reference is soles plus the scaled model reference; floor
lift separately multiplies that reference by the style's `FloorOffset` once.
No body-height, inventory, movement position or guessed GM state substitutes.

`Config` can supply an explicit installation directory and installed client
generation; otherwise normal viewer settings supply them. Only the known
Titanium style is read. Asset I/O runs in one replaceable background job,
retaining only decoded successful frames in authored order, with a bounded
decoded cache. Missing files/images produce diagnostics and no substitute image.
No original style, image, model or binary is bundled.

The read-only `Status` getters take an admission. `can_end` covers waiting or
active geometry even when it cannot draw. `active` means locally accepted
geometry; `drawable` means an enabled mesh/material entity, not measured pixels.
`locally_ended` means explicit End or measured strict FinishRange arrival.
None establishes delivery, server success or association with a selected member.
Untagged old replies after a new request remain inherently uncorrelated.
Local arrival clears the view without inventing a wire cancel/acknowledgment.

The module prepares control-spaced, merged native rows, measures terrain with
`CollisionWorld::find_path_floor`, adds model lift, evaluates the measured curve
and phase inputs and converts generated positions exactly once into renderer
axes. The floor helper starts a radius-one downward sphere two units above the
input. It retains the separate graphics retreat and caller bias, each 0.001,
and returns no clear-cast sentinel on a miss. Its caller retains received Z.
It shares existing front-facing solid geometry primitives without changing
movement, posture, pad or headroom policy. Exact native door callback filtering
remains an explicit boundary.

Meshes keep main-world data for rewriting, avoid stale frustum bounds, and use
installed textures with unlit alpha/additive material, no shader fog, depth
writes disabled by the transparent pipeline and no face culling. End removes
the owned entity and mesh. Admission/scene teardown also releases the module's
image/material cache and pending read; late data or a late asset job cannot
recreate an explicitly ended path. Empty meshes are never uploaded.

Native vertex opacity separately uses view-distance fog ranges even with
shader fog disabled. Active linear camera fog takes priority. Otherwise a small
pure daylight helper reuses current same-zone header validity and existing clip
math before Clear View removes shader fog. This disabled-fog path is a client
approximation where original retained-range provenance is unverified. Missing
admission/scene/header facts do not reuse a previous zone's pair: additional
attenuation stays unknown/unapplied. It does not guess a 0..10000 range.

Remaining parity limits include optional native emitters/sound, exact native
door filtering, SIMD/backend rounding, texture filtering/color-space details
and absolute clock origin. Animation uses injected monotonic whole milliseconds
from the client's `Time<Real>` epoch rather than claiming the original process's
absolute boot-tick phase. Texture stepping preserves strict elapsed equality
and no catch-up; phase accumulation preserves the measured texture-tick elapsed
recurrence. No gameplay or original-program visual equivalence is inferred.

Ordinary controls cover bounded CPU preparation, true sphere versus point/edge
queries, ordered ECS messages, waiting/image failure, stale admission, NoPath,
End, mesh rewriting, scene/resource teardown, strict FinishRange and fog range
loss/replacement. Opt-in installed asset and offscreen tests exercise decoded
images and real pixels, including pixels disappearing after End. Those scenes
use controlled offline route/body inputs, no desktop window, network or game.

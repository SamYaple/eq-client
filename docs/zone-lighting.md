# Zone lighting

How the client lights a zone whose header reports no sky on a Titanium
installation. This can include a forest; it is not an indoor/outdoor test.
Zones with a sky still follow the time of day, as
the module notes of `daylight.rs` describe. The Mac-era client's engine
isn't read, so its zones are drawn as before.

The original draws zone geometry in its graphics engine, EQGraphicsDX9.dll.
eqgame.exe chooses the ambient light and hands it over. The engine then
lights each vertex in its effects.

## Background clear (6.675)

The selected installation follows the server's protocol: P99 and EQEmu use
`InstalledClient::Titanium`; Quarm and TAKP use `InstalledClient::EqMac`.
`apps/eq-client/src/logins.rs::installed_client` maps the network's
`GameDialect` exhaustively. RoF2 is a placeholder, not a selectable server
installation. P99's Titanium/P99-V62 configuration does not select the
Mac-era rules.

| Installed client | Original no-sky clear evidence | Current background |
| --- | --- | --- |
| Titanium | [R] EQGraphicsDX9.dll 0x1007f0d6–0x1007f0fe clears the colour target with the cached RGB also written by the fog setter at 0x1007da20 and used for D3D fog colour at 0x1007daa5–0x1007daa9. | With sky index zero and effective fog enabled, clear to that fog tint. |
| Mac era | Unread: the Mac engine's no-sky colour-clear path has not been established. No Titanium address is evidence for it. | Retain the existing black no-sky background; this is not a native parity claim. |
| RoF2 | Unread: no no-sky colour-clear path has been established. | Retain the existing black no-sky background; do not infer Titanium's rule. |

[R] Titanium's usable-sky path at EQGraphicsDX9.dll
0x1007f02c–0x1007f0bf can clear depth/stencil without clearing colour.
This renderer retains its existing day/night background when the header
advertises a sky. For sky index zero, disabled fog or Clear View keeps the
prior black background. Material alpha and fog distances are unchanged.
These static reads and offline tests do not establish an attended P99
visual result.

## The path the original takes

The engine has two lighting paths. The eqclient.ini `[Defaults]` key
`MultiPassLighting` chooses between them; it is read at 0x1007fb50.

- By default the key is off. The constructor sets 0, and a missing key is
  written back as FALSE.
- The multi-pass target is built only when the option is on (0x1007bee0).

So the original draws zones with its **single-pass** effects. This client
follows that path. The multi-pass path isn't built here. The effect of the
separate `AccurateLighting` key isn't read.

## The ambient (eqgame.exe 0x441295)

The zone ambient is chosen by the zone header's time type, at header offset
424 ([0x923b88]):

| Time type | Ambient |
| --- | --- |
| 1, 2, 5 | The program's day table, one RGB row an hour from 12 AM, each hour's row moving toward the next by the minute |
| 4 | 0.5 grey |
| Any other | 0.1 grey |

- **The day table is read from the installed eqgame.exe** when a zone loads.
  Its three columns are at 0x78f708, 0x78f768 and 0x78f7c8. The client
  holds no copy of the values. An installation whose program doesn't hold
  the table there gives types 1, 2 and 5 the 0.1 grey.
- Which hour indexes the table is inferred: the client takes the hour the
  sky follows.
- The ambient is then raised, channel by channel, to a floor. The floor
  comes from the observer's vision (set by 0x4917dd): 0.08 grey, or
  65/50/50 (/255) with infravision, or 80/80/120 (/255) with ultravision.
- eqgame.exe hands the engine the ambient at scene vtable +0xa4 and the
  floor at +0xa8.

**Labelled departure `carried-light-floor`.** 0x441295 scales the floor by (1 - fade).
The fade follows the player's own carried light ([0x698a08]), 0.01 a call.
The light value's scale isn't read, so the floor applies unscaled here.
That is brighter than the original only while the player carries a light,
and only where the floor clears the offset below: with infravision or
ultravision.

## Each vertex (the single-pass RegionC1 effect)

Every frame, the engine's frame routine (0x10076f20) halves the ambient
(giving Amb) and the floor (giving Spec). The scene's third colour is meant
to be added to the floor first; its setter isn't read, so it counts as none.

Each zone vertex carries its own baked light from the zone file: one colour
per vertex of a terrain mesh (WLD 0x36), and for a placed object, one colour
per vertex of its model from the placement's colour track (0x15 → 0x33 →
0x32). Write V for the colour's RGB and A for its alpha. The vertex then
sums:

- **the ambient:** max(0, (Amb × A + Spec − 0.12) × 1.111);
- **its own light:** V, at full weight;
- **point lights 0 and 1:** each light's colour × min(0.05 R² / d², 2) ×
  N·L, with no cutoff. R is the light's radius and d its distance.
  0x100756e0 sends the 0.05 R² strength for ordinary meshes;
- **point light 2:** its colour × (N·L)², with no distance term.

The sum is saturated to 0-1 once. The texture is then multiplied by it
(texture stage 0 MODULATE), with no doubling.

In a no-sky zone the ambient term is usually 0: a 0.1 zone's
0.05 + 0.04 stays under the 0.12 offset. In a type-4 zone like the Erudin
palace, a vertex's alpha is what lets the 0.5 ambient in, and the palace's
vertices have none. So indoor walls are lit by their own baked light and up
to three lights.

The directional term (scaled by A) is left out, because a zone without a sky
has no scene light (inferred).

## Which lights a draw takes

[R] A draw takes the first three lights of its list, in list order
(0x100756e0). [I] How the engine builds those lists isn't read. Here, each
mesh's list holds the lights within their radius of the mesh's box, nearest
first:

- the zone's placed lights, with the colour scaled by the light's level;
- the light the player carries, and those of the eight nearest others who
  carry one (ShowDynamicLights is on by default, eqgame.exe 0x4a3341).
  Each takes the Titanium light type's colour, with its range as R.

A mesh's colours are rewritten only when the lights its draw takes change,
for example when a torch moves near it.

## How this client draws it

- The engine's sum is worked out per vertex on the CPU, as the engine's
  vertex shader does it. The result goes into the mesh's vertex colours on
  unlit materials, which keep the zone's distance fog.
- The engine multiplies in gamma space. This renderer multiplies linear
  values, so each colour is converted by the sRGB curve first. A vertex's
  own product stays within 0.06 of the engine's on the 0-1 display scale.
  Between vertices the blend differs slightly. A material that multiplies
  in gamma space would close both.
- The scene camera has no tone curve, as the original has none. Colour
  grading, such as the night's exposure outdoors, still applies.

## What is inferred

These meshes take the base light alone, with no point lights:

- doors;
- placed objects drawn apart (blended ones) without a colour track of their
  own.

So a door beside a lamp looks darker than the wall around it.

Further inferences:

- A placement or mesh without colours takes no light of its own, with the
  full ambient weight.
- Blended surfaces take the same colours as opaque ones. Additive surfaces
  (glows) are drawn as before. The engine's alpha path isn't read.
- Boats in a no-sky zone are still lit by the renderer's own ambient light,
  set from the same zone ambient.

## Rich Lighting (enabled by default)

The quality-of-life setting Rich Lighting (`rich_lighting`) draws every
zone by this client's own look instead of the engine's
(`crates/eq-client-render/src/rich_light.rs`). It is not the original's and
claims no parity; with it off, everything above holds unchanged. Nothing in
it is set per zone: it works from each zone's own placed lights, baked light
and ambient, on any installed client (the Mac-era one too).

Zone surfaces draw with a lit material (`rich_light.wgsl`): the texture
times the vertex colour (the base), added as light the exposure doesn't
scale, plus Bevy's point lights per pixel, with a soft specular highlight.
The zone's placed lights are point lights, not the first three of a mesh's
list, with a strength of half the engine's 0.05 R² / d² term, no cap, a
smooth fade to nothing at 1.2 R, and their colours moved 30% toward a warm
white. Warm lights flicker by up to 10%. The 48 whose light comes nearest the
camera are drawn. The carried lights (the player's and those of the eight
nearest others) follow their bearers. The first casts soft shadows: 60% of
it is shadowed and 40% lights through, so a shadow is never black, and the
shadow maps are 512 texels a side, which blurs their edges. The lights are
worked out on a white surface and softly capped by luminance,
L / (1 + L / 1.5), before the texture multiplies them, so a torch against a
wall brightens it without washing its texture out. Outdoors the ceiling
rises by 2^-E, so it holds once the night's grading darkens the frame. The camera draws in high dynamic range with
a soft glow.

**In a zone without a sky** the base is the engine's base, as above, plus:

- 12% of the zone ambient on every vertex, as a fill;
- the wash: each placed light within 2 R of a vertex tints it by its own
  colour, fading smoothly with distance, overlapping lights giving their
  mean, at 60%. It keeps a room's colours (the palace's blues), which the
  engine gets from each mesh's third light at full strength, without that
  light's hard edge where meshes meet.

The camera takes the Reinhard luminance tone curve, so a bright pool rolls
off rather than clipping. Doors and shared models, which the engine's path
leaves with the base alone, take the point lights too.

**In a zone with a sky** the base stays the plain texture, so the day looks
as it does without the setting, with no tone curve. The lights are drawn at
30% of the indoor strength, scaled by the night's exposure (E stops, 0 by
day) by 2^-E - 1: nothing by day, and by night enough that once the night's
grading darkens the frame a light keeps 1 - 2^E of its strength while the
world around it darkens.

# Zone lighting

How the client lights zones on a Titanium installation. Two fields of the
zone header matter:

- **The time type decides the light.** Types 1, 2 and 5 follow the time of
  day, sun and ambient both; any other type has a fixed ambient and no sun.
- **The sky decides the dome** and where the fog colour comes from. It adds
  and removes no light.

This client draws a zone that has both a sky and a day by its own outdoor
look, as the module notes of `daylight.rs` describe. It draws every other
zone by the engine's sum below. That includes open zones a server sends
without a sky, such as Everfrost, and dungeons that follow the day, such as
Mistmoore: the header doesn't tell them apart, but the weight each vertex
carries does. A zone read from an EQG whose ground has light baked into it, such as
the newer Lavastorm, is drawn by the engine's sums whatever its sky, since its
textures alone are never its look ([below](#the-effects-of-an-eqg)). The Mac-era client's engine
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
prior black background.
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
  the table there gives types 1, 2 and 5 the 0.1 grey and no sun.
- [R] The original asks its sky system for the colour first, in a zone
  without a sky too, and uses the table without it. Here every zone takes the
  colours of its own sky in the installation's `Resources/Sky`, shown or not
  (`steady-sun-colour`, below), and the table only where they can't be read.
- Which hour indexes the table is inferred: the client takes the hour the
  sky follows.
- The ambient is then raised, channel by channel, to a floor. The floor
  comes from the observer's vision (set by 0x4917dd): 0.08 grey, or
  65/50/50 (/255) with infravision, or 80/80/120 (/255) with ultravision.
- eqgame.exe hands the engine the ambient at scene vtable +0xa4 and the
  floor at +0xa8.

**The floor fades where the ground is bright.** [R] 0x441295 hands the engine the
floor times 1 - L. L is how bright the zone's geometry by the player is: the mean
baked alpha of the first polygon that one of up to eight rays reaches (up, then
down, then 10 units to each side), of 256, at least 0.1, or 1 where none does
(EQGraphicsDX9.dll 0x100371f0, 0x10020290). It is measured once a second. It has
nothing to do with the light the player carries. [I] The rays up and down reach as
far as the zone does; four go to the sides.

**Labelled departure `floor-in-steps`.** The original eases L toward each new
measure over a second or two. Here a change writes the colours of the whole zone
again, so one of less than 0.05 waits. A larger one spreads over two seconds as the sun's
does, or shows at once where it would be seen spreading, which takes ultravision's floor.

## Each vertex (the single-pass effects)

Write Amb for the ambient and Dir for the sun's colour. Spec is the floor as faded
above plus **the ambient the zone's own file holds** (WLD 0x35, the fragment's one
word as a colour: 0x1001bde0, 0x10058460), each channel at most 1. That ambient is
black in most zones; North Kaladim, South Kaladim and the Erudin palace hold
0x333333. All three count whole: the halved copies the frame routine makes
(0x10076f20) are read by the multi-pass draw alone (0x10080da0).

Each zone vertex carries its own baked light from the zone file: one colour
per vertex of a terrain mesh (WLD 0x36), and for a placed object, one colour
per vertex of its model from the placement's colour track (0x15 → 0x33 →
0x32). Write V for the colour's RGB and A for its alpha. A terrain mesh without
colours is white with full alpha (0x1004d6f0).

| Drawn | Effect | Its sum |
| --- | --- | --- |
| An EQG's terrain | RegionC1 | max(0, (Amb × A + Spec − 0.12) × 1.111) + V + max(0, (Dir − 0.01) × 1.087) × max(0, N·L) × A |
| Classic terrain | RegionOldA where see-through; the rest by pictures, below | V + Spec + Amb × A + Dir × max(0, N·L) × A |
| Placed models | SModelC1 | the same, plus up to three point lights |
| Additive terrain | RegionC1 | none: its texture alone |

A point light adds its colour × min(0.05 R² / d², 2) × N·L, with no cutoff. R is
its radius and d its distance (0x100756e0).

The sum is saturated to 0-1 once. The texture is then multiplied by it
(texture stage 0 MODULATE), with no doubling.

In a zone the day doesn't light, most of what a vertex takes besides its own colour is
Spec, which its alpha doesn't hold back: an unlit corner of such a zone still shows
0.07 of its texture. In a type-4 zone like the Erudin palace, a vertex's alpha is what
lets the 0.5 ambient in, and the palace's vertices have none. So indoor walls are lit by
their own baked light, the floor and the file's ambient.

**Checked against pictures** of the original with an unlit Human, by dividing each by the
bare textures drawn from the same spot. [R] The program's tables name RegionC1 for solid
classic terrain too, and there are two builds of that effect. The one on the original
CDs has the plain sum. The newer one, which current installations hold, takes the 0.12
off, and by it Befallen's floors would be black. The pictures show those floors, though
the installation they come from holds the newer build, so this client draws classic
terrain by the plain sum. Why that installation doesn't follow its own file isn't known;
the inputs are the same as for the character in those pictures, whose dark side is black
as the newer effect for characters gives. The light beside the baked colour:

| Zone | The original's pictures | The plain sum | RegionC1's |
| --- | --- | --- | --- |
| North Kaladim, R, G and B | 0.257, 0.263, 0.255 | 0.272 | 0.169 |
| Befallen | 0.065 to 0.08 | 0.072 | 0 |

## The sun (eqgame.exe 0x4437e5)

[R] The program makes the scene's directional light at every zone load and
sets it by the time type every frame. No step tests the sky.

| Time type | Sun |
| --- | --- |
| 1, 2, 5 | The sky system's sun by day and moon by night, in direction and colour. Without the sky system, a grey hourly table at 0x78f618 |
| Any other | Black |

[R] The program works out the direction itself, in every zone and whatever
the sky (0x4439c0, 0x443c03). The sun turns a quarter of the way round every
six hours in one plane, and the moon is opposite. It is overhead at noon, rises in
the east and sets in the west: the direction is in the frame the zone file stores.

**Labelled departure `steady-sun-colour`.** [R] The sky system changes its
sun, moon and ambient colours only while a zone shows a sky. In a zone
without one, the original keeps the last sky's colours, or black if there was
none since login, so the light depends on where the player came from. This
client takes the colours that the zone's own installed sky has at the hour, so the
zone looks the same however the player arrived.

In the skies of a Titanium installation the sun and the moon are black, one part of 255 at
every hour, but for a few weathers, and the ambient is 229 grey from 10 AM to 4:30 PM
by the sky's hour. That hour runs one ahead of the one `/time` shows (see
`eq-client-assets/src/clock.rs`), so on the clock it is 9 AM to 3:30 PM. Open snow takes
the ambient alone and holds its light for as long. A picture of the original's Everfrost, some time after 11 AM, shows the same: no
surface is lit from above, the ice shows 0.82 to 0.83 of its texture where this sum gives
0.83 to 0.85, and the fog is 146, 168, 187 where the sum below gives 147, 170, 189.

[R] No region or zone flag keeps the sun out of a hall: the engine multiplies
both the ambient and the sun by the vertex's weight A, but not the point lights.
So open snow takes the day whole, while halls whose vertices carry little weight
stay dim.

The engine works this sum out on the graphics card every frame. This client writes it
into the vertex colours, so a change of the light means new colours for the whole zone.
The sun turns with each minute of the game's day (three seconds), which changes a colour
by a step or two of 255: such a change reaches the meshes over two seconds, a few each
frame. A change that would show between two meshes reaches them all in one frame.

## The effects of an EQG

An EQG's placed models and its ground blended from two pictures have effects of their
own (EQGraphicsDX9.dll). Its models take the sum above; Spec has no part from the file:

- **the blended ground** (RegionTerrain): 0.2 V + Spec + 2 Amb × A + Dir × max(0, N·L) × A
  and the carried lights. The sum is saturated and then multiplied by V
  again, so the baked colour tints all the light the ground takes. The blend of the
  pictures is doubled. [R]

Its other ground takes the RegionC1 sum. Its lava is drawn without light: the
original lights lava only where its picture is opaque and shows its glow elsewhere
(RegionLava), and most of the picture isn't.

**What pictures of the original decide.** [I] Lavastorm at noon and at midnight, with a
lantern and without, settles two things the reads leave open:

- the ground takes carried lights: near them it reaches by night the brightness it has by
  day, no more;
- the baked colour takes the place of the loader's grey (0x808080), so it isn't
  multiplied by that as well: the colours round the arrival are about 60 of 255, and only
  doubled do they reach what noon shows.

A blended ground without baked light keeps the grey, which undoes the doubling. A ground
mesh whose list doesn't fit takes 0x1f1f1f (0x10021260).

**The day.** [R] In a zone with a sky the ambient, the sun and the moon are the sky's own
(`Resources/Sky`): `sky.ini` names the zone's weather, `weather.ini` that weather's
colour maps and when each begins, and the last column of a map holds the three colours and the fog's.
Lavastorm's sun and moon are all but black there. This client reads them for these zones
(`sky_light.rs`), and takes the program's tables where they can't be read. The scene
isn't darkened again at night, and characters stand in the zone's ambient, as in every
zone drawn by the engine's sums.

## Which lights a draw takes

- **Placed models** [R]: the three strongest where the model stands, by radius over
  squared distance, however far (0x1000bb70), of the lights marked to reach every
  object (light +0x64). Carried lights are marked (0x10058c80). A classic zone's own
  lights are not (0x1001c03a), so they light its characters alone. An EQG's are where
  their name says so (0x10053bcd); here all of an EQG's lights count.
- **Characters** [R]: the three strongest of the zone's lights and the carried ones
  where they stand, ranked the same way (object +0x2c, 0x10009e60).
- **Terrain** [R]: none of the zone's lights. Its draw uploads no lights at all
  (0x100761a0).
- **Terrain near a carried light** [I]: pictures of the original show it lit all the
  same, in North Kaladim and in Lavastorm. The likely way is that terrain is drawn with
  the values the last model of the same effect left behind. Here terrain takes the
  three carried lights strongest where the player stands.

The carried lights are the player's and those of the eight nearest others who carry one
(ShowDynamicLights is on by default, eqgame.exe 0x4a3341). Each takes the Titanium light
type's colour, with its range as R. [R] A flame (types 1, 2, 4, 6 and 8) goes out while
its bearer's origin is in water or lava; a magic light burns on.

A mesh's colours are rewritten only when the lights its draw takes have changed
enough for a vertex to show it, as when a torch moves near it: two steps of 255 in its
light, which is up to four on ground with bright baked colours. The meshes near a moving
torch take turns, half of them each frame: each writing sends the whole mesh to the
graphics card.

## Characters

A character's mesh has no light of its own, so its light all comes from the zone.
L here is how bright the ground around *it* is, measured as for the player's floor: at
least 0.1, eased over a quarter second (vtable +0xb4, 0x100371f0).

- [R] Ambient, for each character (0x100756e0): A = min(1, ambient × L + floor + zone
  file's ambient). Only the zone's ambient is dimmed.
- [R] The effect (`SkinMeshOld`), at each vertex:
  max(0, (A - 0.1) × 1.111) + max(0, sun × L - 0.005) × N·L + three lights, each by
  min(2, 0.05 R² / d²) × N·L. The lights aren't dimmed.
- [R] Where A is bluer than it is red and its blue passes 0.3, the sum's blue becomes the
  larger of itself and 8 × (blue - red). Ultravision's floor does that, so characters
  stand out in blue to it.
- [I] That classic characters are drawn with that effect, and that their lights fall off by
  0.05 R² rather than by R.
- [I] What a character holds is drawn as a placed model, so L doesn't dim it.
- Not here: the effect's tint, whose use hasn't been traced.

The effect files read are those of a P99 install and carry its own mark, so a stock
Titanium's may differ. A picture of the original's North Kaladim by day fits: away from the
lights a Human shows about a quarter of its texture, where the sum gives 0.28, and what it
holds is bright. In Lavastorm at midnight a Human's back is 0, 0, 1 of 255.

`actor_light.rs` works this out for each character, body and held items apart. Many
characters share a mesh and a material, so each drawn part names a row of one small
picture in its mesh tag, and the row holds its light. An unlit material has no use for its
emissive texture, so that picture sits there, and an edit to Bevy's shader
(`shader_edits.rs`) adds the light up. The sum is worked out at each pixel, where the
original's is at each vertex. There is room for 512 characters; any past those show their
textures whole.

This holds for every zone the sum above draws. With Rich Lighting each character, and
what it holds, takes the room's glow on top, so it doesn't stand black before lit walls:
the light baked into the ground below it, and the wash its walls get from the lamps near
it. The lift of the blue is left out there, as a coloured room would set it off.
Elsewhere, with
See the World Clearly, and with Use Advanced Lighting off, characters show their textures
whole. So do the figures in the windows and at character select. Items on the ground still
do as well: which lights reach them isn't read.

## The fog (eqgame.exe 0x4940e1, 0x44104c)

[R] The fog ends at the far clip distance in every zone, so it moves with the Far Clip
Plane setting. The zone header's two distances give only its depth: it starts at the clip
less that, or at the camera. Where the time type is 1, 2 or 5 the near one counts as at
least 30 and the far one as at least 105. A header with neither has a depth of 49.

[R] While a zone shows a sky and the sky is drawn, the fog takes the sky's colour. Else it
takes the header's, where black means a light grey (192 of 255).

[R] Where the time type is 1, 2 or 5, that header's colour is dimmed every frame
(0x441295). With the zone's ambient A at that hour, its mean over the three channels M, and
L of the ground by the player as in the floor:

- fog = max(header × A × M × L, header × floor × (1 - L) × L), and each product drops the
  fraction of a byte.

So open snow whitens and darkens with the hour, and in a hall, where L is a tenth, next to
nothing is left of it. Pictures of the original show both: Everfrost's fog is 146, 168, 187
toward noon where the header says 200, 230, 255, and North Kaladim's brown header leaves no
brown on its walls. Other time types keep the header's colour as it is.

**Labelled departure `fog-dark-at-night`.** [R] The dimmed colour goes through the same
step that turns black into light grey, so read literally a hall by night, where nothing is
left of the colour, would fill with grey. No picture of the original shows that, so here it
stays black. Everfrost's hills keep a little blue at midnight and aren't touched by it.

[R] It runs linearly in view depth, not in distance from the eye, and blends the finished
pixel toward its colour in display values (0x1007da20). Bevy does neither, and every
surface goes through its one function, so `display_fog.rs` edits Bevy's shader as it is
loaded (`shader_edits.rs`). A test fails when a new Bevy no longer holds the lines it edits. This holds for
every zone and every installed client.

A zone drawn by this client's outdoor look keeps its own mix of the header's colour and the
sky it draws, with the original's distances.

### Under water (eqgame.exe 0x57012d, 0x441733, 0x4940e1, 0x44104c)

[R] While the camera is in a liquid, the fog is the liquid's and not the zone's. The kind is
the one movement goes by, asked for the camera's place each frame (0x43a292). Neither the
header, the sky nor the Far Clip Plane counts, and the sky's dome isn't drawn. The colour is
dimmed by the hour like a header's, above, whatever the time type, and held to a byte
afterwards, so more than 255 is a colour that stays strong in poor light.

| Region | Kind | Colour | Distances |
| --- | --- | --- | --- |
| `WT`, water | 5 | 240, 570, 370 | 0 to 300 |
| `SL`, slime | 6 | 57, 57, 0 | 0 to 50 |
| `LA`, lava | 7 | 2550, 0, 0 | 0 to 50 |
| `VW`, cold water | 8 | 0, 0, 125 | 0 to 50 |
| `W2` | 9 | 49, 52, 62 | 90 to 100 |
| `W3` | 10 | 179, 193, 227 | 0 to 400 |

So water by day is a bright green-blue, and at midnight nearly black. No picture of the
original under water has been compared yet. This is drawn with Better Water off, which has
a haze of its own, and See the World Clearly takes it away with the rest of the fog. The
colour is what the screen shows: the night's grading of the outdoor look is taken off it first.

## How this client draws it

- The engine's sum is worked out per vertex on the CPU, as the engine's
  vertex shader does it. The result goes into the mesh's vertex colours on
  unlit materials, which keep the zone's distance fog.
- The engine multiplies the texture by the light in gamma space, where Bevy multiplies
  linear values, which leaves next to nothing of a dark texture in a dark hall: 8 of 255
  come out as 2. So the vertex colours of a zone hold the light in the display's
  values, blended between vertices as the engine blends it, and an edit to Bevy's shader
  multiplies the texture by them as the engine does (`actor_light::takes_vertex_light`).
- The scene camera has no tone curve, as the original has none. Colour
  grading, such as the night's exposure outdoors, still applies.

## What is inferred

Doors take the base light alone, with no sun and no point lights, and so do placed
objects drawn apart (blended ones) without a colour track of their own. So a door
beside a torch looks darker than the wall around it.

Further inferences:

- A placed object without colours takes no light of its own, with the full
  ambient weight.
- Boats in these zones are still lit by the renderer's own ambient light, set
  from the same zone ambient. They take no sun, by day too: the renderer's own sun is out in every
  zone drawn by the sum. With Rich Lighting it would light the zone's surfaces a
  second time, on top of the sun in their vertex colours and without its weight.

## Rich Lighting (enabled by default)

The quality-of-life setting Rich Lighting (`rich_lighting`) draws every
zone by this client's own look instead of the engine's
(`crates/eq-client-world/src/rich_light.rs`). It is not the original's and
claims no parity; with it off, everything above holds unchanged. Nothing in
it is set per zone: it works from each zone's own placed lights, baked light
and ambient, on any installed client (the Mac-era one too).

Zone surfaces draw with a lit material (`rich_light.wesl`): the texture
times the vertex colour (the base), added as light the exposure doesn't
scale, plus Bevy's point lights per pixel, with a soft specular highlight.
The zone's placed lights are point lights, with a strength of half the engine's 0.05 R²
/ d² term, no cap, a smooth fade to nothing at 1.2 R, and their colours moved 30% toward
a warm white. Warm lights flicker by up to 10%. The 48 whose light comes nearest the
camera are drawn. The carried lights (the player's and those of the eight nearest
others) follow their bearers. The first casts soft shadows: 60% of it is shadowed and
40% lights through, so a shadow is never black, and the shadow maps are 512 texels a
side, which blurs their edges. The lights are worked out on a white surface and softly
capped by luminance, L / (1 + L / 1.5), before the texture multiplies them, so a torch
against a wall brightens it without washing its texture out. Outdoors the ceiling rises
by 2^-E, so it holds once the night's grading darkens the frame. The camera draws in
high dynamic range with a soft glow.

**In a zone drawn by the engine's sum** the base is that sum's ambient, sun and
baked light, plus:

- 12% of the zone ambient that a vertex's alpha holds back, as a fill: ground
  in the open already takes all of it, and more would wash out snow at noon;
- the wash: each placed light within 2 R of a vertex tints it by its own
  colour, fading smoothly with distance, overlapping lights giving their
  mean, at 60%. The original's walls take nothing from the lamps.

Where the zone's light doesn't follow the day, the camera takes the Reinhard luminance
tone curve, so a bright pool rolls off rather than clipping. By day the curve would grey
the light the sum gives, and most of all snow at noon, so a zone with a day has none. There the
lights keep to the room the base leaves below white, max(lit) / (1 + max(lit) / room), so
snow beside a torch keeps its texture and by noon a lamp adds next to nothing to it.
Doors and shared models, which the engine's path
leaves with the base alone, take the point lights too.

**In a zone with a sky and a day** the base stays the plain texture, so the day looks
as it does without the setting, with no tone curve. The lights are drawn at
30% of the indoor strength, scaled by the night's exposure (E stops, 0 by
day) by 2^-E - 1: nothing by day, and by night enough that once the night's
grading darkens the frame a light keeps 1 - 2^E of its strength while the
world around it darkens.

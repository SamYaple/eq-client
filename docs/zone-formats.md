# Ordinary zone archives

A zone's own archive is chosen from the installed files, one player choice and
the server's list of zone lines, the same way for every zone. No zone and no
server is named in the rule.

1. The archive of the version chosen below, classic (S3D) or revamped (EQG),
   when it is installed.
   An EQG with no zone descriptor in it or beside it places nothing and does not
   count beside a classic archive.
2. Otherwise the other archive, when that one is installed. The EQG is read
   through a bounded route for a first local geometry and region view.
3. Otherwise the read reports the missing classic archive.

The rule lives in one function, `archives::zone_file`. A Titanium-family
installation has Bazaar only as an EQG and uses it under either choice. The
choice matters for the zones it carries both ways: Lavastorm, Nektulos, the Arena
and two tutorial zones.

The original program (`eqgame.exe` 0x444116) always tries the EQG first and
takes the S3D only when that load fails, which an archive with no descriptor
does not make it do. This client asks the server instead, because a player in
the version the server does not run arrives under its floor or in its lava.

No server says which version of a zone it runs, but each lists the numbers of
that version's zone lines right after it admits the player, and the two versions
number theirs apart: Lavastorm's EQG has 10 to 60, and a server running the
classic zone lists 1, 2, 25 and so on. `layout_on_server` loads the version with
more of its own numbers on the list, whatever the option says. More, not all,
since a server may list lines a file lacks. The option settles only what the
list cannot: a tie, and an EQG without numbered zone lines. A server that lists
none of the EQG's numbers gets the classic zone. Some classic zones have no
numbered lines, as Nektulos, so one of the EQG's on the list is enough there.
The load waits for the list for ten seconds at most and then takes the classic
zone. The log names the three lists and the choice each time.

The option belongs to the character and is read as a zone starts loading. The
scene, its collision and regions, the walking map built over them and the
session's own reads all follow that one choice, which the loaded zone carries
(`ZoneAsset::layout`, `LayoutInForce`), until the next zone. Each version keeps
a walking map of its own on disk. The login screen's walking-map batch runs
before a character is chosen and covers the default layout. The offline viewer
and the character select preview have no server to ask and follow the option.

A chosen EQG that is malformed, inaccessible or unsupported reports an error
instead of quietly loading another world. This is a conservative admission
policy, not a claim to reproduce every original partial-archive fallback. An
EQG beside a classic archive is not read and cannot break the zone.

Scene geometry, collision-only reads, region reads and navigation discovery
share that choice. The supported profile requires one raw terrain root,
complete boneless model definitions, supported ordinary/passable face flags,
finite geometry and representable positive-scale placements. Unread skeletons,
actor lists, extra terrain roots, ambiguous model identities and region
transforms or zone-line numbers that cannot be represented are refused. Navigation checks the current geometry and liquid
identity rather than trusting a cache entry from a different source. Moving
an ATP boundary alone does not alter the walkable mesh.

The descriptor is the file beside the archive with the archive's name and the
extension `.zon`, in any case, or without one the archive's own `.zon` member,
whatever its name: the original looks for the extension and never compares the
name with the zone (`EQGraphicsDX9.dll` 0x10054d10). The one beside is version 2
and the member version 1, and either in the other's place is refused. They hold
the same records but for two things: version 2 gives every placement its own
vertex colors, and its first placement is the terrain's and places no model.

Those colors are the light baked into the zone, one for each vertex of the mesh. In
a zone of the other version they are lists of their own in the archive (`EQGP`,
`.lit`), one named for the terrain and one for each placement. A list of another
length than its mesh is dropped, as the original drops it (0x10052720). Where the
ground has one, the zone is lit by the effects of an EQG
([Zone lighting](zone-lighting.md#the-effects-of-an-eqg)).

Its region volumes take their meaning from their tags by the same rules as a
classic zone's regions, since the original reads both through one callback:
`AWT`, `ALV` and `AVW` volumes are water, lava and Velious water, and `ATP`
volumes are zone lines, numbered by the digits after the prefix or zero without
any. A zone line whose number no reference can hold, or whose tag is damaged
right after the prefix, refuses the zone rather than losing an exit; a volume
with any other unknown tag is dry. Where volumes overlap, the one listed first
decides. More than 1,024 volumes, or 128 in one place, are refused.

The actor catalog includes supported model definitions from the selected
archive even when the descriptor does not place them. Catalog membership does
not create static placements or floor collision. Additional actor archives
listed by installation sidecars are not imported by this route.

Ground whose material names two detail pictures and a coverage picture instead
of a diffuse one (`Opaque_MaxTerrain.fx`, four fifths of Lavastorm's terrain) is
drawn as the original's `RegionTerrain` effect draws it: each picture by the
vertex's share of it, which the mesh keeps as its second texture coordinates,
summed, doubled and multiplied by the coverage picture, whose own coordinates run
at `e_fCoverageScale` times the others', and then by its light. The doubling is
undone here: the ground of the original's Lavastorm is no brighter in pictures of it,
which fits the 0x808080 the loader gives every vertex beside its baked colour
(0x10052720) (inferred). That this effect serves the material is inferred from its
parameters, which match no other's (`blended_ground.rs`, `rich_light.wesl`). Where
the ground has baked light, all of it but the lava is split by the squares of a grid 256
units a side, so that each piece takes the lights near it.

A surface whose picture is not in the archive is drawn a plain grey and named
once in the log. The original looks only in the archive too, and draws the
surface with no picture at all (`EQGraphicsDX9.dll` 0x1004f7a0, 0x100022d0).

Every other material is drawn with its diffuse picture alone. Its shader's name
says how it meets the scene behind it, by the original's order of words
(`EQGraphicsDX9.dll` 0x10016ab0): `Chroma` materials, such as leaves, are cut out
by the picture's alpha, `Alpha` ones blend by it, `AddAlpha` ones add, and the
rest are solid. The descriptor's static point lights are read. The view does not reproduce secondary-texture,
normal-map or glow shader behavior. This is not complete original graphics
support. None of these visual limitations changes the mandatory static
collision or region admission checks. Collision-only and region reads do not
decode images.

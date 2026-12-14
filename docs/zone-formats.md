# Ordinary zone archives

A zone's own archive is chosen from the installed files alone, the same way
for every zone. No zone is named in the rule, and the choice does not depend
on the server or its reported zone version: the same installation gives the
same world everywhere.

1. If the zone's classic S3D archive is installed, the zone uses it.
2. Otherwise, if the zone's EQG is installed, the zone uses it, read through
   a bounded EQGZ1 route for a first local geometry and region view.
3. Otherwise the read reports the missing classic archive.

The rule lives in one function, `archives::zone_file`. In practice a
Titanium-family installation has Bazaar only as an EQG and uses it; an
installation with a classic Bazaar uses that; the zones a Titanium-family
installation carries in both formats keep their classic archive.

[inferred] The original program is understood to take the EQG when both
files are installed. The classic archive wins here because the EQG route
below covers a bounded static profile only. Changing that order, or taking in
a zone layout told by a server, is a change to that one function.

A chosen EQG that is malformed, inaccessible or unsupported reports an error
instead of quietly loading another world. This is a conservative admission
policy, not a claim to reproduce every original partial-archive fallback. An
EQG beside a classic archive is not read and cannot break the zone.

Scene geometry, collision-only reads, region reads and navigation discovery
share that choice. The supported EQGZ1 profile requires one raw terrain root,
complete boneless model definitions, supported ordinary/passable face flags,
finite geometry and representable positive-scale placements. Unread skeletons,
actor lists, extra terrain roots, ambiguous model identities and unsupported
region forms are refused. Navigation checks the current geometry and liquid
identity rather than trusting a cache entry from a different source. Moving
an ATP boundary alone does not alter the walkable mesh.

The actor catalog includes supported model definitions from the selected
archive even when the descriptor does not place them. Catalog membership does
not create static placements or floor collision. Additional actor archives
listed by installation sidecars are not imported by this route.

The initial EQG view uses the existing diffuse-only, opaque material
presentation and supported static descriptor point lights. It omits EQGP
packed baked light and does not reproduce chroma-key, secondary-texture,
normal-map or glow shader behavior. This is not complete original graphics
support. None of these visual limitations changes the mandatory static
collision or region admission checks. Collision-only and region reads do not
decode images.

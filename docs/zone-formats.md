# Ordinary zone archives

Classic zones use their S3D archive as before. Bazaar also has a bounded
EQGZ1 route for a first local geometry and region view. Other EQGs remain
inputs to the explicit reader; installing one does not replace an ordinary
classic zone. Selection does not depend on the server or its reported zone
version.

For Bazaar, a present EQG takes precedence over S3D. If the EQG is absent,
the classic path remains available. A present but malformed, inaccessible or
unsupported EQG reports an error instead of quietly loading another world.
This is a conservative admission policy, not a claim to reproduce every
original partial-archive fallback.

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

The initial Bazaar view uses the existing diffuse-only, opaque material
presentation and supported static descriptor point lights. It omits EQGP
packed baked light and does not reproduce chroma-key, secondary-texture,
normal-map or glow shader behavior. This is not complete original graphics
support. None of these visual limitations changes the mandatory static
collision or region admission checks. Collision-only and region reads do not
decode images.

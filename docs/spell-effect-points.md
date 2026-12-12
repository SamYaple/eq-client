# Spell effect attachments

Ordinary spell starts, landings and received stage controllers share the
installed effect reader's origin/point resolver. Named points use current
skeleton transforms; held-item anchors and model bounds do not substitute for
spell points. Chest alias selection already supported the authored chest track
and its alternate; regression coverage preserves their lookup priority.
Each spray retains the point or actor context chosen at creation. A fallback
does not switch to a different newly available point on a later frame.

Initial point decisions distinguish a fixed position, a moving model attachment
and a skipped row. Eyes without the requested point do not create a spray.
An absent mouth point keeps actor context without trying the default point.
The model's default point remains the fallback for ordinary missing limbs.
Fixed positions do not move when a model subsequently moves. Existing finite
particle clocks and actor/admission cleanup remain independent of attachment
availability.

[I] Concrete coordinates depend on the current installed model and pose. No
universal chest fraction is supplied for missing data. The ordinary cast/landing
routes do not provide the special native callers' explicit position vector or
object context; rows requiring those absent inputs are skipped rather than
borrowing another argument. Received stage controllers do provide their first
actor's position. The unrelated special stage index has no inferred meaning or
new public entry point.

[I] The positional ground adapter uses the existing scene terrain service. Its
query begins at the selected spawn's position with the small vertical offset;
the resulting horizontal position may come from a chest point. This is not a
claim that the terrain service implements the original cached sphere, callback
filters or sentinel behavior. Missing terrain stays unavailable. Particle
simulation, optional effects and installed model completeness remain separate
from this attachment correction.

Synthetic tests cover point/origin selection, fallback and skip distinctions,
authored chest alias precedence, moving named transforms and independent fixed
anchors. Existing asset-free lifetime controls use actual spell-point entities
to exercise body replacement and expiration. No gameplay or visual-equivalence
result is implied by these tests.

Stage iteration preserves the signed minimum-level word and checks every row
in order. The current first actor supplies the effective level; a non-player
kind or missing first actor uses one. A second actor's level and a landing's
reported caster-level hint do not replace it. Ordinary stage indexes remain
bounded to the three file stages; the ordinary entry and received controller
also require their first actor before running a stage. The low-level level
fallback does not bypass those caller guards. [I] Individual emitter IDs and thresholds
come from the installed files, not a universal spell-to-level mapping.

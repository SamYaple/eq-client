# Find Person graphics groundwork

`eq_client_assets::path_style::Style::read_titanium` reads the user's installed
`SpellEffects/Path.ini`. It loads no images and provides no bundled style or
substitute shape. `ShapeSet` names a section whose keys name the shape sections;
each shape supplies its own closed cross-section, scale, twist, color and UV
scale. Missing values use the reader's defaults; invalid explicit values fail.
Limits on file bytes, counts and finite numbers are defensive reader policy.
File-order section enumeration and an exact shared seam do not claim the
original hash table's draw order or identical floating-point rounding.

The low-level `eq_client_render::find_path::sweep` interface consumes prepared
graphics samples independently of the optional registered presentation layer
(see [Find Person presentation integration](find-person-presentation.md)).
It takes points in raw native
`(world Y, world X, up)` coordinates and converts the output exactly once.
It applies the section's axis-angle transform using the native row-vector
convention, scale, byte color products and longitudinal/circumferential UVs.
At zero twist the section stays in its authored plane; it is not replaced
with a camera-facing quad or a perpendicular ring. Triangle-list topology
preserves the generated strip order; a future backend must establish its
own culling, blend, depth, filtering and texture readiness rules.

The low-level caller supplies centerline interpolation, terrain/floor decisions,
sample tangents, phase/scale/twist evaluation, distance opacity and growth; the
registered presentation now prepares those inputs. Optional sound/emitters
remain separate. `Style::floor_lift` only multiplies a confirmed local
model's already scaled `ROffset` by `FloorOffset`. It does not query terrain,
substitute a body-height estimate or modify an actor position. Zero tangents
and repeated neighboring samples are conservatively rejected, without an
invented orientation fallback. This is not a claim of complete native parity.

`ReceivedPath` holds explicitly unattributed graphics for a caller-confirmed
admission. An intentional request enables receipt; End Find clears local
geometry and animation and ignores late geometry until another intentional
request. Admission replacement/departure clears it too. No target name,
request identifier, acknowledgment, send, server success or timeout is inferred.
An older reply after a new request remains uncorrelated. The local `/find`
planner and its state are independent.

`FrameClock` receives only the successfully loaded image count. It advances
once after elapsed time is strictly greater than `Duration`, waits at equality,
and does not catch up after a stall. Zero ready frames means no image. A future
adapter must rebuild the ready-frame vector and restart the clock when style
or image residency changes, and clear its render entities when the lifecycle
ends. The registered presentation implements that ownership. A CPU mesh alone
does not authorize a draw.

The synthetic tests cover parsing, multiple sections, asymmetric coordinates,
scale/twist, UV seams, byte colors, budgets and malformed input, strict texture
timing, End Find/late receipts and admission replacement. The opt-in
`installed_path_style_reads_named_sections_and_local_frame_names` control reads
`EQ_PROBE_INSTALL` without copying assets. It checks parsing only, not image
decoding, GPU rendering, navigation or live server compatibility.

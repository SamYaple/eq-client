# Screenshot checks for looks

`eq-visual-check` catches changes to how the client looks. It draws a fixed set
of offline scenes with the client's own `--screenshot` mode, compares each
picture with an approved one, and reports the scenes that changed. No server is
involved, and it never takes focus: the client draws in a hidden window and
exits.

The pictures show the installation's art, so neither they nor the approved
baselines belong in this repository. Keep them beside your installation's
other private files. Only the scene list, [`visual-checks/scenes.json`](../visual-checks/scenes.json),
is kept here.

## Running

Capture with a built client, then compare with the approved set:

```console
cargo run -p eq-visual-check --release --locked -- capture --client target/release/eq-client --eq-dir "/path/to/EverQuest" --out run
cargo run -p eq-visual-check --release --locked -- compare --expected baselines --actual run/r1 --out run/compare
```

`compare` exits with 1 when any scene differs or is missing. It writes
`summary.md`, `report.json` and, for each failing scene, `<scene>-diff.png`:
the new picture dimmed to grey with changed pixels red, masked regions tinted
blue and failing tiles outlined yellow. A scene with no approved picture is
reported as `new`.

It also copies the pictures it compared into `baseline/` and `new/` beside
the report and writes `review.html`, a page with each scene's approved
picture, new picture and diff side by side and what the scene guards. Comparing
with an empty folder gives the page for approving a first set.

`--only zone,ui-bank` limits any command to scenes whose names start with one
of the prefixes. `capture --settings-profile DIR` copies a settings folder
fresh for every scene; without it every scene starts from an empty one.
[`visual-checks/profile`](../visual-checks/profile) turns off the Alarm
window, which the Titanium program offers at a run's first world entry and
which would otherwise cover the windows a scene guards:

```console
cargo run -p eq-visual-check --release --locked -- capture --client target/release/eq-client --eq-dir "/path/to/EverQuest" --settings-profile visual-checks/profile --out run
```

The client logs each offline start as `Offline start` with its `/loc`
coordinates, which a scene's `start` can repeat.

## Noise

Some things move on their own between identical runs: flames, lantern
flicker, rain and snow. A screenshot of character selection keeps the framed
view and counts down from when the character stands in view, so it repeats. Capture with `--repeat 3` and compare the repeats with each other
(`--expected run/r1 --actual run/r2`) to see which scenes are noisy. Give a
noisy region a mask, `[x, y, width, height]` in picture pixels, or loosen
that scene's tolerance. Where the character stands close to the camera, its
idle pose moves its outline by a pixel between runs; those scenes allow a
quarter of a tile to change, which still catches anything larger than an
outline. The underwater scene allows the same: its light shafts keep moving, so
their edges differ by the few frames between two captures.

## Tolerance

A pixel counts as changed when any colour channel moves more than `channel`
(0 to 255). A scene fails when:

- more than `changed_fraction` of its unmasked pixels changed;
- any `tile` x `tile` square has more than `tile_fraction` of its pixels
  changed, which catches small local breaks such as a see-through window edge
  that the whole-picture share hides; or
- its mean brightness moved more than `mean_luma`, which catches a scene drawn
  evenly darker or lighter.

The scene file's `defaults.tolerance` applies to every scene; a scene's own
`tolerance` changes only the values it names.

## Approving

A baseline changes only when a person has looked at the new picture and
approved it. `approve` copies the named scenes' new pictures over their
baselines and adds a line per scene to the baselines' `APPROVALS.tsv`: when,
which scene, the client commit and who approved it.

```console
cargo run -p eq-visual-check --release --locked -- approve --actual run/r1 --baselines baselines --scene ui-bank --commit 1b8bb71d --approved-by "reviewer name, review page"
```

## Scene list

Each scene names a `zone` and says what it `guards`. It may set a `start`
spot `[x, y]` or `[x, y, z]`, a `heading` (0 to 512, 0 north), a
`camera_distance`, offline previews in `demo` (`player`, `entities`,
`inventory`, `bank`, `spellbook`, `character_select`, `loot`, `merchant`,
`trade`), a `weather` held steady
for the whole capture (`light_rain`, `heavy_rain`, `snow`), a
`character_model`, `settle_seconds` before the capture, extra `force_qol`
looks, `terrain_only`, `masks` and `tolerance`. The defaults set the window
size, settle time, looks forced on for every scene and the longest a capture may
take. See [assets and offline previews](assets.md) for what each preview
shows.

A scene without `weather` has none: offline zones get no weather report, so
rain or snow can't add noise to a picture that isn't about weather.

A zone scene uses the `player` preview: without a player in the zone, the
compass, the character's name and the group window stay empty. `loot`,
`merchant` and `trade` each open one window, so a scene names only one.

`sky` gives a zone scene the sky `kind`, `time_type`, `fog` colour and `fog_range`
its server sends, with the zone's least and greatest `clip` distance. The original's
fog ends between those two, by the Far Clip Plane setting: 75% in a fresh profile,
from the installation's `eqclient.ini`. It needs the `player` preview. Without `sky` the zone is lit
as noon outdoors, below ground too. The values in the scene file come from an
EQEmu server's zone table, so another server's fog may differ. East
Freeport's fog and both clip distances are pushed back from 450 to 1200, because the server's
hide the harbour the scene is there to show.

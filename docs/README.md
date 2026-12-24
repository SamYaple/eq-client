# Client documentation

[Project overview and quick start](../README.md)

| Guide | What it covers |
| --- | --- |
| [Playing on Windows](playing.md) | Installing the client, the first start, what to expect and how to report a problem |
| [Logging in](login.md) | Installations, presets, world/character selection, optional environment configuration |
| [Controls, maps and chat](controls.md) | Key bindings, free camera, windows, entity maps, chat and links |
| [Detachable chat tabs](chat-tabs.md) | Reordering, detaching and docking chat tabs, and where each character's arrangement is kept |
| [Gameplay](gameplay.md) | Movement/zoning, inventory, banking, spells, combat and interaction |
| [Movement readiness](movement-input-readiness.md) | When movement may start, what stops it, and the live checks still to run |
| [Own-player animation](own-jump-animation.md) | When the player's own jump clip starts and ends, which clip walks, runs and backs up, how swings and hits play over them, and how a character stands between swings |
| [Surface swimming parity](movement-parity.md) | Clear-water continuation, evidence, fallback scope and validation gates |
| [EqMac levels](eqmac-levels.md) | Character level for gates and the own spawn's displayed level |
| [EqMac abilities](eqmac-abilities.md) | Skill ranks, ability menus and recovery |
| [Guild roster](guild-roster.md) | Roster data and available guild actions |
| [Named character deletion](character-deletion.md) | Who owns a deletion request, its confirmation and what a result can establish |
| [Find Person window](find-person-presentation.md) | Using Find PC, and how its path is shown and cleared |
| [Find Person path](find-path-groundwork.md) | How the installed path style is read and its shape built |
| [EQMac loot receipts](eqmac-loot-receipts.md) | What a corpse item's removal does and does not prove |
| [Installed spell providers](spell-providers.md) | How installed spells and the server's own registrations combine |
| [Spell effect points](spell-effect-points.md) | Where on a model a spell's particles start |
| [Consider presentation](consider-presentation.md) | Which color and phrase a consider shows, and the unpatched Titanium path |
| [Terrain materials](terrain-materials.md) | Material sidedness and animated textures |
| [Settings](settings.md) | Per-character files, display options and quality-of-life choices |
| [Departures](departures.md) | Known differences from the original client that have no setting |
| [Titanium Options audit](titanium-options-audit.md) | Native tabs, working controls, missing bindings and placement differences |
| [Zone lighting](zone-lighting.md) | How a zone's time type and sky light it, and the original engine's sum for zones without both |
| [Zone file formats](zone-formats.md) | Which of a zone's installed archives the client reads |
| [Assets and offline previews](assets.md) | Installed assets, rendering limits, synthetic demos and screenshots |
| [Screenshot checks for looks](visual-checks.md) | Offline scenes compared with approved pictures to catch look regressions |
| [Script workbench](scripts/README.md) | In-game editing, examples, language, UI targets and execution controls |
| [Support and validation](../SUPPORT.md) | What this client adds to the server feature table, its limits and evidence requirements |
| [Architecture](../ARCHITECTURE.md) | Module ownership, command flow, async work and extension contracts |
| [Interface timing replays](ui-replay.md) | Recording which frame input and updates fell in, and replaying it offline in a test |
| [Crash and hang reports](crash-reports.md) | What the client writes on this PC when it panics, hangs or ends without a word, and how to file a report |
| [Development](development.md) | Builds, checks, dependency updates and documentation maintenance |
| [Releasing](releasing.md) | How a version is built, checked and published |

Start the client normally to play and use Scripts from an already logged-in
character. Command-line automation and offline previews are optional workflows.

The in-game Help tab embeds the workbench overview and its seven linked help
articles. The [script observations guide](scripts/observations.md) is a separate
repository reference.

Custom skin authors can use the optional [skin extensions](skin-extensions.md).

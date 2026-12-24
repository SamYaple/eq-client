# eq-client

A native EverQuest client written in Rust. The goal is a client that can stand
in for the original one for daily play on Project 1999 (P99), stock EQEmu,
Project Quarm and stock TAKP servers.

The client draws the game in 3D with a chase camera and first person, using the
EverQuest installation you supply. Networking comes from the
[`eq-network`](https://github.com/eq-p99-tools/eq-network) libraries. No game
assets are included in this repository or its builds.

The client uses the original client for each generation as its reference. The
network session selects the server policy and advertises the actions available.
The [settings guide](docs/settings.md) lists optional helpers and their defaults.

The project is under active development. Each feature is described in three
stages: implemented in code, offered by a server's policy, and verified live on
that server. The [support and validation](SUPPORT.md) page keeps those apart for
each server.

## Servers

| Server | Installation the client reads | Protocol |
| --- | --- | --- |
| Project 1999 | Titanium | Titanium, with P99's protection |
| EQEmu (stock) | Titanium | Titanium |
| Project Quarm | TAKP | EQMac |
| TAKP (stock) | TAKP | EQMac |

What a session offers depends on the server type, and the client greys out
anything the session does not offer. The networking library decides which
features each server type gets, and its
[feature table](https://github.com/eq-p99-tools/eq-network#what-each-server-type-offers)
lists every one. An offered feature may still wait for its first check on that
server. [SUPPORT.md](SUPPORT.md#what-each-server-offers) has what this client
adds to that table.

## What it does

- **Logging in:** login presets for each server, the world list, character
  selection that shows the chosen character dressed at its last known location
  in the same zone (or a curated spot when no matching history exists),
  and character
  creation with faces, hair and other appearance choices drawn from your
  installation. See [Logging in](docs/login.md).
- **Moving around:** walking, running, jumping, falling, ducking and sitting;
  swimming that follows your character's look pitch; lifts, platforms and
  boats; zoning; and camping out. Movement follows the original client's
  speeds and collision, such as stepping up low edges like stairs.
- **Playing:** targeting, considering, melee and abilities; casting, the
  spellbook, spell sets and buffs; pets; groups, and raids where the server
  offers them; inventory, containers, tradeskill combines and the bank;
  merchants, giving and trading; looting; doors and items on the ground; Bind
  Wound; training; and guild rosters. See [Gameplay](docs/gameplay.md).
- **Chat:** channels and tabs that you can detach and dock, item links that
  open item details, and links to web pages. See
  [Controls, maps and chat](docs/controls.md) and
  [chat tabs](docs/chat-tabs.md).
- **Interface:** your installed UI skin and its window layouts, a hotbar and
  social hotbuttons, key bindings that start from your installed client's
  defaults, and window positions saved for each character.
- **Map:** Backspace or M opens a map of the zone and the entities the client
  knows about, on every server, with search and tracking.
- **Camera:** right-drag to look and use the wheel to zoom. Zoom all the way in
  for first person. A free camera can be assigned in Options, and
  `--camera orthographic` gives an isometric-style view.
- **Sound:** Titanium sound effects from your installation.

The shortcuts above are defaults and can be reassigned in Options → Keyboard.

## Play

The [releases page](https://github.com/eq-p99-tools/eq-client/releases) has the
Windows client. Put the file in your EverQuest folder and start it there.
[Playing on Windows](docs/playing.md) covers the first start and how to report a
problem.

## Build and run

You need Rust 1.99 or newer and an EverQuest installation that matches your
server: Titanium for P99 and EQEmu, or the TAKP client for Quarm and TAKP. On
Linux you also need `pkg-config` and the ALSA development files
(`libasound2-dev` on Debian and Ubuntu).

```console
cargo run -p eq-client --release --locked -- --eq-dir "/path/to/EverQuest"
```

In Windows PowerShell:

```powershell
cargo run -p eq-client --release --locked -- --eq-dir "C:\Program Files (x86)\Sony\EverQuest"
```

`EQ_CLIENT_DIR` can stand in for `--eq-dir`; without either the client uses the
folder it starts in. Choose a login preset, enter your
account and password, pick a world, then pick a character and enter the world,
or click an empty slot to create one. The [login guide](docs/login.md) covers
installations, adding your own login servers, and optional automatic login.
Keep credentials and private settings out of Git.

On Windows the client opens no console window of its own when you double-click
it. (Before Windows 11 24H2 one can show for a moment.) If it can't start, a
message box says why. Start it from a terminal to see all of its startup output.

`cargo run -p eq-client --locked -- --help` lists every option. Some useful
ones:

| Option | What it does |
| --- | --- |
| `--settings-dir DIR` | Where this client keeps its own files (default: `eq-client` in your user settings directory) |
| `--preset NAME` | The login preset to start on |
| `--ui-skin NAME` | A UI skin under the installation's `uifiles` |
| `--max-fps N` | Frame cap; `0` leaves pacing to vsync |
| `--window-size WxH`, `--window-position X,Y` | Window size and placement in physical pixels |
| `--window-title TEMPLATE` or `EQ_CLIENT_WINDOW_TITLE` | Desktop title, refreshed once per second. The online default is `Marginal Advantage: %c (%s)`. Use `%c` for character, `%s` for server, `%z` for the short zone name, `%Z` for the full zone name, `%l` for level, `%k` for class, `%x` for experience percentage including the percent sign, `%h` for current/max HP, `%m` for current / maximum mana (`~` marks a HUD estimate and `?` an unknown maximum), `%t` for the target name and `%%` for a percent sign. Missing values show as `None`. |
| `--no-navmesh` | Turns off the zone navigation meshes that script walks use |
| `--script-editor` | Opens the Scripts window at launch |
| `--offline --bench FILE` | Times every frame while the offline viewer's camera turns once round the character, writes the figures as JSON and exits; `--bench-warmup` and `--bench-seconds` set the wait and the length. Draws without vsync or a frame cap |
| `--gap-report [PATH...]` | Prints the server messages past sessions dropped or could not read; `--samples` adds body samples |

The client keeps its own settings in its settings directory and only reads the
installation's files. On P99, where the original client has been seen sending
it, the client sends the same weekly report of the machine you play on just
before entering the world: processor, display adapter, memory and screen size.
The date of the last report is kept in the client's settings directory, so the
weekly wait carries over between runs.

Every session also counts, in `gaps/` in the settings directory, each server
message it dropped or could not read, and each kind of world news it dropped,
with the reason, or does not show yet. These are the gaps between this client
and the original; `--gap-report` lists them. Only the newest 50 files are kept.
They stay on your machine: a sample from a zone may hold what other players
said or their names, so the report leaves samples out unless `--samples` asks
for them. Never commit the files to a repository.

## Settings and quality of life

Options → QoL holds choices that are saved for each character. Some are plain
improvements, such as interface scaling, chat timestamps, flashing on tells,
floating combat text, a longer chase camera, automatic looting and a clearer
view at night.

Choices that bend the game's own rules sit in the **Dangerous** section, and
each starts at the original client's behaviour:
running up to 1.4 times faster, walking while stunned, memorizing without
sitting, flying, walking on water, going without air, and staying seated when
hit, among others. These are offered only where
the server type allows gameplay departures; elsewhere they are greyed out and
the session keeps the original client's rules. Whether to use them on a public
server is up to you.

A few improvements are always on, such as maps on every server, a countdown
while camping, buff time remaining and weapon ratios. See
[Settings](docs/settings.md) for every choice and the file it is saved in, and
[Departures](docs/departures.md) for the small ways this client differs from the
original with no choice to make.

## Scripts

Scripts automate sequences of actions with the character you are playing.
Choose Tools, then Scripts, from the EQ menu at the bottom right. The Scripts window has an
editor, a view of the running script, and Help, which shows the same
[script guide](docs/scripts/README.md) that is on GitHub.

Scripts are written in a small subset of Python. Every action is a call, blocks
are indented, and variables have types:

```eqscript
# Open and close the inventory, then say whether the character is in the world
def toggle_inventory(times: int):
    for _ in range(times):
        press("I")
        wait(500)

toggle_inventory(2)
if client.ready:
    report("in the world")
else:
    report("not ready yet")
```

- **Editor:** syntax highlighting, error marks that update as you type, and a
  file library in your installation's `Scripts` folder.
- **Debugging:** click a line number to set a breakpoint. Run to cursor, Step
  over, Step into and Step out work alongside Run, Pause, Resume and Stop, and
  the Execution view follows the current line.
- **Hotbuttons:** save an `.eqscript`, choose Hotbutton in Scripts, then click
  a hotbar slot. The slot's mouse click and bound key start, pause and resume
  that script. Right-click stops it and keeps the binding.
- **Functions:** `def name(parameter: type):` defines one, with `return`; the
  Execution view lists the calls in progress.
- **Conditions:** `if`, `elif`, `else`, `for` and bounded `while` loops can read
  the client's state, such as `client.ready`, `zone.name` or `target.selected`.
- **Outside the client:** `--check-script --script FILE` checks a file without
  starting the game, `--script FILE` runs one at launch, and `--script-control
  DIR` accepts runs through local files. A [Vim and Neovim plugin](contrib/vim)
  highlights and indents scripts.

Scripts use your normal controls and limits. They run without the window's
focus on every server, and end when your own movement keys or mouse steering
take the character. A `gm` step sends its `#` line on any server, as if you typed
it. See the [command reference](docs/scripts/reference.md)
and [run controls](docs/scripts/running.md).

## Offline preview

```console
cargo run -p eq-client --release --locked -- --eq-dir "/path/to/EverQuest" --offline --zone ecommons
```

Add `--demo-player`, `--demo-entities`, `--demo-inventory`,
`--demo-spellbook`, `--demo-character-select`, `--demo-trade` or `--demo-weather` for synthetic
previews. `--inspect-only` checks that a zone loads without opening a window,
and `--screenshot offline.png` renders a frame in a hidden window, saves it and
exits. These modes still need your installation and say nothing about live
compatibility. See [assets and offline previews](docs/assets.md).

## Documentation

The [documentation index](docs/README.md) lists every guide:
[logging in](docs/login.md), [controls, maps and chat](docs/controls.md),
[chat tabs](docs/chat-tabs.md), [gameplay](docs/gameplay.md),
[settings](docs/settings.md), [assets and offline previews](docs/assets.md),
the [script guide](docs/scripts/README.md), and
[support and validation](SUPPORT.md). Changes are recorded in the
[changelog](CHANGELOG.md).

## Development

The workspace keeps game rules and installed data in crates that need no engine,
and drawing in crates built on Bevy. [ARCHITECTURE.md](ARCHITECTURE.md#ownership)
lists every crate and what it owns. Wire formats and server policies live in
[`eq-network`](https://github.com/eq-p99-tools/eq-network). Cargo pins that
dependency by Git revision in the committed lockfile, so no sibling checkout is
needed.

Before you send a change, read [AGENTS.md](AGENTS.md), also if a coding agent
writes it for you. See the [architecture contracts](ARCHITECTURE.md) for module
ownership and the [development guide](docs/development.md) for local Windows
validation commands.
Pull requests run Format and Docs automatically. The manual CI workflow runs
strict Clippy and workspace tests on the selected platform.

## License

Original code is available under the [MIT License](LICENSE). The asset loader
uses a pinned [eq-p99-tools/libeq fork](https://github.com/eq-p99-tools/libeq) of
[cjab/libeq](https://github.com/cjab/libeq). EQG zones are read with David Henry's
`libeq_eqg` crate from his [djhenry/libeq fork](https://github.com/djhenry/libeq), pinned
to commit `686b74a`. Dependency licenses and the rights
to your installed game data are separate. Include the
[third-party notices](THIRD-PARTY-NOTICES.md) with binary distributions.

This project is not affiliated with Daybreak Game Company, Project 1999, The
Al'Kabor Project or Project Quarm.

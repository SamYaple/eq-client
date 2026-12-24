# Development and maintenance

[Documentation index](README.md) · [Architecture contracts](../ARCHITECTURE.md)

## Build

The workspace uses Rust 2024 with minimum Rust 1.99 and Bevy 0.20.1. Use a native
Windows Rust toolchain to test native Windows behavior. Linux builds need
`pkg-config` and ALSA development headers (`libasound2-dev` on Debian/Ubuntu).
Windowed tests also require a working graphics/display environment; compiling
inside WSL does not establish desktop input or rendering compatibility.

```console
cargo build -p eq-client --release --locked
cargo run -p eq-client --locked -- --help
```

A released Windows client also carries Microsoft's shader compiler, so that the
world shows sooner where Direct3D 12 draws. Without it a build uses the compiler
Windows brings. To build one with it, in PowerShell:

```powershell
$env:EQ_CLIENT_SHADER_COMPILER = ./contrib/fetch-shader-compiler.ps1 -Folder target/shader-compiler
cargo build -p eq-client --release --locked
```

`Cargo.toml` pins the reviewed `eq-network` integration by Git revision;
`Cargo.lock` resolves the same commit. [Support](../SUPPORT.md) identifies that
dependency’s server policies and their validation coverage.
The asset decoder uses a pinned fork of `libeq`. A normal build needs neither a
sibling networking checkout nor unpublished local patches. Inspect resolved
sources with `cargo metadata --locked --format-version 1`. `--offline` is useful
only once all required dependencies have been fetched.

Concurrent builds should use separate worktrees and target directories. For
successive checks in one checkout, reuse its target directory and build profile
to keep compiled dependencies available.

The development profile builds the workspace's own crates at `opt-level = 0`
with `debug = "line-tables-only"`, and every dependency at `opt-level = 3`.
Almost all of a renderer build is code generation, not type checking, so
optimising our own crates multiplied edit-and-rebuild times by about nine.
A development build therefore runs the game noticeably slower: play, looks and
frame-rate checks use `--release`.

The application's `--version`, startup output and client log share a compile-time
build identity: package version, full Git SHA and `tracked tree clean`, `dirty`
or `unknown`. Dirty includes staged and unstaged changes to tracked files;
untracked and ignored files are outside this flag. It describes the source at
build time, not subsequent edits or a hash of the binary. Source archives and
missing Git data say `git unavailable` and `tracked tree unknown`.

Packagers can set `EQ_CLIENT_BUILD_SHA` to a full 40- or 64-digit hexadecimal
commit ID and `EQ_CLIENT_BUILD_DIRTY` to `clean`, `dirty` or `unknown` when
building an archive. Setting either selects override provenance for both;
an omitted/invalid field stays unavailable/unknown rather than borrowing
checkout state. Invalid values produce a generic build warning without echoing
their contents. The stamp contains no build time, machine path or identity.
Git HEAD, index, refs and tracked inputs are watched for incremental rebuilds;
only the application receives the stamp, with no new library dependency.

## Crates

[ARCHITECTURE.md](../ARCHITECTURE.md#ownership) says what each crate owns.

| Crate | May depend on |
| --- | --- |
| `eq-client-axes` | None of ours |
| `eq-client-crash` | None of ours |
| `eq-client-core` | `eq-client-axes`, `eq-network-game` |
| `eq-client-assets` | `eq-client-axes`, `libeq` |
| `eq-client-movement` | `eq-client-core`, `eq-client-assets`, and of Bevy only `bevy_ecs` for three derives, behind the `bevy` feature that `eq-client-world` and `eq-client-render` turn on |
| `eq-client-script` | `eq-client-core`, and of Bevy only `bevy_ecs`, `bevy_input` and `bevy_math` |
| `eq-client-state` | The crates above except `eq-client-crash`, and Bevy. Generic over the scene type, which `eq-client-world` names |
| `eq-client-world` | The crates above except `eq-client-crash` and `eq-client-script`, and Bevy |
| `eq-client-render` | All of the above, and Bevy |
| `apps/eq-client` | All of the above, and `eq-network` |
| `apps/eq-visual-check` | None of ours: it launches the built client |

A crate never depends on one below it in this table, and the five crates without an engine (`eq-client-axes`, `eq-client-crash`, `eq-client-core`, `eq-client-assets`, `eq-client-movement`) stay that way. `eq-client-state` names no window, skin or scene part, and `eq-client-world` no window, skin or HUD; the renderer re-exports their modules under their old names (`crate::generations`, `crate::zone_navmesh`), so code moved there keeps its paths. `eq-client-script` must
not gain a window, render or UI dependency: a script names windows by key
(`WINDOW_KEYS`, held equal to the window registry by a renderer test) and
reads the client through the `language::Observe` trait, which the renderer
implements. What clicks, types and walks stays in `eq-client-render`
(`script.rs` and `script/`), as do the workbench's and the checklist's
windows. The renderer re-exports the script crate's names from its `script`
module.

The current `eq-client-script` API is an unreleased path-workspace API. Keep
its shared workspace version and rebuild its Rust hosts against the same client
revision. Adding `ClickTarget::RaidNotesRow(usize)` is a breaking source change
for an exhaustive match: add an explicit arm that resolves the zero-based index
against the visible Notes member list through ordinary pointer input. The
workspace renderer includes that migration. Keep `RaidRow(bool, usize)` for the
grouped and ungrouped lists. Existing script spellings remain compatible.
Before independently distributing this breaking API change, establish a new
compatible version line and migrate dependent hosts together; a shared 0.1
workspace version does not promise compatibility with separately built hosts.

The language's tests run without building the renderer:

```console
cargo test -p eq-client-script --locked
```

### Skinned windows

Inside the renderer, the skin toolkit draws what a skin's files describe and
knows no window and no feature by name. The toolkit is `skinned.rs` and
`skinned/`, `windows.rs` and `windows/`, and the modules both are built from
(clicks, keys, theme, tooltip, options and a few more), all under
`crates/eq-client-render/src`. When it draws a button, label, list, slider,
drop-down, slot, text box, tab or frame it asks the window what that piece is,
through the `SkinWindow` trait (`skinned/window.rs`). A window answers from its
own module with a `pub(crate) struct Skin`, and `window_skins.rs` is the one
table from a window to its module.

A new window, or a new control in an existing one, changes the window's
module and that table, and not the toolkit. Where the trait has no question
for what the window needs, add one with a default answer rather than a
`WindowId` match in the toolkit. A list's rows, a slider's value and a
drop-down's choices are the window's too: it hands the toolkit a component
that fills them (`Listed`, `Sets`, `Chooses`), and a button that lights or
greys carries `Stands`. A system that must run beside a feature's takes its
place from the feature, which names the toolkit's system and not the other way
round. A test (`skinned/toolkit_rule_tests.rs`) reads the toolkit's files and
fails on a window's name or on a module outside the toolkit; do not add to its
lists.

### Server rules

What one server program does differently from another (which moves its bags
take, whether a merchant can run out, how long links grow in chat) is
eq-network's to say, in one file per server
([server rules](https://github.com/eq-p99-tools/eq-network/blob/main/docs/api/server-rules.md)).
The rules of the configured server arrive with the character's entry to the
world and are read as `world.rules()`, which is `None` before the first entry:

`world.rules().is_some_and(|rules| rules.considers_by_level.value)`.

Keep no copy of a rule's value here, and never tell servers apart by the
generation or the installation folder: Project 1999 and `EQEmu` share both. A
rule only this client acts on goes in eq-network's list too. A test plays by a
changed rule with `eq-client-state`'s `online::testing::change_rules`.

### Generation rules

A generation is a server's dialect (`GameDialect`: Titanium, the Mac era,
`RoF2`) or the official client an installation holds (`InstalledClient`, the
same three). Feature code names neither. Each of `eq-client-core`,
`eq-client-movement`, `eq-client-state` and the app has one file,
`src/generations.rs`, holding a table of named yes-or-no rules with one column
for each generation, and a decision asks a rule by name:
`crate::generations::dialect(world.generation()).loot_reply_clears_target` or
`crate::generations::installed(client).water_read`. `eq-client-assets` keeps
its rules as methods on `InstalledClient`, beside the enum.

A new difference between generations is a new row: name it for what it
decides, give all three answers, and say in its comment what was read. Use an
existing rule when the fact is the same one. A rule with a value in place of a
yes or no is a function in the same file. A test in `eq-client-core`
(`generations_tests.rs`) reads the workspace and fails on a generation named
anywhere else; the few files it allows pick a generation without deciding by
one, and each says why.

## Validation

To run the default Windows checks locally with Rust 1.99.0, use PowerShell.

```powershell
cargo +1.99.0 fmt --all --check
cargo +1.99.0 clippy --workspace --all-targets --locked -- -D warnings
cargo +1.99.0 test --workspace --locked
$env:RUSTDOCFLAGS = '-D warnings'
cargo +1.99.0 doc --workspace --no-deps --locked
```

`contrib/check.ps1` runs rustfmt, strict Clippy on every target, Clippy on
`eq-client-movement` alone (the workspace build turns on features it does not
have by itself) and rustdoc, and stops at the first failure; add
`-Test` for the tests. Its last line names the HEAD and index tree it checked.
Run it before handing off a change, and install its pre-push hook once per
clone so that a push runs it first (`git push --no-verify` skips it once):

```powershell
git config core.hooksPath .githooks
pwsh -NoProfile -File contrib/check.ps1
```

The automatic [Lint workflow](../.github/workflows/lint.yml) checks formatting
and builds the API documentation on Windows for PRs and pushes to main.
For hosted Clippy and workspace tests, the manual [CI workflow](../.github/workflows/ci.yml)
runs on one selected platform. Its defaults are Windows and Rust 1.99.0.
Select Linux explicitly for a Linux run.

Most tests use synthetic data. Ignored tests that need installed assets or a
rendering environment are opt-in; read each test's prerequisites before running
it. Some probes save screenshots or inspect local files, and are not portable
unit tests. A passing test count must name the revision and whether ignored
probes actually ran.

For live evidence, record exact client/network revisions, server policy,
scenario, duration and observed outcome. Initial admission is not a death/zone
recovery test. Report local tests, remote CI and live compatibility separately.
Keep proprietary assets, raw captures, credentials, account/character identifiers
and official-client text out of public fixtures and reports. Read installed text
at runtime by its string identifier instead of copying it into tests.

## Tests

Test game and layout rules with plain functions that take values and return
values. For movement, follow the [movement bench](../crates/eq-client-movement/src/bench.rs).

- Build a Bevy `App` only to test wiring. Use the first comment line to name
  what the test checks, such as system order, a resource registered by a
  plugin, or an observer firing.
- For a pixel or drawn-layout test, explain in its doc comment what a plain
  function cannot verify.
- Never sleep in a test. Control time through the clock the code reads, such
  as `RealClock`, a `now` argument or a manually advanced `Time`.
- Mark tests that need an install, a GPU or audio hardware with
  `#[ignore = "requires ..."]`. Read their inputs from `EQ_PROBE_*` variables
  and keep them out of the default suite.
- Keep test files at most one folder below the module they test, for example
  `feature/tests/<topic>.rs`.

## Lint allowances

Clippy's pedantic group is on for the workspace. An `#[allow(..)]` is a last
resort and says why, in a `reason` or a comment beside it. Bevy systems take
their parameters by value, so `clippy::needless_pass_by_value` is allowed once
for the renderer crate in its `lib.rs`; do not repeat it per system.

`crates/eq-client-assets/tests/lint_allowances.rs` counts every allowance by
lint name, those inside `#[cfg_attr(..)]` too, and fails when a count passes its
ceiling. A change that needs a new allowance raises the ceiling in the same change, where a reviewer sees it; a
change that removes one lowers it.

## Window focus

Whether the client's window is in front must not change what the client does.
Only `keys::release_on_focus_loss` reacts to losing the window, by letting go of
the held keys and mouse buttons. Nothing tells a window behind others of a mouse
button going up, and Bevy lets go of the keys only a frame later. A drag or hold ends when its button is neither down nor just
released, so it needs no check of its own.

`crates/eq-client-assets/tests/focus_reads.rs` lists the few other places that
read the focus, such as the flash on tells, and fails when new code does.

## Changelog

Add a [Reno note](../releasenotes/README.md) alongside each user-facing
change. The Release notes check previews it on the pull request.
Maintainers use `python3 contrib/fold-changelog.py` to update
`CHANGELOG.md` and archive the notes for release builds.

## Dependency changes

Update networking intentionally: record old/new commits, review lockfile changes,
run applicable checks, and exercise affected scenarios with authorization. A
networking feature is not integrated merely because its upstream README changed.
The resolved policy and runtime capabilities are the authority; see
[Support](../SUPPORT.md).

To build against a local checkout of eq-network, add this to the workspace's
`Cargo.toml`, with your own path. Commit neither that nor the `Cargo.lock` it
changes, and leave out `--locked` meanwhile:

```toml
[patch."https://github.com/eq-p99-tools/eq-network"]
eq-network = { path = "../eq-network/crates/eq-network" }
eq-network-game = { path = "../eq-network/crates/eq-network-game" }
```

## Documentation ownership

Keep the root README a short starting point. User workflows belong in the linked
guides, policy/evidence distinctions in SUPPORT, and implementation contracts in
ARCHITECTURE. Avoid duplicating a long command reference across these pages.

ARCHITECTURE holds rules that outlive a feature: who owns what, how commands
and asynchronous results flow, how client generations are decided, how errors
are reported. A section that describes one feature (its windows, its evidence,
its program addresses) is a feature note: it goes in its own page under `docs/`
and the index links it.

When behavior changes, check:

1. Flags and environment inputs against `apps/eq-client/src/main.rs`, `logins.rs`
   and `presets.rs`; keep example combinations valid.
2. Key bindings against `eq-client-render/src/keys.rs`, including installed-client
   defaults and per-character overrides.
3. Settings against their definitions and serialization, especially
   `eq-client-core/src/qol.rs`.
4. Server claims against the networking commit in Cargo.lock, separating wire
   parsing, offered commands and actual scenario evidence.
5. Relative links, anchors and examples after moving a section or renaming a file.

The in-game script Help page list is defined by
[`script_workbench::help`](../crates/eq-client-render/src/script_workbench/help.rs).
Its lightweight renderer supports headings, paragraphs, bullets, inline code,
fences and standalone links to those help pages. Do not assume it is a full
Markdown browser. Keep shared help within that subset; use `eqscript` fences
for executable examples, which the real parser tests. Update parser/targets,
syntax highlighting and reference pages together when extending the language.

## Character creation render check

The offline example loads a user-owned Titanium installation and captures a
hidden-window form with a synthetic name. It contacts no server. Run once per
page (0 identity, 1 appearance, 2 attributes, 3 home/review), keeping output outside Git:

```console
cargo run -p eq-client-render --example character_creation -- "/path/to/EverQuest" "/private/output/creation.png" 0
```

Append `classic`, `titanium` or `eqmac`, a race ID, gender (0/1), and optionally
`last` to inspect the last offered cosmetic choices. For example, append
`eqmac 8 1 last` for a female dwarf. The synthetic draft opens in face close-up.

The review page deliberately retains unspent points so its validation and
disabled Create button can be inspected. State tests cover valid submission,
refusal/retry, success, full accounts, cancellation and stale lists separately.

The asset probe checks all 30 playable race/gender models, their standing
animations, standing bounds, layered materials and creation attachments without
opening a window:

```console
cargo run -p eq-client-assets --example inspect_creation -- "/path/to/EverQuest"
```

Appearance policy and packet tests exercise each offered cosmetic value for
Classic, Titanium and EQMac. Name tests cover stale identities, single-flight
requests, late replies, malformed responses and local generation. Offline
render checks and synthetic wire tests do not establish live-server acceptance.

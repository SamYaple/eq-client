# Contributing to eq-client with a coding agent

This is what a pull request needs before we merge it. It is written for coding
agents and holds for people too. Read all of it before you write code, then the
linked page for the part you change.

In short: behave as the original client does, or differ on purpose and say so, with a
test that catches the change being undone.

## Before you start

- Look through the open pull requests and issues for the same work.
- A fix with a clear cause can go straight to a pull request. Open an issue
  first for a new option, a new way to differ from the original, a new
  dependency or crate, or a change across many modules, unless a maintainer
  asked for it.
- Find the cause before you write the fix. Many reports have a cause in another
  layer than the one that shows it.

## Set up

You need Rust 1.99.0 with Clippy and rustfmt. On Linux you also need
`pkg-config` and the ALSA headers (`libasound2-dev` on Debian and Ubuntu).

```console
rustup toolchain install 1.99.0 --profile minimal -c clippy,rustfmt
cargo +1.99.0 test -p eq-client-core --locked
```

Always name the toolchain: another version has other lints and rebuilds
everything. The default tests need no EverQuest installation, server or display.
The renderer builds Bevy: the full list of checks takes about 12 GB of disk and, the
first time, half an hour on four cores. Most rules live in `eq-client-core`,
`eq-client-movement` or `eq-client-script`, which build without it.

Drawing the game needs your own EverQuest installation. Without one, say in the
pull request that you have not seen the change on screen. With one, use
`--offline` ([assets and offline previews](docs/assets.md)) and `--release`: a
development build is too slow to judge looks or frame times. Look at a changed
window in the default and the Velious skin, and at more than one interface scale.

Do not connect an agent-driven or scripted client to a public server to test a
change. Use a server you run yourself, such as a local EQEmu, and otherwise say that
the change was not tried live.

## Where a change goes

[ARCHITECTURE.md](ARCHITECTURE.md) lists who owns what, and
[docs/development.md](docs/development.md#crates) which crate may depend on
which. In short:

| Change | Place |
| --- | --- |
| Packet layouts, opcodes, when something is sent, how a server behaves | [eq-network](https://github.com/eq-p99-tools/eq-network), first |
| World state, calculations and rules with no engine | `eq-client-core` |
| The player's own movement | `eq-client-movement` |
| Reading installed files | `eq-client-assets` |
| Scripts' language and steps | `eq-client-script` |
| Resources, stages and the outbox that several engine crates share | `eq-client-state`, which knows no window, skin or scene part |
| The 3D scene | `eq-client-world`, which knows no window, skin or HUD |
| Windows, input, presentation | `eq-client-render`, in the feature's own module |

Put a rule in the lowest crate that can hold it, as a function of plain values,
and let the engine code only gather the inputs and apply the answer. The renderer
re-exports modules of the crates below it, so look up where a module really lives.

## How the client must behave

1. **The original client is the reference.** For P99 and EQEmu that is the
   Titanium client, for Quarm and TAKP the TAKP client. Copy what it does,
   including the order of its checks and its silence where it says nothing.
2. **"As the original does" needs evidence.** Name it in the pull request, and in
   a short comment at the rule: an address in the original program, a function in
   the server's source, or what you watched, on which client and server. EQEmu's
   source shows what EQEmu does, not what the original client or P99 does. If you
   inferred it, write "inferred". Never present a guess as a fact. If you checked
   one client generation, leave the other as it is and say so.
3. **A difference is chosen and recorded.** One without a setting gets
   `` labelled departure `name` `` in a comment at the code and a row in
   [docs/departures.md](docs/departures.md). One the player can switch is a `Fix`
   in `eq-client-core/src/qol.rs` with a row in [docs/settings.md](docs/settings.md).
   One that bends the game's rules goes under Dangerous and starts off.
4. **Never quietly faster or more able than the original.** No path may let a
   player move, act or see more than the original allows, unless it is recorded as
   rule 3 says.
5. **One general rule in one place.** Find the rule that is wrong and correct it.
   We turn down a second special case beside a first, a flag that a later step
   checks to undo an earlier one, and the same condition repeated at each caller.
   If your fix is "except when", look for the rule that needs no exception.
6. **Ask for the rule, never for the server.** Feature code names no server and no
   client generation. What a session offers is a `Capability`, how a server
   behaves is `world.rules()` and comes from eq-network, and what a client
   generation does is a row in the crate's `generations.rs`. See
   [server rules](docs/development.md#server-rules) and
   [generation rules](docs/development.md#generation-rules).
7. **Unsupported, not available now and untested are three things.** Never offer
   what the session gives no `Capability` for. But don't switch off what it does offer
   because nobody has tried it on that server: say that it is unchecked.
8. **Never add a check of the window's focus.** Scripts, dialogs and window places
   work the same behind another window. Only the shared key owner reacts, by letting go
   of held keys and buttons. See [window focus](docs/development.md#window-focus).
9. **Sent is not accepted.** A request that waits for an answer is a `Request` in
   `eq-client-core/src/world/requests.rs`, not a flag of its own, and it must end
   when no answer comes. A late answer must not touch what replaced its request.
   Never send again by itself something that must happen only once.
10. **Scripts use the player's own path.** A script clicks and types through the
    same code as a hand, the player's input always wins, and the real mouse,
    keyboard and focus are never touched.
11. **Words come from the installation.** Read the original's texts, art and
    layouts from the player's files at run time, by their id. Our own words are
    only the fallback.
12. **Lose nothing silently.** A server message the client can't use is counted
    in the gap log. A settings file that can't be read is never overwritten.
13. **Keep slow work off the frame.** Read files, decode, and build meshes and
    textures in a job, and drop a result whose zone or session is over. Do not
    pose, search or allocate for every entity in every frame when only a click
    needs the answer. What you keep on the player's disk has a size limit and a way
    to turn it off.

## Code

- Follow the module you are in. Look for an existing helper before you write one,
  and leave no old path beside the new one.
- `unsafe` is forbidden and Clippy's pedantic lints are errors. Fix the code
  before you think of an `#[allow]`.
- A new feature brings a `Plugin` whose systems each join a `Slot` or a `Stage`. A
  new window adds a module, its row in `windows/registry.rs`, one in
  `window_skins.rs` and its name in `WINDOW_KEYS` in `eq-client-script`; the skin
  toolkit names no window. See [skinned windows](docs/development.md#skinned-windows).
- A comment says what the rule is and what it rests on, in plain words. It does
  not tell the history of the change or repeat the code.
- Public items have documentation.
- Labels such as `6.489` or `eq-abcd` in comments belong to the maintainers' own lists.
  Don't add any.

## Tests

- **Prove each test.** Break the rule, see the test fail for the right reason while
  its neighbours pass, then restore it and run once more. Do this for each branch your
  change adds or alters. Reviewers do the same, and a rule no test holds comes back to
  you.
- A bug fix needs a test that fails with the old behaviour. An error because a new
  function is missing is not such a failure.
- Test rules with plain functions, and movement with the
  [movement bench](crates/eq-client-movement/src/bench.rs). A test that sets a
  rule's inputs by hand does not hold the code that gathers them: for wiring, run
  the real systems once in an `App`, in the order the client runs them. Reuse the
  module's existing test app.
- For movement, cover the held key, its release, and a refused or late answer, and
  check that no stretch of way or time counts twice.
- For a click or a script step, check what it caused, and a case where it is blocked.
  That the click was sent proves nothing.
- Try values other than the ones you tuned on: other frame lengths, uneven frames,
  slopes as well as flat ground, both sides of a limit, no answer, a late answer.
- Never sleep, and never read the real clock where the code takes one.
- Use made-up data. Mark a test that needs an installation, a GPU or sound with
  `#[ignore = "requires ..."]`.
- Do not weaken, delete or ignore a test to get a pass. If its rule changed, say
  so in the pull request.

Some tests read the source and hold limits. When one fails, correct the code, not
the limit:

| Test | What it holds |
| --- | --- |
| `eq-client-assets`: `departures` | Departures in code and in `docs/departures.md` are the same list |
| `eq-client-assets`: `exhaustive_checks`; `eq-client-core`: `generations_tests` | Generations are matched in full, and named only in the rules tables |
| `eq-client-assets`: `focus_reads` | No new code reads the window's focus |
| `eq-client-assets`: `lint_allowances`, `test_kinds` | Lint exceptions, sleeping, ignored, deeply nested and `App` tests don't grow. If you must raise a number, give the reason in the pull request; lower it when you can |
| `eq-client-assets`: `third_party_notices` | `THIRD-PARTY-NOTICES.md` matches `Cargo.lock` |
| `eq-client-render`: `order_tests` | The number of system pairs that share data without an order. Give every new pair one, also when the number still fits; never raise it |
| `eq-client-render`: `toolkit_rule_tests`, `windows/registry.rs` | The skin toolkit names no window; scripts know every window |

## Checks to run

The automatic checks cover only the format, the API documentation and the release note,
and on a first pull request they wait for a maintainer. **You run the rest**, on the
last commit you push:

```console
cargo +1.99.0 fmt --all --check
cargo +1.99.0 clippy --workspace --all-targets --locked -- -D warnings
cargo +1.99.0 clippy -p eq-client-movement --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo +1.99.0 doc --workspace --no-deps --locked
cargo +1.99.0 test --workspace --locked
cargo +1.99.0 test -p eq-client-movement --locked
```

`pwsh -NoProfile -File contrib/check.ps1 -Test` runs the same list on any system
with PowerShell 7. The pre-push hook in `.githooks` needs PowerShell too.

While you work, run only the crates you changed and
`cargo +1.99.0 test -p eq-client-assets --tests --locked`, which holds most of the
source checks above. Run the full list once at the end. The client's players are
on Windows: watch for path separators, line endings and file locks, and say which
system you tested on.

## Documents and release note

- Update the page that describes what you changed, in the same pull request. The
  [index](docs/README.md) lists them, and
  [documentation ownership](docs/development.md#documentation-ownership) says what
  goes where. Read it again at the end: it must describe the last version of your
  change.
- A change players will notice needs one file in `releasenotes/notes/`, as
  [Writing release notes](releasenotes/README.md) describes: one or two sentences for
  the player, with labels as they stand on the screen. Do not edit `CHANGELOG.md`.

  ```yaml
  fixes:
    - "The **Effects** window no longer covers chat when you start with the Velious skin at 800×600."
  ```

## Changes that also need eq-network

Open the eq-network pull request first and link the two. The client pins
eq-network by commit, on two lines in `Cargo.toml` and in `Cargo.lock`. After the
eq-network change is merged, move both lines to that commit on its `main`, build once
without `--locked` so that `Cargo.lock` follows, and adapt the client in the same pull
request. Until then, [build against a local checkout](docs/development.md#dependency-changes).

## The pull request

Make one topic complete: code, tests, documents and note together. Leave out
unrelated clean-ups, formatting and dependency updates. Keep it a draft until the
checks pass.

The title says what the player gets, as in "Keep the target usable after a zone
turns you away". The description is short and in plain words:

1. **What was wrong**, as a player sees it, and the cause.
2. **What changes**, and what stays as it was. Name every behaviour that changed,
   also those outside the topic.
3. **Evidence** for how the original or the server behaves, and what is inferred.
4. **Tests**: what is new, and which broken versions they caught.
5. **Checks**: the commands you ran, on which system and commit, with the result.
6. **Not checked**: anything you did not run or see. If it needs a look in the
   game, give short steps with what should happen in each.

Only write what you did. "Not run" is a fine answer; a claim that turns out not to
hold is the quickest way to lose a review. A maintainer runs the Windows tests and
the looks in the game, then squash-merges. When you answer a review, push the
change to the same branch, and correct the description if it no longer fits.

## Never commit or post

- Files, text, art, maps or extracted data of the game. Its numbers and rules may
  be written down with their source; its files may not.
- Code copied from an EverQuest server, or decompiled code. EQEmu and its relatives
  are GPL and this client is MIT: read how they behave, then write your own.
- Account, character and other players' names, chat, passwords, addresses, packet
  captures, logs, crash dumps, or files from a settings directory.
- Details of a server's login protection or cheat detection, or ways round them.
- Your own machine's paths, or links to agent sessions and chats, also in commit
  messages.

# Recording and replaying interface timing

Some interface bugs depend on which frame a press, a release and a server
update fall in. The client can record that order while you play, and a test
can run the recording again through the client's own systems, offline, with
the same result every time.

## Recording

Set `EQ_UI_RECORD` to an existing folder before starting the client. Each run
writes one `ui-<process>-<time>.jsonl` there, while a character is in the
world. Without the variable nothing is recorded. A recording stops at 64 MiB,
or when the disk falls thousands of frames behind.

The first line is the setup: the build, the installed client's generation, the
window's size and scale, the interface's scale and the windows showing. Each
line after it is a frame:

| Field | What it holds |
| --- | --- |
| `us` | Microseconds since the frame before it began |
| `input` | The mouse, wheel, key and focus input the frame read, in order |
| `script` | `true` when a script made some of that input |
| `news` | The kind of each update taken from the session, such as `Game/PopupOpened` |
| `on`, `at` | The control under the pointer when a button moved, and where on it |
| `did` | Windows opened and closed, controls clicked, and changes of admission, target, question and server dialog |

A line with `quiet_us` holds a run of frames in which nothing happened.

`on` is the control as the frame drew it, before the update in `news` changed
anything. Mouse buttons are recorded by the role the player gave them.

### What is left out

A recording holds no names, chat, account data or packet contents:

- An update is recorded by the names of its variants and nothing in them.
- Admissions, targets, questions and dialogs are numbered in the order they
  were first seen, so a replay tells one from the next. The server's own
  numbers are not written.
- A key is recorded when it types nothing (Escape, Tab, arrows, modifiers), or
  when it is bound to an action and no text box has the keyboard. Other keys,
  and all text, are left out, so a recording also lacks what a script typed.
- A control is named by its `ScreenID`, or by its place in its window.

It does show when you played and what you clicked. Keep it private, and read
it before you share it or add it to the repository.

## Replaying

Replays are tests of the renderer crate, in
`crates/eq-client-render/src/ui_replay/stage/`:

```console
cargo test -p eq-client-render --lib ui_replay
```

A replay builds the client without a window, a graphics device, sound,
installed game files or a server. It puts a character in an empty zone and
opens the windows the recording began with. Then each recorded frame is one
frame of the client: the clock moves by the recorded time, input is written
where the window system writes it, and updates go in at the session's channel.
Commands the client would send are collected, never sent.

A recording says what kind of update came, not what was in it, so the test
makes the updates (`News`). A replay refuses to start while any kind in the
recording has neither a maker nor an explicit `without`, and lists what is
missing. After it runs, `Run::difference` names the first frame whose results
are not the recorded ones, with any control that was not on screen and any
window that did not begin as recorded.

A press or release goes to the recorded control wherever it is now, so a
replay survives a different layout. Input a script made is replayed as the
mouse and keyboard.

To look for bugs near a recording, a test changes its timing and runs it
again: `joined` makes every few frames one, as on a slower machine, and
`moved` takes one update in another frame. The scenarios in the folder do this
for questions that are replaced or expire while the button is held.

### Limits

- The scene is empty. The skin is a small one made for the tests, with only a
  confirmation dialog, and the client draws its own panel for every other
  window. A bug that needs the scene or a real skin does not show, and a
  control recorded in a real skin may not be on screen.
- Time read directly from the system clock, and work on other threads, do not
  follow the recorded clock.
- A replay does not measure how long frames take. Use
  [`EQ_FRAME_TRACE`](settings.md) for that.

### As a reproducer

A replay that fails on a bug passes or fails the same way on every run and
needs no installed game, so it can drive `git bisect run`. The recording,
the scenario and the stage have to exist at both ends: copy the `ui_replay`
files over each checkout, or bisect only over commits that have them.

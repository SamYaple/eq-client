//! Records which frame each press, release and session update fell in, and
//! runs such a recording through the client's own systems in a test.
//!
//! The recorder is off unless `EQ_UI_RECORD` names an existing folder. It
//! reads native input where winit leaves it, notes the kind of each update
//! as the window takes it from the session, and notes the windows and
//! controls each frame moved. `docs/ui-replay.md` says what a recording
//! holds, and what it never does: words, names and typed text.
mod format;
mod record;
#[cfg(test)]
mod stage;

pub(crate) use record::{Tape, install};
#[cfg(test)]
pub(crate) use stage::empty_zone;

//! The eqscript language and the workbench's document model.
//!
//! A script is parsed into steps ([`mod@parse`]), compiled with its control flow
//! into a [`Program`] and run cooperatively ([`language`]): each turn hands
//! the host one step to carry out. The host reads the client for a running
//! program through [`language::Observe`] and reports progress in a
//! [`RunStatus`]. [`workbench`] holds the editor's documents, breakpoints and
//! syntax colors.
//!
//! Nothing here names a window, a skin, the HUD or the scene: the crate
//! depends on `eq-client-core` and three small pieces of Bevy (keys, a
//! vector and the resource and component derives) only. What clicks, types
//! and walks is the renderer's executor.
pub mod control;
pub mod execution;
pub mod language;
pub mod length;
pub mod parse;
pub mod program;
pub mod source;
pub mod workbench;

pub use execution::{ExpectedWorld, Phase, RunEvent, RunStatus};
pub use length::{MAX_MINUTES, RunLength};
pub use parse::{
    AbilityPage, BookEdit, COMMANDS, CharacterClick, ClickTarget, FREE_TEXT, MapButton, MapControl,
    MapTravel, PickButton, PlaceDestination, RaidClick, ReportWindow, SliderClick, Step,
    TradeClick, TrainingClick, WINDOW_KEYS, names_window, parse,
};
pub use program::{Instruction, MAX_SOURCE_BYTES, ParseError, Program, QueuedStep};
pub use source::read_source;

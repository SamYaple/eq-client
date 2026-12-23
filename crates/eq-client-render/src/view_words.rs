//! Local font/MCI words and the viewport command's native report/usage path.
//! View changes use this client's own settings and leave installed files alone.
use crate::chat::commands::{Handled, Line, Ran};
use crate::chat::{ChatState, Said, system_line};
use crate::reports::ReportLine;
use bevy::{prelude::*, window::PrimaryWindow};
use eq_client_state::{ask, asks::Asks};

/// `/viewport`'s colour.
const COLOUR: u32 = 0x111;
const FONT_USAGE: ReportLine = ReportLine::new(3378, 0xf, "usage: /fontface <fontname>");
const VIEW_USAGE: ReportLine = ReportLine::new(
    15008,
    COLOUR,
    "Usage: /viewport x y width height or /viewport reset",
);

/// A `/viewport` with the words after it, waiting for [`answer`], which knows
/// the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Viewport(pub(crate) String);
ask!(Viewport, Waits, SessionEnds, AnyWorld);

/// `/fontface`, `/mcicontrol` and `/viewport`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    if let Some(words) = line.words("viewport") {
        Some(line.ask(Viewport(words.trim().to_owned())))
    } else if let Some(words) = line.words("fontface") {
        Some(if words.trim().is_empty() {
            line.ask(FONT_USAGE)
        } else {
            Ok(Ran::Done)
        })
    } else {
        line.words("mcicontrol").map(|_| Ok(Ran::Done))
    }
}

/// Apply each deferred command in order, using the same route as typed input.
pub(crate) fn answer(
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    mut state: ResMut<crate::viewport::State>,
    windows: Query<&Window, With<PrimaryWindow>>,
    real: crate::real_clock::RealClock,
) {
    let size = windows.single().map_or(UVec2::ZERO, Window::physical_size);
    for Viewport(words) in asks.take_all() {
        if let Some(place) = state.command(&words, size, real.now()) {
            chat.history
                .push(system_line(Said::official(place).typed(COLOUR)));
            asks.ask(VIEW_USAGE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::commands::testing;

    fn asks(lines: &[&str]) -> Asks {
        let mut asks = Asks::default();
        for line in lines {
            assert!(testing::request(line, (&mut ChatState::default(), &mut asks)).is_some());
        }
        asks
    }

    #[test]
    fn fontface_alone_says_its_usage_and_a_name_or_mcicontrol_nothing() {
        assert_eq!(asks(&["/fontface"]).take_all::<ReportLine>(), [FONT_USAGE]);
        let mut silent = asks(&["/FontFace Arial", "/mcicontrol play cdaudio"]);
        assert_eq!(silent.take_all::<ReportLine>(), []);
        assert_eq!(testing::asked::<ReportLine>("/fontfaces"), None);
        assert_eq!(silent.take_all::<Viewport>(), []);
        assert_eq!(
            asks(&["/viewport 1 2 3 4"]).take_all::<Viewport>(),
            [Viewport("1 2 3 4".into())]
        );
    }

    #[test]
    fn viewport_change_then_query_preserves_order_and_success_stays_silent() {
        let mut state = crate::viewport::State::default();
        let mut asks = asks(&["/viewport 1900 1000 800 600", "/viewport"]);
        let mut replies = Vec::new();
        for Viewport(words) in asks.take_all() {
            if let Some(reply) =
                state.command(&words, UVec2::new(1920, 1080), std::time::Instant::now())
            {
                replies.push(reply);
            }
        }
        assert_eq!(replies, ["x=1120 y=480 w=800 h=600"]);
        assert!(
            state
                .command("reset", UVec2::new(1920, 1080), std::time::Instant::now())
                .is_none()
        );
        assert_eq!(
            state
                .command("invalid", UVec2::new(1920, 1080), std::time::Instant::now())
                .as_deref(),
            Some("x=0 y=0 w=1920 h=1080")
        );
    }
}

//! Local font/MCI words and the viewport command's native report/usage path.
//! View changes use this client's own settings and leave installed files alone.
use crate::chat::{ChatState, Said, system_line};
use crate::reports::ReportLine;
use bevy::{prelude::*, window::PrimaryWindow};

/// `/viewport`'s colour.
const COLOUR: u32 = 0x111;
const FONT_USAGE: ReportLine = ReportLine::new(3378, 0xf, "usage: /fontface <fontname>");
const VIEW_USAGE: ReportLine = ReportLine::new(
    15008,
    COLOUR,
    "Usage: /viewport x y width height or /viewport reset",
);

/// Runs a spelled `/fontface`, `/mcicontrol` or `/viewport`; true when the
/// line was one. `/viewport` waits for [`answer`], which knows the window.
pub(crate) fn run(command: &str, chat: &mut ChatState) -> bool {
    let Some(rest) = command.strip_prefix('/') else {
        return false;
    };
    let (word, words) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let words = words.trim();
    if word.eq_ignore_ascii_case("fontface") {
        if words.is_empty() {
            chat.report_lines.push(FONT_USAGE);
        }
    } else if word.eq_ignore_ascii_case("viewport") {
        chat.viewport_asked.push(words.to_owned());
    } else if !word.eq_ignore_ascii_case("mcicontrol") {
        return false;
    }
    true
}

/// Apply each deferred command in order, using the same route as typed input.
pub(crate) fn answer(
    mut chat: ResMut<ChatState>,
    mut state: ResMut<crate::viewport::State>,
    windows: Query<&Window, With<PrimaryWindow>>,
    real: crate::real_clock::RealClock,
) {
    let size = windows.single().map_or(UVec2::ZERO, Window::physical_size);
    for words in std::mem::take(&mut chat.viewport_asked) {
        if let Some(place) = state.command(&words, size, real.now()) {
            chat.history
                .push(system_line(Said::official(place).typed(COLOUR)));
            chat.report_lines.push(VIEW_USAGE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fontface_alone_says_its_usage_and_a_name_or_mcicontrol_nothing() {
        let mut chat = ChatState::default();
        assert!(run("/fontface", &mut chat));
        assert_eq!(chat.report_lines.len(), 1);
        assert!(run("/FontFace Arial", &mut chat));
        assert!(run("/mcicontrol play cdaudio", &mut chat));
        assert_eq!(chat.report_lines.len(), 1);
        assert!(!run("/fontfaces", &mut chat));
        assert_eq!(chat.viewport_asked, Vec::<String>::new());
        assert!(run("/viewport 1 2 3 4", &mut chat));
        assert_eq!(chat.viewport_asked, ["1 2 3 4"]);
    }

    #[test]
    fn viewport_change_then_query_preserves_order_and_success_stays_silent() {
        let mut chat = ChatState::default();
        let mut state = crate::viewport::State::default();
        assert!(run("/viewport 1900 1000 800 600", &mut chat));
        assert!(run("/viewport", &mut chat));
        let mut replies = Vec::new();
        for words in std::mem::take(&mut chat.viewport_asked) {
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

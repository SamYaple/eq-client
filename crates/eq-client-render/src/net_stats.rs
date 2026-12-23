//! `/netstats`, as the Titanium program has it (read 12-09): a heading,
//! "Ping Times", in colour 0xf, then six lines in colour 0xa, each indented
//! by three non-breaking spaces: master, average, low, high, last and
//! reliable average, in milliseconds. The program writes these words
//! itself, so they go to the log as its own. The numbers are the
//! connection's round trip times from the session's latest status (every
//! 30 seconds in a zone), 0 until it has measured them; typing it sends
//! nothing.

use crate::chat::commands::{Handled, Line, Ran};
use crate::chat::{Said, system_line};
use eq_client_core::PingTimes;

/// The heading's colour.
const HEADING_COLOUR: u32 = 0xf;
/// Every number line's colour.
const COLOUR: u32 = 0xa;
/// Three non-breaking spaces.
const INDENT: &str = "\u{a0}\u{a0}\u{a0}";

/// The lines `/netstats` prints for `ping`.
pub(crate) fn lines(ping: PingTimes) -> Vec<Said> {
    let numbers = [
        ("master", ping.master),
        ("average", ping.average),
        ("low", ping.low),
        ("high", ping.high),
        ("last", ping.last),
        ("reliable avg", ping.reliable_average),
    ];
    std::iter::once(Said::official("Ping Times").typed(HEADING_COLOUR))
        .chain(
            numbers.into_iter().map(|(name, value)| {
                Said::official(format!("{INDENT}{name} {value}")).typed(COLOUR)
            }),
        )
        .collect()
}

/// `/netstats`, whatever follows it, prints them.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    line.words("netstats")?;
    for said in lines(line.online.ping) {
        line.chat.history.push(system_line(said));
    }
    Some(Ok(Ran::Done))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_word_netstats_is_netstats() {
        let lines = |line: &str| {
            let mut chat = crate::chat::ChatState::default();
            let mut asks = eq_client_state::asks::Asks::default();
            let _ = crate::chat::commands::testing::request(line, (&mut chat, &mut asks));
            chat.history
                .lines(eq_client_core::chat::ChatTab::System)
                .len()
        };
        assert_eq!(lines("/netstats"), 7);
        assert_eq!(lines("/NetStats more"), 7);
        assert_eq!(lines("/netstatsx"), 0);
        assert_eq!(lines("netstats"), 0);
    }

    #[test]
    fn a_heading_then_six_indented_lines_and_0s_until_measured() {
        let text = |lines: Vec<Said>| -> Vec<(String, Option<u32>)> {
            lines
                .into_iter()
                .map(|said| (said.words.text, said.message_type))
                .collect()
        };
        let nbsp = "\u{a0}\u{a0}\u{a0}";
        assert_eq!(
            text(lines(PingTimes::default())),
            [
                ("Ping Times".to_owned(), Some(0xf)),
                (format!("{nbsp}master 0"), Some(0xa)),
                (format!("{nbsp}average 0"), Some(0xa)),
                (format!("{nbsp}low 0"), Some(0xa)),
                (format!("{nbsp}high 0"), Some(0xa)),
                (format!("{nbsp}last 0"), Some(0xa)),
                (format!("{nbsp}reliable avg 0"), Some(0xa)),
            ]
        );
        let ping = PingTimes {
            master: 90,
            average: 85,
            low: 70,
            high: 120,
            last: 90,
            reliable_average: 110,
        };
        let shown = text(lines(ping));
        assert_eq!(shown[1].0, format!("{nbsp}master 90"));
        assert_eq!(shown[6].0, format!("{nbsp}reliable avg 110"));
        assert!(
            lines(ping)
                .iter()
                .all(|said| said.source == eq_client_core::chat::Source::Official)
        );
    }
}

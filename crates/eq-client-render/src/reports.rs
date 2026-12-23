//! `/petition`, `/guidehelp`, `/bugreport` and `/feedback`: a report to the
//! server's staff ([`eq_client_core::reports`]), recording checklist 6.511.
//!
//! A line typed by anyone reaches here: the keyboard, a social or a script's
//! `slash` step, as a script may do whatever the player can. Where the
//! session does not offer the report, the line answers "This client does
//! not take /petition that way yet." The session paces each kind.
//!
//! Titanium's petition behavior and report-window lines follow read R49-23;
//! the typed bug/feedback routing is this client's own rule:
//! - `/petition` (0x4683af) takes the form the world sets
//!   ([`eq_client_core::world::ClientWorld::petition_form`]). In its text
//!   form it sends the words and echoes them in the installed line 0x3025;
//!   with no words it prints 0x3332 and sends nothing. In window mode it
//!   toggles `TicketWindow`, opening Knowledge Base and ignoring the words;
//!   no petition is submitted by that entry point. `/guidehelp`
//!   (0x46844e) is the same text form, with lines 0xde8 and 0xde3.
//! - This client submits `/bugreport` and `/feedback` when the command has
//!   words, and opens the matching window for a bare/blank command. This
//!   is its own rule; Titanium opens those windows and ignores the words.
//!
//! A bug report's first word may name its category with a colon
//! ("pathing: the guard walks into the wall"); a word that names no
//! category, or a category without a body, leaves the whole line as text under Other. Bug reports and
//! feedback carry the player's place and heading, and a bug report the
//! target where there is one. The `EQMac` and `RoF2` programs are unread, so
//! they keep this client's own words.
use super::chat::Said;
use super::hud::messages::Messages;
use crate::chat::commands::{Handled, Line, Ran};
use bevy::prelude::{App, IntoScheduleConfigs, Plugin, Update};
use eq_client_core::reports::ReportCommand;
use eq_client_core::{
    Capability, ClientCommand, GameDialect,
    reports::{BugCategory, BugPlace, BugReport, BugTarget, PetitionForm},
    world::ClientWorld,
};
use eq_client_state::{ask, asks::Asks};

mod echoes;
pub(crate) use echoes::kind as echo_kind;
pub(crate) use echoes::{PendingEcho, ReportEchoes};

// The lines are the installation's, by their ids; the fallbacks are this
// client's own words where an installation lacks them.

/// The Titanium program's petition echo, with the text (read R49-23).
const PETITION_SENT: u32 = 0x3025;
/// The Titanium program's line for `/petition` with no words.
const PETITION_EMPTY: u32 = 0x3332;
/// The Titanium program's `/guidehelp` echo, with the text.
const GUIDE_SENT: u32 = 0xde8;
/// The Titanium program's line for `/guidehelp` with no words.
const GUIDE_EMPTY: u32 = 0xde3;
/// The Titanium program's line after its bug report window sends.
const BUG_SENT: u32 = 0x22ae;
/// The Titanium program's line for its bug report window's empty box.
const BUG_EMPTY: u32 = 0x22b0;
/// The chat colour of the program's lines here; the petition echoes use 0.
pub(crate) const PROGRAM_COLOUR: u32 = 0xf;

/// What a typed line asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// A petition, with its words.
    Petition(String),
    /// A petition by `/guidehelp`, with its words.
    GuideHelp(String),
    /// A bug report, with its words.
    Bug(String),
    /// Feedback, with its words.
    Feedback(String),
    /// `/viewpetition`: toggles the ticket window when the world enables it,
    /// selecting Open Tickets on opening; otherwise sends the player's name.
    ViewPetition,
    /// `/deletepetition`: toggles without selecting a page in window mode,
    /// otherwise sends the player's name through its distinct command.
    DeletePetition,
}

impl Asked {
    /// What a typed, spelled-out line asks, if it is one of these.
    pub(crate) fn typed(input: &str) -> Option<Self> {
        let command = input.strip_prefix('/')?;
        let (name, words) = command
            .split_once(char::is_whitespace)
            .unwrap_or((command, ""));
        let words = words.trim().to_owned();
        match name.to_ascii_lowercase().as_str() {
            "petition" => Some(Self::Petition(words)),
            "guidehelp" => Some(Self::GuideHelp(words)),
            "bugreport" => Some(Self::Bug(words)),
            "feedback" => Some(Self::Feedback(words)),
            "viewpetition" => Some(Self::ViewPetition),
            "deletepetition" => Some(Self::DeletePetition),
            _ => None,
        }
    }

    const fn name(&self) -> &'static str {
        match self {
            Self::Petition(_) => "petition",
            Self::GuideHelp(_) => "guidehelp",
            Self::Bug(_) => "bugreport",
            Self::Feedback(_) => "feedback",
            Self::ViewPetition => "viewpetition",
            Self::DeletePetition => "deletepetition",
        }
    }

    const fn capability(&self) -> Capability {
        match self {
            Self::Petition(_) | Self::GuideHelp(_) => Capability::Petitioning,
            Self::Bug(_) => Capability::ReportingBugs,
            Self::Feedback(_) => Capability::SendingFeedback,
            Self::ViewPetition | Self::DeletePetition => Capability::PetitionQueue,
        }
    }

    fn words(&self) -> &str {
        match self {
            Self::Petition(words)
            | Self::GuideHelp(words)
            | Self::Bug(words)
            | Self::Feedback(words) => words,
            Self::ViewPetition | Self::DeletePetition => "",
        }
    }
}

/// Whether the generation's program has been read for these commands
/// (read R49-23): only Titanium's.
const fn reads_r49_23(dialect: GameDialect) -> bool {
    crate::generations::dialect(dialect).report_commands_read
}

/// A line a report command prints: an installed line by its id, with this
/// client's words where the installation lacks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReportLine {
    id: u32,
    arguments: Vec<String>,
    colour: u32,
    fallback: &'static str,
}

// The next frame shows it, even after the session's end.
ask!(ReportLine, Waits, Taken, AnyWorld);

impl ReportLine {
    pub(crate) const fn new(id: u32, colour: u32, fallback: &'static str) -> Self {
        Self {
            id,
            arguments: Vec::new(),
            colour,
            fallback,
        }
    }

    /// The installed line's id.
    #[cfg(test)]
    pub(crate) const fn id(&self) -> u32 {
        self.id
    }

    /// The line as the chat says it.
    pub(crate) fn said(&self, messages: Option<&Messages>) -> Said {
        messages
            .map_or_else(
                || Said::own(self.fallback),
                |messages| messages.said_or(self.id, &self.arguments, self.fallback),
            )
            .typed(self.colour)
    }
}

/// Prints the lines report commands asked for.
pub(super) fn say(
    mut chat: bevy::prelude::ResMut<super::chat::ChatState>,
    mut asks: bevy::prelude::ResMut<Asks>,
    messages: Option<bevy::prelude::Res<Messages>>,
) {
    for line in asks.take_all::<ReportLine>() {
        chat.history
            .push(super::chat::system_line(line.said(messages.as_deref())));
    }
}

/// A report to the staff goes from a typed line, whoever types it: the
/// keyboard, a social or a script's `slash` step (6.511).
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let asked = Asked::typed(line.text)?;
    Some(send(&asked, line))
}

/// Sends a typed petition, bug report or feedback, or says why not.
fn send(asked: &Asked, line: &mut Line) -> Handled {
    let world = line.online.world();
    let stamp = line.outbox.stamp(world)?;
    match answer(asked, world, stamp)? {
        Answer::Send(command, echo) => {
            let kind = echo_kind(&command);
            line.outbox.send(world, *command)?;
            line.chat.report_echo.remember(kind, echo);
            Ok(Ran::Done)
        }
        Answer::Say(words) => line.ask(words),
        Answer::Open(report) => line.ask(crate::report_windows::Open(report)),
        Answer::Ticket(action) => line.ask(action),
        Answer::Nothing => Ok(Ran::Done),
    }
}

/// What a typed report does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Answer {
    /// Sends the command, then, once the session says it went, prints the
    /// echo where the program has one.
    Send(Box<ClientCommand>, Option<PendingEcho>),
    /// Prints a line and sends nothing.
    Say(ReportLine),
    /// Does nothing, as the program's empty feedback window does.
    Nothing,
    /// Opens the program's window for it, which ignores the words.
    Open(super::report_windows::Report),
    /// Toggles the existing Help/Ticket window; this does not submit a ticket.
    Ticket(crate::help::PetitionAction),
}

/// The bug report window's line for an empty box.
pub(crate) const fn bug_empty() -> ReportLine {
    ReportLine::new(
        BUG_EMPTY,
        PROGRAM_COLOUR,
        "Say what the bug report is about.",
    )
}

/// The bug report window's line once its report went.
pub(crate) const fn bug_sent() -> ReportLine {
    ReportLine::new(BUG_SENT, PROGRAM_COLOUR, "Your bug report was sent.")
}

/// A bug report's category and text from its words: a leading word and a
/// colon naming a category, else the whole line under Other.
fn category(words: &str) -> (BugCategory, &str) {
    words
        .split_once(':')
        .and_then(|(word, rest)| {
            BugCategory::from_word(word).map(|category| (category, rest.trim()))
        })
        .unwrap_or((BugCategory::Other, words))
}

/// Whether the session offers the report; where it does not, the line
/// that answers today.
fn offered(asked: &Asked, world: &ClientWorld) -> Result<(), String> {
    if world.can(asked.capability()) {
        Ok(())
    } else {
        Err(format!(
            "This client does not take /{} that way yet.",
            asked.name()
        ))
    }
}

/// What a typed report does in this world, or the line that answers it
/// instead. A blank bug/feedback command opens its report window.
pub(crate) fn answer(
    asked: &Asked,
    world: &ClientWorld,
    stamp: crate::outbox::Stamp,
) -> Result<Answer, String> {
    // Window mode is an entry point, even for a bare command. The typed
    // words are ignored; opening the window does not submit a petition.
    if matches!(asked, Asked::Petition(_)) && world.petition_form() == PetitionForm::Window {
        return Ok(Answer::Ticket(crate::help::PetitionAction::PetitionEntry));
    }
    // The queue words take no text and print nothing.
    if matches!(asked, Asked::ViewPetition | Asked::DeletePetition) {
        if world.petition_form() == PetitionForm::Window {
            return Ok(Answer::Ticket(if matches!(asked, Asked::ViewPetition) {
                crate::help::PetitionAction::View
            } else {
                crate::help::PetitionAction::Delete
            }));
        }
        offered(asked, world)?;
        return Ok(Answer::Send(Box::new(command(asked, world, stamp)), None));
    }
    let program = reads_r49_23(world.generation());
    if matches!(asked, Asked::GuideHelp(_)) && !program {
        return Err("This client does not take /guidehelp that way yet.".to_owned());
    }
    // Only an empty literal tail requests a window. Category-only text is
    // still text: the command below preserves it as an Other report. The
    // program opens the window whatever the words (labelled departure
    // `report-words-sent`).
    if asked.words().trim().is_empty() {
        let report = match asked {
            Asked::Bug(_) => Some(super::report_windows::Report::Bug),
            Asked::Feedback(_) => Some(super::report_windows::Report::Feedback),
            Asked::Petition(_)
            | Asked::GuideHelp(_)
            | Asked::ViewPetition
            | Asked::DeletePetition => None,
        };
        if let Some(report) = report {
            offered(asked, world)?;
            return Ok(Answer::Open(report));
        }
    }
    let empty = asked.words().is_empty();
    if empty {
        if !program {
            // This client's own words; that program's lines are unread.
            return Err(format!("Use /{} with what to say.", asked.name()));
        }
        return Ok(match asked {
            Asked::Petition(_) => Answer::Say(ReportLine::new(
                PETITION_EMPTY,
                PROGRAM_COLOUR,
                "Use /petition with what to say.",
            )),
            Asked::GuideHelp(_) => Answer::Say(ReportLine::new(
                GUIDE_EMPTY,
                PROGRAM_COLOUR,
                "Use /guidehelp with what to say.",
            )),
            Asked::Bug(_) => Answer::Say(bug_empty()),
            Asked::Feedback(_) | Asked::ViewPetition | Asked::DeletePetition => Answer::Nothing,
        });
    }
    offered(asked, world)?;
    let echo = program
        .then(|| echo(asked))
        .flatten()
        .map(|line| PendingEcho::new(asked, line));
    Ok(Answer::Send(Box::new(command(asked, world, stamp)), echo))
}

/// The line the program prints once a report goes, where it prints one.
fn echo(asked: &Asked) -> Option<ReportLine> {
    let (id, colour, fallback) = match asked {
        Asked::Petition(_) => (PETITION_SENT, 0, "Your petition was sent."),
        // The echo's colour is inferred to match the petition's.
        Asked::GuideHelp(_) => (GUIDE_SENT, 0, "Your request for a guide was sent."),
        Asked::Bug(_) => return Some(bug_sent()),
        Asked::Feedback(_) | Asked::ViewPetition | Asked::DeletePetition => return None,
    };
    let mut line = ReportLine::new(id, colour, fallback);
    if matches!(asked, Asked::Petition(_) | Asked::GuideHelp(_)) {
        line.arguments.push(asked.words().to_owned());
    }
    Some(line)
}

/// Where the player stands, when the client knows.
pub(crate) fn place(world: &ClientWorld) -> Option<BugPlace> {
    world.player().map(|player| BugPlace {
        x: player.position.x,
        y: player.position.y,
        z: player.position.z,
        heading: player.position.heading,
    })
}

/// The command a typed report sends, for this admission.
fn command(asked: &Asked, world: &ClientWorld, stamp: crate::outbox::Stamp) -> ClientCommand {
    match asked {
        Asked::Petition(words) | Asked::GuideHelp(words) => {
            ClientCommand::Report(stamp.on(ReportCommand::Petition {
                text: words.clone(),
            }))
        }
        Asked::ViewPetition => ClientCommand::Report(stamp.on(ReportCommand::ViewPetition)),
        Asked::DeletePetition => ClientCommand::Report(stamp.on(ReportCommand::DeletePetition)),
        Asked::Feedback(words) => ClientCommand::Report(stamp.on(ReportCommand::Feedback {
            text: words.clone(),
            place: place(world),
        })),
        Asked::Bug(words) => {
            let (category, text) = category(words);
            let (category, text) = if text.is_empty() {
                (BugCategory::Other, words.as_str())
            } else {
                (category, text)
            };
            ClientCommand::Report(stamp.on(ReportCommand::Bug {
                report: BugReport {
                    category,
                    text: text.to_owned(),
                    place: place(world),
                    target: world.target_intent().and_then(|target| {
                        let spawn_id = target.spawn_id?;
                        let spawn = world.spawn(spawn_id)?;
                        Some(BugTarget {
                            spawn_id,
                            name: spawn.state.name.clone(),
                        })
                    }),
                    // The line has no check boxes.
                    repeatable: false,
                    crash: false,
                    character_flags: false,
                },
            }))
        }
    }
}

/// Registers the lines the report commands print. The report windows keep
/// their place in the frame's listing, since they also read typing.
pub(crate) struct ReportsPlugin;

impl Plugin for ReportsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, say.in_set(crate::Slot::Answers));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_client_core::stamp::Stamp;
    use eq_client_core::stamp::Stamped;

    #[test]
    fn typed_lines_name_their_report_and_keep_their_words() {
        assert_eq!(
            Asked::typed("/petition  I am stuck. "),
            Some(Asked::Petition("I am stuck.".into()))
        );
        assert_eq!(
            Asked::typed("/BugReport pathing: the guard"),
            Some(Asked::Bug("pathing: the guard".into()))
        );
        assert_eq!(
            Asked::typed("/feedback"),
            Some(Asked::Feedback(String::new()))
        );
        assert_eq!(
            Asked::typed("/GuideHelp  where is the bank"),
            Some(Asked::GuideHelp("where is the bank".into()))
        );
        assert_eq!(Asked::typed("/pet attack"), None);
        assert_eq!(Asked::typed("petition"), None);
    }

    #[test]
    fn a_leading_category_word_needs_its_colon_and_a_known_name() {
        assert_eq!(
            category("pathing: the guard walks into the wall"),
            (BugCategory::Pathing, "the guard walks into the wall")
        );
        assert_eq!(
            category("Doors: it will not open"),
            (BugCategory::DoorsAndPortals, "it will not open")
        );
        // Not a category: the whole line is the text, under Other.
        assert_eq!(
            category("Note: the guard walks into the wall"),
            (BugCategory::Other, "Note: the guard walks into the wall")
        );
        assert_eq!(
            category("pathing the guard"),
            (BugCategory::Other, "pathing the guard")
        );
    }

    /// A Titanium world with the player admitted, and a stamp for it.
    fn admitted() -> (crate::online::OnlineState, crate::outbox::Stamp) {
        let (sender, _receiver) = std::sync::mpsc::sync_channel(4);
        let mut online = crate::online::OnlineState::new(true);
        crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
        let outbox = crate::outbox::Outbox::new(Some(sender));
        let stamp = outbox.stamp(online.world()).unwrap();
        (online, stamp)
    }

    #[test]
    fn the_petition_queue_words_send_without_a_line_where_the_server_takes_them() {
        assert_eq!(Asked::typed("/viewpetition"), Some(Asked::ViewPetition));
        assert_eq!(
            Asked::typed("/DeletePetition please"),
            Some(Asked::DeletePetition)
        );
        let (mut online, stamp) = admitted();
        for (asked, expected) in [
            (Asked::ViewPetition, ReportCommand::ViewPetition),
            (Asked::DeletePetition, ReportCommand::DeletePetition),
        ] {
            let Ok(Answer::Send(command, echo)) = answer(&asked, online.world(), stamp) else {
                panic!("expected {asked:?} to send");
            };
            assert!(echo.is_none());
            assert!(
                matches!(*command, ClientCommand::Report(Stamped { ref command, .. }) if *command == expected)
            );
        }
        crate::online::testing::enter_with(
            &mut online,
            2,
            crate::online::testing::player(1),
            None,
            vec![Capability::Petitioning],
        );
        assert_eq!(
            answer(&Asked::ViewPetition, online.world(), stamp),
            Err("This client does not take /viewpetition that way yet.".to_owned())
        );
    }

    #[test]
    fn fixed_qol_reports_route_blank_tails_and_preserve_nonblank_words_on_each_generation() {
        use crate::report_windows::Report;
        for generation in [GameDialect::Titanium, GameDialect::EqMac, GameDialect::Rof2] {
            let (mut online, stamp) = admitted();
            crate::online::testing::generation(&mut online, generation);
            let world = online.world();
            for (asked, report) in [
                (Asked::Bug(String::new()), Report::Bug),
                (Asked::Bug("  \t ".into()), Report::Bug),
                (Asked::Feedback(String::new()), Report::Feedback),
                (Asked::Feedback("  \t ".into()), Report::Feedback),
            ] {
                assert!(
                    matches!(answer(&asked, world, stamp),
                    Ok(Answer::Open(opened)) if opened == report),
                    "{generation:?}: {asked:?}"
                );
            }
            for (words, expected_category, expected_text) in [
                ("pathing: blocked", BugCategory::Pathing, "blocked"),
                ("pathing:", BugCategory::Other, "pathing:"),
                ("pathing:   ", BugCategory::Other, "pathing:   "),
                ("unknown: blocked", BugCategory::Other, "unknown: blocked"),
            ] {
                let Answer::Send(command, _) =
                    answer(&Asked::Bug(words.into()), world, stamp).unwrap()
                else {
                    panic!("expected a nonblank report: {generation:?}: {words}");
                };
                let ClientCommand::Report(Stamped {
                    stamp:
                        Stamp {
                            session_id,
                            created,
                        },
                    command: ReportCommand::Bug { report },
                }) = *command
                else {
                    panic!("expected a bug report");
                };
                assert_eq!(session_id, stamp.session_id);
                assert_eq!(created, stamp.created);
                assert_eq!(report.category, expected_category);
                assert_eq!(report.text, expected_text);
                assert!(report.place.is_some());
            }
            assert!(
                matches!(answer(&Asked::Feedback("a note".into()), world, stamp),
                Ok(Answer::Send(command, _)) if matches!(*command,
                    ClientCommand::Report(Stamped { command: ReportCommand::Feedback { ref text, .. }, .. }) if text == "a note"))
            );
        }
    }

    #[test]
    fn a_sent_report_carries_the_programs_echo_by_its_id() {
        let (online, stamp) = admitted();
        let world = online.world();
        let echo = |asked: Asked| match answer(&asked, world, stamp) {
            Ok(Answer::Send(_, echo)) => echo,
            other => panic!("{other:?}"),
        };
        let petition = echo(Asked::Petition("I am stuck".into())).unwrap();
        assert_eq!(
            (
                petition.line.id,
                petition.line.colour,
                petition.line.arguments.as_slice()
            ),
            (PETITION_SENT, 0, ["I am stuck".to_owned()].as_slice())
        );
        let guide = echo(Asked::GuideHelp("where is the bank".into())).unwrap();
        assert_eq!((guide.line.id, guide.line.colour), (GUIDE_SENT, 0));
        let bug = echo(Asked::Bug("pathing: the guard".into())).unwrap();
        assert_eq!((bug.line.id, bug.line.colour), (BUG_SENT, PROGRAM_COLOUR));
        assert_eq!(bug.line.arguments, Vec::<String>::new());
        // The program's feedback window prints nothing once it sends.
        assert_eq!(echo(Asked::Feedback("a note".into())), None);
        // Without an installation's lines, this client's words stand in.
        assert_eq!(bug.line.said(None).words.text, "Your bug report was sent.");
    }
}

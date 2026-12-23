//! The chat, logged as the official client logs it, for parsers and timers
//! that read its logs: on unless the character's options or else the
//! installation's `eqclient.ini` turn it off, `/log` turns it on and off and
//! the character's options keep that, and each line goes to
//! `Logs\eqlog_<character>_<server>.txt` in the installation.
use crate::chat::commands::{Handled, Line};
use bevy::prelude::*;
use eq_client_core::logs;
use eq_client_state::{ask, asks::Asks};
use std::io::Write as _;

mod diagnostic;
mod jsonl;
pub(crate) use diagnostic::trace_lines;

/// The file the chat goes to, and how far it has gone.
#[derive(Resource)]
pub(crate) struct ChatLog {
    /// The newest chat line written or passed over.
    seen: u64,
    plain: Output,
    json: Option<jsonl::Log>,
}

impl FromWorld for ChatLog {
    fn from_world(world: &mut World) -> Self {
        Self {
            seen: 0,
            plain: Output::default(),
            json: world
                .get_resource::<crate::ViewerSettings>()
                .and_then(|settings| settings.0.eq_directory.as_deref())
                .and_then(jsonl::Log::open),
        }
    }
}

impl ChatLog {
    /// Bind typed details to the exact visible line. Formatting, filters
    /// and whether a notice gets a line are still the chat owner's job.
    pub(super) fn remember(
        &mut self,
        history: &eq_client_core::chat::ChatHistory,
        notice: &eq_client_core::world::Notice,
        damage: &[eq_client_core::combat::Damage],
    ) {
        let id = history.revision();
        if let Some(log) = &mut self.json
            && let Some(line) = history.line(id)
        {
            log.remember(id, notice, line, damage);
        }
    }
}

/// Turns logging on or off for a `/log`, saying so as the official client
/// does, and writes each new chat line to the character's log.
pub(crate) fn write(
    (settings, messages): (
        Res<crate::ViewerSettings>,
        Option<Res<crate::hud::messages::Messages>>,
    ),
    online: Res<crate::online::OnlineState>,
    (mut chat, mut asks): (ResMut<crate::chat::ChatState>, ResMut<Asks>),
    (mut log, mut options): (ResMut<ChatLog>, ResMut<crate::options::OptionsState>),
) {
    let mut writes = options.options.log;
    if asks.take::<Toggle>().is_some() {
        let on = !options.options.log;
        options.options.log = on;
        let (id, fallback) = if on {
            (logs::LOGGING_ON, logs::LOGGING_ON_TEXT)
        } else {
            (logs::LOGGING_OFF, logs::LOGGING_OFF_TEXT)
        };
        let words = messages.as_deref().map_or_else(
            || fallback.to_owned(),
            |messages| messages.text(id, fallback),
        );
        // The official client writes these lines itself, so the log takes
        // them even in this client's words, where the installation lacks
        // the string.
        chat.history
            .push(crate::chat::system_line(crate::chat::Said::official(words)));
        // The official client writes its *OFF* line before it stops, as it
        // writes its *ON* line as it starts.
        writes = true;
    }
    let newest = chat.history.revision();
    if newest <= log.seen {
        return;
    }
    let seen = std::mem::replace(&mut log.seen, newest);
    let ChatLog { plain, json, .. } = &mut *log;
    let mut structured = json.as_mut().map(jsonl::Log::batch);
    // Lines before a character is in the world, or while logging is off,
    // are passed over.
    let (true, Some(directory), Some(player), Some(server)) = (
        writes,
        settings.0.eq_directory.as_deref(),
        online.world().player(),
        online.world().world_name(),
    ) else {
        return;
    };
    let now = jiff::Zoned::now();
    let context = jsonl::Context {
        world: online.world(),
        connection: online.connection_revision,
        server,
        player: &player.name,
        time: now.timestamp(),
    };
    let mut text = String::new();
    // A line in this client's own words is never the official client's,
    // so the log leaves it out (`logs::words`).
    let lines = chat.history.lines(eq_client_core::chat::ChatTab::All);
    for (id, line) in lines.into_iter().filter(|(id, _)| *id > seen) {
        let placed = |heard| crate::languages::tongue_place(messages.as_deref(), heard);
        if let Some(words) = logs::words(line, &player.name, &placed) {
            text.push_str(&logs::line(
                now.datetime(),
                &read(words, messages.as_deref()),
            ));
        }
        if let Some(batch) = &mut structured {
            batch.add(&context, id, line);
        }
    }
    let name = logs::file_name(&player.name, server);
    if let Some(batch) = structured {
        batch.append(directory, &name);
    }
    plain.append(directory, name.into(), &text);
}

#[derive(Default)]
struct Output {
    file: Option<(std::path::PathBuf, std::fs::File)>,
}

impl Output {
    fn append(&mut self, directory: &std::path::Path, name: std::path::PathBuf, text: &str) {
        if text.is_empty() {
            return;
        }
        let folder = directory.join("Logs");
        let path = folder.join(name);
        if self.file.as_ref().is_none_or(|(open, _)| *open != path) {
            let opened = std::fs::create_dir_all(&folder).and_then(|()| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
            });
            match opened {
                Ok(file) => self.file = Some((path, file)),
                Err(error) => {
                    warn!("Could not open the chat log {}: {error}", path.display());
                    self.file = None;
                    return;
                }
            }
        }
        if let Some((name, file)) = self.file.as_mut()
            && let Err(error) = file.write_all(text.as_bytes())
        {
            warn!("Could not write the chat log {}: {error}", name.display());
            self.file = None;
        }
    }
}

/// A log line's words: the installed client's string where the line has
/// one and the installation has the table, and this client's words
/// otherwise.
fn read(words: logs::Words, messages: Option<&crate::hud::messages::Messages>) -> String {
    match (words.string_id, messages) {
        (Some(id), Some(messages)) => messages.official(id, &words.arguments, &words.text),
        _ => words.text,
    }
}

/// A chat line as the chat window shows it: in the words its log writes,
/// without the time, with its item links moved to where its message lands
/// in those words. A line in this client's own words, which the log leaves
/// out, shows as it reads.
pub(crate) fn shown(
    line: &eq_client_core::chat::ChatLine,
    player: &str,
    messages: Option<&crate::hud::messages::Messages>,
) -> eq_client_core::chat::Message {
    // The words are read with a mark in the message's place, so its links
    // can follow it wherever the installed string puts it.
    const MARK: &str = "\u{1}";
    let mut marked = line.clone();
    MARK.clone_into(&mut marked.message.text);
    marked.message.item_links.clear();
    let mut message = line.message.clone();
    let placed = |heard| crate::languages::tongue_place(messages, heard);
    let Some(words) = logs::words(&marked, player, &placed) else {
        return message;
    };
    let words = read(words, messages);
    if let Some((before, after)) = words.split_once(MARK) {
        message.text = format!("{before}{}{after}", line.message.text);
        for link in &mut message.item_links {
            link.text_start += before.len();
            link.text_end += before.len();
        }
    } else {
        // A string that leaves the message out leaves its links out too.
        message.text = words;
        message.item_links.clear();
    }
    message
}

/// A `/log`, waiting to turn the chat log on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Toggle;
ask!(Toggle, Replaces, Taken, AnyWorld);

/// `/log`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    line.text
        .eq_ignore_ascii_case("/log")
        .then(|| line.ask(Toggle))
}

/// Registers the chat log and the trace lines, after the buff windows and
/// before the outbox and the inventory's refusals in the frame's
/// presentation.
pub(crate) struct LogsPlugin;

impl Plugin for LogsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (write, trace_lines)
                .chain()
                .after(crate::buffs::hover)
                .after(crate::buffs::skinned_details)
                .after(crate::buffs::short_window)
                .after(crate::buffs::cancel)
                .before(crate::chat::refusals::show)
                .before(crate::inventory::say_refusals)
                .in_set(crate::Stage::Present),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::{OnlineState, testing};

    #[test]
    fn speech_reads_by_the_installed_string() {
        let messages = crate::hud::messages::Messages::parse(
            "EQST0002
0 1
1410 %1 speaks%2: %3
",
        );
        let words = || logs::Words {
            string_id: Some(1410),
            arguments: vec!["Examplar".into(), String::new(), "Hail".into()],
            text: "Examplar (say): Hail".into(),
        };
        assert_eq!(read(words(), Some(&messages)), "Examplar speaks: Hail");
        assert_eq!(read(words(), None), "Examplar (say): Hail");
        // A string the table lacks falls back to this client's words.
        let missing = logs::Words {
            string_id: Some(1416),
            ..words()
        };
        assert_eq!(read(missing, Some(&messages)), "Examplar (say): Hail");
    }

    #[test]
    fn raid_speech_keeps_the_empty_tongues_place() {
        use eq_client_core::chat::{ChannelName, ChatLine, Message, Source};
        let messages = crate::hud::messages::Messages::parse(
            "EQST0002
0 2
5109 Mine, '%1'
5112 %1 raid, %2 '%3'
",
        );
        let line = |sender: &str| ChatLine {
            channel: ChannelName::Raid,
            message_type: None,
            tongue: None,
            sender: Some(sender.into()),
            target: None,
            message: Message {
                message: None,
                message_hex: None,
                text: "go".into(),
                item_links: Vec::new(),
            },
            source: Source::Server,
        };
        // Another's line leaves the tongue's place empty, so two spaces stay
        // before the quote, as the installed string has them.
        assert_eq!(
            shown(&line("Examplar"), "Tester", Some(&messages)).text,
            "Examplar raid,  'go'"
        );
        // The player's own line, which the session records as the others
        // hear it.
        assert_eq!(
            shown(&line("Tester"), "Tester", Some(&messages)).text,
            "Mine, 'go'"
        );
    }

    #[test]
    fn the_chat_shows_a_line_in_its_logs_words_with_its_links() {
        use eq_client_core::chat::{ChannelName, ChatLine, Message, Source};
        let messages = crate::hud::messages::Messages::parse(
            "EQST0002
0 1
1410 %1 speaks%2: %3
",
        );
        let dagger = eq_client_core::ItemLink {
            body: "synthetic".into(),
            text: "Rusty Dagger".into(),
            item_id: 7,
            start: 0,
            end: 0,
            text_start: 4,
            text_end: 16,
        };
        let line = |channel, sender: Option<&str>, source| ChatLine {
            channel,
            message_type: None,
            tongue: None,
            sender: sender.map(str::to_owned),
            target: None,
            message: Message {
                message: None,
                message_hex: None,
                text: "WTS Rusty Dagger".into(),
                item_links: vec![dagger.clone()],
            },
            source,
        };
        // The link's words, wherever the line's words put them.
        let linked = |message: &Message| {
            let [only] = &message.item_links[..] else {
                panic!("one link");
            };
            message.text[only.text_start..only.text_end].to_owned()
        };
        let say = line(ChannelName::Say, Some("Examplar"), Source::Server);
        let heard = shown(&say, "Other", Some(&messages));
        assert_eq!(heard.text, "Examplar speaks: WTS Rusty Dagger");
        assert_eq!(linked(&heard), "Rusty Dagger");
        // Without the table, the line is in this client's words.
        let fallback = shown(&say, "Other", None);
        assert_eq!(fallback.text, "Examplar (say): WTS Rusty Dagger");
        assert_eq!(linked(&fallback), "Rusty Dagger");
        // The game's lines and this client's own read as they are.
        for source in [Source::Server, Source::Client] {
            let system = shown(
                &line(ChannelName::System, None, source),
                "Other",
                Some(&messages),
            );
            assert_eq!(system.text, "WTS Rusty Dagger");
            assert_eq!(linked(&system), "Rusty Dagger");
        }
    }

    #[test]
    fn jsonl_is_opt_in_and_respects_channels_and_the_log_switch() {
        use eq_client_core::chat::{ChannelName, Source};
        let directory = scratch();
        let folder = directory.join("Logs");
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("eqlog_Examplar_ExampleWorld.jsonl");
        let mut app = logging_app(&directory);
        let push = |app: &mut App, channel, text: &str| {
            let mut line = crate::chat::system_line(crate::chat::Said::official(text));
            line.channel = channel;
            line.source = Source::Server;
            line.sender = Some("Tinker".into());
            app.world_mut()
                .resource_mut::<crate::chat::ChatState>()
                .history
                .push(line);
            app.update();
        };
        push(&mut app, ChannelName::Say, "Before");
        assert!(!file.exists());
        drop(app);
        let config = folder.join("eqlog.json");
        std::fs::write(&config, r#"{"enabled":true,"say":false}"#).unwrap();
        let mut app = logging_app(&directory);
        push(&mut app, ChannelName::Say, "Text only");
        push(&mut app, ChannelName::System, "Other");
        assert!(!file.exists());
        let words = "Hail, \"Éowyn\"\nsecond line";
        push(&mut app, ChannelName::Group, words);
        crate::chat::commands::testing::ask(&mut app, super::Toggle);
        app.update();
        push(&mut app, ChannelName::Group, "Off");
        crate::chat::commands::testing::ask(&mut app, super::Toggle);
        app.update();
        push(&mut app, ChannelName::Group, "Back");
        drop(app);
        let rows = json_lines(&file);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["text"], words);
        assert_eq!(rows[0]["channel_name"], "group");
        assert_eq!(rows[0]["sender"], "Tinker");
        assert_eq!(rows[0]["character"], "Examplar");
        assert_eq!(rows[0]["server"], "ExampleWorld");
        assert_eq!(rows[1]["text"], "Back");
        let text = std::fs::read_to_string(file.with_extension("txt")).unwrap();
        assert!(text.contains("Before") && text.contains("Text only"));
        assert!(!text.contains("Off"));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn bad_json_settings_and_an_unwritable_json_log_leave_text_logging_alone() {
        let directory = scratch();
        let folder = directory.join("Logs");
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("eqlog_Examplar_ExampleWorld.jsonl");
        let config = folder.join("eqlog.json");
        let run = |settings, text| {
            std::fs::write(&config, settings).unwrap();
            let mut app = logging_app(&directory);
            app.world_mut()
                .resource_mut::<crate::chat::ChatState>()
                .history
                .push(crate::chat::system_line(crate::chat::Said::official(text)));
            app.update();
        };
        run(
            r#"{"enabled":true,"system":true,"typo":true}"#,
            "Bad config",
        );
        assert!(!file.exists());
        let settings = r#"{"enabled":true,"system":true}"#;
        std::fs::create_dir(&file).unwrap();
        run(settings, "Blocked file");
        std::fs::remove_dir(&file).unwrap();
        run(settings, "First");
        run(settings, "Second");
        let rows = json_lines(&file);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["schema"], 1);
        assert_eq!(rows[0]["text"], "First");
        assert_eq!(rows[1]["text"], "Second");
        let text = std::fs::read_to_string(file.with_extension("txt")).unwrap();
        for expected in ["Bad config", "Blocked file", "First", "Second"] {
            assert!(text.contains(expected), "{text}");
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn jsonl_keeps_npc_speech_item_links_and_hits_without_parsing_the_display() {
        use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
        use eq_client_core::{
            WorldEvent, WorldUpdate,
            chat::{ItemLink, NPC_SAY, RichText},
            combat::{Damage, DamageOutcome},
        };
        let directory = scratch();
        let folder = directory.join("Logs");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(
            folder.join("eqlog.json"),
            r#"{"enabled":true,"npc":true,"combat":true,"system":true}"#,
        )
        .unwrap();
        let mut app = logging_app(&directory);
        let (send, recv) = std::sync::mpsc::channel();
        app.insert_resource(crate::online::Updates(std::sync::Mutex::new(Some(recv))))
            .insert_resource(crate::hud::messages::Messages::parse(
                "EQST0002\n0 3\n1032 [%2] / %1\n12162 Impact\n5555 Other\n",
            ))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Update, crate::online::receive.before(write));
        let mut words = RichText::from("See Rusty Dagger");
        words.item_links.push(ItemLink {
            body: "synthetic".into(),
            text: "Rusty Dagger".into(),
            item_id: 7,
            start: 4,
            end: 27,
            text_start: 4,
            text_end: 16,
        });
        send.send(WorldUpdate::ServerMessage {
            string_id: NPC_SAY,
            arguments: vec!["Guard O'Neil".into(), words],
            message_type: None,
        })
        .unwrap();
        send.send(WorldUpdate::Game(WorldEvent::Damage(Damage {
            source_id: 7,
            target_id: 7,
            kind: 1,
            outcome: DamageOutcome::Hit(33),
            spell_id: None,
            push: None,
        })))
        .unwrap();
        // The loot switch is off. A hidden category must not leak through system.
        for kind in [286, 273] {
            send.send(WorldUpdate::ServerMessage {
                string_id: 5555,
                arguments: vec![],
                message_type: Some(kind),
            })
            .unwrap();
        }
        app.update();
        app.update();
        drop(app);
        let rows = json_lines(&folder.join("eqlog_Examplar_ExampleWorld.jsonl"));
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert_eq!(rows[0]["sender"], "Guard O'Neil");
        assert_eq!(rows[0]["event"], "npc_say");
        assert_eq!(rows[0]["speech"]["text"], "See Rusty Dagger");
        assert_eq!(rows[0]["arguments"][1]["item_links"][0]["item_id"], 7);
        assert_eq!(rows[1]["category"], "combat");
        assert_eq!(rows[1]["outcome"], "hit");
        assert_eq!(rows[1]["amount"], 33);
        assert_eq!(rows[1]["target_id"], 7);
        assert_eq!(rows[2]["message_type"], 273);
        assert_eq!(rows[2]["string_id"], 5555);
        assert!(
            rows[0]["timestamp"]
                .as_str()
                .unwrap()
                .parse::<jiff::Timestamp>()
                .is_ok()
        );
        assert!(rows[0]["session_id"].is_string());
        std::fs::remove_dir_all(directory).unwrap();
    }

    fn json_lines(path: &std::path::Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn scratch() -> std::path::PathBuf {
        let base = std::env::temp_dir();
        for i in 0.. {
            let path = base.join(format!("eq-log-{}-{i}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return path,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("{error}"),
            }
        }
        unreachable!()
    }

    fn logging_app(directory: &std::path::Path) -> App {
        let mut app = crate::testing::app();
        app.world_mut().remove_resource::<ChatLog>();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(directory.to_owned());
        let mut online = OnlineState::new(true);
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::WorldName {
                short_name: "ExampleWorld".into(),
            }],
        );
        let mut player = testing::player(7);
        player.name = "Examplar".into();
        testing::admit(&mut online, 1, player);
        app.insert_resource(online)
            .init_resource::<crate::chat::ChatState>()
            .init_resource::<eq_client_state::asks::Asks>()
            .init_resource::<ChatLog>()
            .add_systems(Update, write);
        app
    }

    #[test]
    fn the_chat_goes_to_the_characters_log_until_log_turns_it_off() {
        let directory = scratch();
        let mut app = logging_app(&directory);
        let say = |app: &mut App, said: crate::chat::Said| {
            app.world_mut()
                .resource_mut::<crate::chat::ChatState>()
                .history
                .push(crate::chat::system_line(said));
            app.update();
        };
        let official = crate::chat::Said::official;
        say(&mut app, official("Arrived in The Qeynos Hills."));
        // This client's own words are never the official client's, so the
        // log leaves them out.
        say(&mut app, "Nobody here by that name.".into());
        say(&mut app, official("\u{c9}p\u{e9}e \u{2026}"));
        crate::chat::commands::testing::ask(&mut app, super::Toggle);
        app.update();
        say(&mut app, official("Not logged."));
        let file = directory
            .join("Logs")
            .join("eqlog_Examplar_ExampleWorld.txt");
        let written = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = written.lines().collect();
        assert_eq!(lines.len(), 3, "{written}");
        assert!(lines[0].starts_with('['));
        assert!(lines[0].ends_with("] Arrived in The Qeynos Hills."));
        // Non-ASCII text goes as the UTF-8 it came in.
        assert!(lines[1].ends_with("] \u{c9}p\u{e9}e \u{2026}"));
        // The official client writes its *OFF* line, then nothing more.
        assert!(lines[2].ends_with(logs::LOGGING_OFF_TEXT));
        // Its *ON* line starts the log again.
        crate::chat::commands::testing::ask(&mut app, super::Toggle);
        app.update();
        let written = std::fs::read_to_string(&file).unwrap();
        assert!(
            written
                .lines()
                .nth(3)
                .is_some_and(|line| line.ends_with(logs::LOGGING_ON_TEXT)),
            "{written}"
        );
        // Every line ends as the official client ends its lines.
        assert!(written.ends_with("\r\n"));
        assert_eq!(
            written.matches("\r\n").count(),
            written.matches('\n').count()
        );
        assert_eq!(written.matches('\n').count(), 4);
        crate::chat::commands::testing::ask(&mut app, super::Toggle);
        app.update();
        // And the character's options keep the choice.
        assert!(
            !app.world()
                .resource::<crate::options::OptionsState>()
                .options
                .log
        );
        // The chat says logging went off.
        let chat = app.world().resource::<crate::chat::ChatState>();
        assert!(
            chat.history
                .lines(eq_client_core::chat::ChatTab::All)
                .iter()
                .any(|(_, line)| line.message.text == logs::LOGGING_OFF_TEXT)
        );
        let _ = std::fs::remove_dir_all(&directory);
    }
}

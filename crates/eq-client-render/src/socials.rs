//! Per-character social hotbuttons. Each due line uses ordinary chat input.
mod definition;
pub(crate) mod editor;
#[cfg(test)]
mod import_tests;
pub(crate) mod page;

use crate::chat::commands::{self, Handled, Ran, Runner, SlashCommands};
pub(crate) use definition::Request;
use definition::{Catalog, HotButton, HotButtonRefusal, Line};
use eq_client_state::{ask, asks::Asks};

/// `/hotbutton`'s lines (0x4735cc, read R45): written, all 120 taken, and
/// the four help lines with no name.
const HOT_BUTTON_MADE: u32 = 0x33e2;
const HOT_BUTTON_FULL: u32 = 0x33e3;
const HOT_BUTTON_HELP: [(u32, &str); 4] = [
    (0x33de, "Use /hotbutton name [colour] text"),
    (0x33df, "makes a hotbutton named name that runs text,"),
    (
        0x33e0,
        "in the colour given, a number, if one follows the name,",
    ),
    (0x33e1, "and puts it on the cursor."),
];

use crate::{
    chat::{ChatState, system_line},
    hud::hotbar::{self, Action, Bindings, Slot},
    online::OnlineState,
    outbox::Outbox,
    profile_files::{self, FileKind, Found, Profile, Store},
};
use bevy::prelude::*;
use std::{sync::Arc, time::Instant};

/// A named step's authority to dispatch work in the social runner.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScriptDispatch {
    Continue,
    OneLine,
}

pub(crate) struct Queued {
    pub(crate) request: Request,
    pub(crate) owner: Option<Arc<()>>,
}

ask!(Queued, Replaces, WorldResets, AnyWorld);

/// Asks for a hotbutton of this name that runs this line, as `/hotbutton`
/// makes one: it goes on the cursor, and the chat says so.
pub(crate) fn ask_button(asks: &mut Asks, name: &str, line: &str) {
    asks.ask(Queued {
        request: Request::HotButton(Some(HotButton::new(name, line))),
        owner: None,
    });
}

/// Stops the social that runs, and one asked for: the player departs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stop;
ask!(Stop, Replaces, WorldResets, AnyWorld);

/// Asks for a social request, typed, pressed or a script's. A cancel can
/// supersede a pending activation, even before it starts.
pub(crate) fn queue(
    asks: &mut Asks,
    request: Request,
    owner: Option<Arc<()>>,
) -> Result<(), String> {
    if asks.waiting::<Queued>().is_some() && !matches!(request, Request::Cancel) {
        return Err("A social request is already pending".into());
    }
    asks.ask(Queued { request, owner });
    Ok(())
}

/// `/social` and `/hotbutton`.
pub(crate) fn command_line(line: &mut commands::Line) -> Option<Handled> {
    Some(
        Request::parse(line.text)?
            .and_then(|request| queue(line.asks, request, None))
            .map(|()| Ran::Done)
            .map_err(Into::into),
    )
}

#[derive(Resource, Default)]
pub(crate) struct State {
    page: u8,
    file: Store,
    catalog: Catalog,
    load_error: Option<String>,
    run: Option<Run>,
    last: Option<&'static str>,
}

impl AsMut<crate::profile_files::Store> for State {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.file
    }
}

struct Run {
    id: u32,
    owner: Option<Arc<()>>,
    admission: u64,
    lines: Vec<Line>,
    next: usize,
    due: Instant,
}

impl State {
    /// Seed a bound social for normal input-system tests without profile writes.
    #[cfg(test)]
    pub(crate) fn bound_for_test(text: &str) -> (Self, Bindings) {
        let Request::Set(entry) = Request::parse(text).unwrap().unwrap() else {
            panic!("social definition");
        };
        let mut state = Self::default();
        state.catalog.set(entry).unwrap();
        let id = state.catalog.named("Test").unwrap();
        state.file.profile = Some(profile_files::CharacterProfile {
            character: "Example".into(),
            world: "Fixture".into(),
        });
        let mut bindings = Bindings::default();
        bindings.0[0] = Some(Action::Social(id));
        (state, bindings)
    }

    pub(crate) fn imported_id(&self, slot: u8) -> Option<u32> {
        self.catalog.imported_id(slot)
    }

    pub(crate) fn name(&self, id: u32) -> Option<&str> {
        self.catalog
            .entries
            .get(&id)
            .map(|entry| entry.name.as_str())
    }

    fn cancel(&mut self, reason: &'static str) -> bool {
        if self.run.take().is_some() {
            self.last = Some(reason);
            true
        } else {
            false
        }
    }

    /// A world reset stops the sequence even if an admission is then restored.
    pub(crate) fn reset(&mut self) {
        self.cancel("world reset");
    }

    /// A script can lose its executor between any two due lines.
    fn retire_script(&mut self, script: Option<&crate::script::Script>, online: &OnlineState) {
        if self
            .run
            .as_ref()
            .and_then(|run| run.owner.as_ref())
            .is_some_and(|owner| {
                script.and_then(|script| script.social_dispatch(owner, online))
                    != Some(ScriptDispatch::Continue)
            })
        {
            self.cancel("script ownership ended");
        }
    }

    fn start(
        &mut self,
        id: u32,
        admission: u64,
        now: Instant,
        owner: Option<Arc<()>>,
    ) -> Result<(), String> {
        if self.run.is_some() {
            return Err("A social is already running. Use /social cancel to stop it.".into());
        }
        let social = self
            .catalog
            .entries
            .get(&id)
            .ok_or("This social is unavailable")?;
        self.run = Some(Run {
            id,
            owner,
            admission,
            lines: social.program()?,
            next: 0,
            due: now,
        });
        self.last = Some("running");
        Ok(())
    }

    /// Runs at most one due line. A pause starts after submission and never
    /// stands for the result of the command; an ordinary line waits one
    /// step (about 100 ms) before the next, as the program's runner does.
    /// Refusals end the run.
    fn tick(
        &mut self,
        admission: Option<u64>,
        now: Instant,
        submit: impl FnOnce(&str) -> Result<(), String>,
    ) -> Option<String> {
        let run = self.run.as_mut()?;
        if Some(run.admission) != admission {
            self.cancel("admission changed");
            return None;
        }
        if now < run.due {
            return None;
        }
        let Some(line) = run.lines.get(run.next) else {
            self.cancel("completed");
            return None;
        };
        if let Some(command) = line.command.as_deref()
            && let Err(error) = submit(command)
        {
            let line_number = run.next + 1;
            self.cancel("refused");
            return Some(format!("Social stopped at line {line_number}. {error}"));
        }
        run.next += 1;
        run.due = now + line.pause;
        // A last line's one step leaves nothing to wait for.
        if run.next == run.lines.len() && line.pause <= definition::STEP {
            self.cancel("completed");
        }
        None
    }

    fn require_profile(&self) -> Result<(), String> {
        if self.file.profile.is_none() {
            return Err("Socials need an active character profile".into());
        }
        if let Some(error) = &self.load_error {
            return Err(error.clone());
        }
        Ok(())
    }

    fn id(&self, name: &str) -> Result<u32, String> {
        self.catalog
            .named(name)
            .ok_or_else(|| format!("Unknown social {name}"))
    }

    fn save(&mut self, now: Instant) {
        self.file.save_own(&FILES, Some(self.catalog.text()), now);
    }

    fn changed(&mut self, id: u32, now: Instant) {
        if self.run.as_ref().is_some_and(|run| run.id == id) {
            self.cancel("definition changed");
        }
        self.save(now);
    }

    fn request(
        &mut self,
        Queued { request, owner }: Queued,
        admission: Option<u64>,
        now: Instant,
        bindings: &mut Bindings,
    ) -> Result<Option<String>, String> {
        if matches!(request, Request::Cancel) {
            if let Some(owner) = &owner
                && self.run.as_ref().is_some_and(|run| {
                    !run.owner
                        .as_ref()
                        .is_some_and(|running| Arc::ptr_eq(owner, running))
                })
            {
                return Err("This script does not own the running social".into());
            }
            return Ok(Some(if self.cancel("cancelled") {
                "Social cancelled.".into()
            } else {
                "No social is running.".into()
            }));
        }
        self.require_profile()?;
        let admission = admission.ok_or("Socials need a character in the world")?;
        Ok(Some(match request {
            Request::List => {
                if self.catalog.entries.is_empty() {
                    "No socials saved. Use /social set Name | /command".into()
                } else {
                    let names = self
                        .catalog
                        .entries
                        .values()
                        .map(|entry| entry.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("Socials\n{names}")
                }
            }
            Request::Show(name) => {
                let entry = &self.catalog.entries[&self.id(&name)?];
                format!("{}\n{}", entry.name, entry.lines.join("\n"))
            }
            Request::Set(entry) => {
                let name = entry.name.clone();
                let edited = self.catalog.named(&name);
                self.catalog.set(entry)?;
                if let Some(id) = edited {
                    self.changed(id, now);
                } else {
                    self.save(now);
                }
                format!("Saved social {name}.")
            }
            Request::Bind { slot, name } => {
                let id = self.id(&name)?;
                if self.file.profile.as_ref().is_some_and(|profile| {
                    self.file
                        .pending(&profile_files::exact_name("socials", profile))
                }) {
                    return Err(
                        "Wait for the social settings to finish saving before binding".into(),
                    );
                }
                let binding = bindings
                    .0
                    .get_mut(slot)
                    .ok_or("Use a hotbar slot from 1 to 10")?;
                *binding = Some(Action::Social(id));
                format!(
                    "Bound {name} to slot {} on page {}.",
                    slot + 1,
                    bindings.page() + 1
                )
            }
            Request::PlayId(id) => {
                self.start(id, admission, now, owner)?;
                return Ok(None);
            }
            Request::Play(name) => {
                self.start(self.id(&name)?, admission, now, owner)?;
                return Ok(None);
            }
            Request::Delete(name) => {
                let id = self.id(&name)?;
                self.catalog.entries.remove(&id);
                self.changed(id, now);
                format!("Deleted social {name}.")
            }
            Request::Cancel => unreachable!("cancellation is handled before the profile check"),
            Request::HotButton(_) => unreachable!("`/hotbutton` is handled by the update"),
        }))
    }

    /// Writes `/hotbutton`'s social and saves it; its ID, to put on the
    /// cursor.
    fn hot_button(&mut self, asked: &HotButton, now: Instant) -> Result<u32, HotButtonRefusal> {
        self.require_profile().map_err(HotButtonRefusal::Invalid)?;
        let edited = self.catalog.named(&asked.name);
        let id = self.catalog.hot_button(asked)?;
        if edited.is_some() {
            self.changed(id, now);
        } else {
            self.save(now);
        }
        Ok(id)
    }

    /// Log local scheduling state for script acceptance without logging macro text.
    pub(crate) fn report(&self, label: &str, now: Instant) {
        let run = self.run.as_ref().map(|run| {
            (
                run.admission,
                run.id,
                run.next,
                run.lines.len(),
                run.due.saturating_duration_since(now).as_millis(),
            )
        });
        info!(label, ?run, last = ?self.last, definitions = self.catalog.entries.len(), "Script social report");
    }
}

const FILES: FileKind = FileKind::new("socials");

/// Follow the same profile owner and retrying settings store as the hotbar.
pub(super) fn prepare(
    settings: Res<crate::ViewerSettings>,
    profile: Res<Profile>,
    mut state: ResMut<State>,
    real: crate::real_clock::RealClock,
) {
    let state = &mut *state;
    let found = state.file.follow(
        &FILES,
        (settings.0.settings_directory.as_ref(), profile.key_ref()),
        real.now(),
        false,
        || None,
    );
    let Some(found) = found else {
        return;
    };
    state.cancel("profile changed");
    state.catalog = Catalog::default();
    state.page = 0;
    state.load_error = None;
    let Some(profile) = state.file.profile.clone() else {
        state.file.loaded_text(String::new());
        return;
    };
    let name = profile_files::exact_name("socials", &profile);
    let catalog = match found {
        Found::Missing => {
            let records = settings
                .0
                .official_settings()
                .map_or_else(Vec::new, |official| {
                    official.character_socials(&profile.character, &profile.world)
                });
            let imported = Catalog::from_native(records);
            if imported.entries.is_empty() {
                Ok(imported)
            } else {
                match state.file.seed(&name, &imported.text()) {
                    Ok(Some(saved)) => Catalog::read(&saved),
                    Ok(None) => Ok(imported),
                    Err(error) => Err(format!("Could not import social settings. {error}")),
                }
            }
        }
        Found::Unreadable => Err("Could not read social settings.".into()),
        found => Catalog::read(&found.text().unwrap_or_default()),
    };
    match catalog {
        Ok(catalog) => state.catalog = catalog,
        Err(error) => {
            state.file.protect(&name, &error);
            state.load_error = Some(error);
        }
    }
    let text = state.catalog.text();
    state.file.loaded_text(text);
}

/// `/hotbutton` (0x4735cc, read R45 and R45b): the help with no name;
/// otherwise the social is written and put on the cursor, as the program
/// attaches it there, with its line, or the program's line when all 120
/// are taken. A name or line this client's socials can't hold is refused
/// in this client's words.
fn hot_button(
    state: &mut State,
    asked: Option<HotButton>,
    now: Instant,
    messages: &crate::hud::messages::Messages,
    chat: &mut ChatState,
    carry: Option<&mut hotbar::carry::Carry>,
) {
    let Some(asked) = asked else {
        for (id, fallback) in HOT_BUTTON_HELP {
            chat.history
                .push(system_line(messages.said_text(id, fallback)));
        }
        return;
    };
    match state.hot_button(&asked, now) {
        Ok(id) => {
            if let Some(carry) = carry {
                carry.put(Action::Social(id));
            }
            let made = format!("Made hotbutton {}.", asked.name);
            chat.history.push(system_line(messages.said_or(
                HOT_BUTTON_MADE,
                std::slice::from_ref(&asked.name),
                &made,
            )));
        }
        Err(HotButtonRefusal::Full) => {
            chat.refuse(messages.said_text(HOT_BUTTON_FULL, "Every hotbutton is taken."));
        }
        Err(HotButtonRefusal::Invalid(reason)) => chat.refuse(reason),
    }
}

/// Consume an explicit editor request or a normal hotbutton activation,
/// then submit one due command through the same path as typed input.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update(
    mut state: ResMut<State>,
    mut bindings: ResMut<Bindings>,
    mut online: ResMut<OnlineState>,
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    commands: Res<SlashCommands>,
    keys: crate::keys::Keys,
    clicks: crate::clicks::Clicks<Slot>,
    (outbox, options): (ResMut<Outbox>, Res<crate::options::OptionsState>),
    script: Option<Res<crate::script::Script>>,
    (time, messages, mut carry): (
        Res<Time<Real>>,
        Option<Res<crate::hud::messages::Messages>>,
        Option<ResMut<hotbar::carry::Carry>>,
    ),
    real: crate::real_clock::RealClock,
) {
    // The frame's own instant, so that the runner's steps follow frames.
    let now = time.last_update().unwrap_or_else(|| real.now());
    state.retire_script(script.as_deref(), &online);
    let admission = online
        .world()
        .session_id()
        .filter(|_| online.in_world() && online.world().camp().is_none());
    if asks.take::<Stop>().is_some() {
        state.cancel("departure requested");
        asks.withdraw::<Queued>();
        return;
    }
    let mut stepped_play = false;
    if let Some(Queued {
        request: Request::HotButton(asked),
        ..
    }) = asks.waiting::<Queued>()
    {
        let asked = asked.clone();
        asks.withdraw::<Queued>();
        let empty = crate::hud::messages::Messages::default();
        let messages = messages.as_deref().unwrap_or(&empty);
        hot_button(
            &mut state,
            asked,
            now,
            messages,
            &mut chat,
            carry.as_deref_mut(),
        );
    }
    if let Some(request) = asks.take::<Queued>() {
        let dispatch = request
            .owner
            .as_ref()
            .map_or(Some(ScriptDispatch::Continue), |owner| {
                script
                    .as_ref()
                    .and_then(|script| script.social_dispatch(owner, &online))
            });
        if let Some(dispatch) = dispatch {
            match state.request(request, admission, now, &mut bindings) {
                Ok(Some(message)) => chat.history.push(system_line(message)),
                Ok(None) => stepped_play = dispatch == ScriptDispatch::OneLine,
                Err(error) => chat.refuse(error),
            }
        }
    } else if let Some((slot, _)) = hotbar::action_slot(online.world(), &keys, &clicks)
        && let Some(Action::Social(id)) = bindings.0.get(slot).copied().flatten()
    {
        if outbox.scripted() {
            chat.refuse("Use a named social step in a script.");
        } else {
            let result = state.require_profile().and_then(|()| {
                let admission = admission.ok_or("Socials need a character in the world")?;
                state.start(id, admission, now, None)
            });
            if let Err(error) = result {
                chat.refuse(error);
            }
        }
    }

    let chat_admission = state
        .run
        .as_ref()
        .and_then(|run| run.owner.as_ref())
        .and_then(|owner| {
            script
                .as_ref()
                .filter(|script| script.social_dispatch(owner, &online).is_some())
                .and_then(|script| script.chat_admission())
        });
    let dispatch = outbox.for_script(chat_admission);
    if let Some(error) = state.tick(admission, now, |command| {
        Runner {
            chat: &mut chat,
            asks: &mut asks,
            commands: &commands,
            online: &mut online,
            outbox: &dispatch,
            qol: &options.options.qol,
        }
        .typed(command)
    }) {
        chat.refuse(error);
    }
    if stepped_play {
        // Even an immediate Resume must leave the stepped run's later lines retired.
        state.cancel("script step ended");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_client_core::{PostureCommand, stamp::Stamp, stamp::Stamped};
    use std::time::Duration;

    fn with_social(text: &str) -> (State, u32) {
        let mut state = State::default();
        let Request::Set(entry) = Request::parse(text).unwrap().unwrap() else {
            panic!("expected social definition");
        };
        state.catalog.set(entry).unwrap();
        let id = state.catalog.named("Test").unwrap();
        (state, id)
    }

    #[test]
    fn timed_lines_wait_after_the_command_and_run_once() {
        let (mut state, id) =
            with_social("/social set Test | /pause 4,/say first | /pause 2 | /sit");
        let now = Instant::now();
        state.start(id, 1, now, None).unwrap();
        assert!(state.start(id, 1, now, None).is_err());
        let mut sent = Vec::new();
        for ms in [0, 399, 400, 599, 600, 601] {
            state.tick(Some(1), now + Duration::from_millis(ms), |line| {
                sent.push((ms, line.to_owned()));
                Ok(())
            });
        }
        assert_eq!(sent, [(0, "/say first".into()), (600, "/sit".into())]);
        assert!(state.run.is_none());
        assert_eq!(state.last, Some("completed"));
    }

    /// R45b: lines run about 100 ms apart, and `/pause 5, /sit` sits at once
    /// and runs the next line after the wait.
    #[test]
    fn ordinary_lines_run_a_step_apart_and_a_pause_comma_runs_first() {
        let (mut state, id) = with_social("/social set Test | /stand | /pause 5, /sit | /say next");
        let now = Instant::now();
        state.start(id, 1, now, None).unwrap();
        let mut sent = Vec::new();
        for ms in [0, 0, 50, 99, 100, 101, 599, 600, 700] {
            state.tick(Some(1), now + Duration::from_millis(ms), |line| {
                sent.push((ms, line.to_owned()));
                Ok(())
            });
        }
        assert_eq!(
            sent,
            [
                (0, "/stand".into()),
                (100, "/sit".into()),
                (600, "/say next".into()),
            ]
        );
        assert!(state.run.is_none());
    }

    #[test]
    fn a_bound_social_dispatches_ordinary_posture_and_chat_requests() {
        use eq_client_core::{ClientCommand, OutboundChat, Posture};

        let (mut state, id) = with_social("/social set Test | /sit | /say Synthetic");
        state.file.profile = Some(profile_files::CharacterProfile {
            character: "Example".into(),
            world: "Fixture".into(),
        });
        let mut bindings = Bindings::default();
        let now = Instant::now();
        let bind = Request::parse("/social bind 10 Test").unwrap().unwrap();
        state
            .request(
                Queued {
                    request: bind,
                    owner: None,
                },
                Some(1),
                now,
                &mut bindings,
            )
            .unwrap();
        assert_eq!(bindings.0[9], Some(Action::Social(id)));
        let mut online = OnlineState::new(true);
        crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
        let mut chat = ChatState::default();
        let mut asks = eq_client_state::asks::Asks::default();
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let outbox = Outbox::new(Some(tx));
        state.start(id, 1, now, None).unwrap();
        // Lines run one step apart.
        for step in [now, now + definition::STEP] {
            assert!(
                state
                    .tick(Some(1), step, |command| {
                        crate::chat::commands::testing::typed(
                            command,
                            (&mut chat, &mut asks),
                            &mut online,
                            &outbox,
                            &eq_client_core::qol::Settings::default(),
                        )
                    })
                    .is_none()
            );
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(ClientCommand::Posture(Stamped {
                stamp: Stamp { session_id: 1, .. },
                command: PostureCommand::Set {
                    spawn_id: 1,
                    posture: Posture::Sitting,
                    ..
                }
            }))
        ));
        assert_eq!(
            rx.try_recv().unwrap(),
            ClientCommand::SendChat(OutboundChat::Say("Synthetic".into()))
        );
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn hotbutton_says_its_help_or_makes_the_social_and_puts_it_on_the_cursor() {
        let (mut state, _) = with_social("/social set Test | /sit");
        state.file.profile = Some(profile_files::CharacterProfile {
            character: "Example".into(),
            world: "Fixture".into(),
        });
        let messages = crate::hud::messages::Messages::default();
        let mut chat = ChatState::default();
        let mut carry = hotbar::carry::Carry::default();
        let now = Instant::now();
        hot_button(
            &mut state,
            None,
            now,
            &messages,
            &mut chat,
            Some(&mut carry),
        );
        assert_eq!(chat.newest(), HOT_BUTTON_HELP[3].1);
        assert_eq!(carry.hotkey(), None);
        let Request::HotButton(asked) = Request::parse("/hotbutton Rest 7 /sit").unwrap().unwrap()
        else {
            panic!("expected /hotbutton");
        };
        hot_button(
            &mut state,
            asked,
            now,
            &messages,
            &mut chat,
            Some(&mut carry),
        );
        let id = state.catalog.named("Rest").unwrap();
        assert_eq!(carry.hotkey(), Some(Action::Social(id)));
        assert_eq!(chat.newest(), "Made hotbutton Rest.");
        // Without a profile nothing is written or carried.
        let mut unprofiled = State::default();
        let mut carry = hotbar::carry::Carry::default();
        let Request::HotButton(asked) = Request::parse("/hotbutton Rest /sit").unwrap().unwrap()
        else {
            panic!("expected /hotbutton");
        };
        hot_button(
            &mut unprofiled,
            asked,
            now,
            &messages,
            &mut chat,
            Some(&mut carry),
        );
        assert_eq!(carry.hotkey(), None);
        assert_eq!(chat.newest(), "Socials need an active character profile");
    }

    #[test]
    fn reset_cancel_and_immediate_refusal_end_the_sequence() {
        let (mut state, id) = with_social("/social set Test | /sit | /say next");
        let now = Instant::now();
        state.start(id, 1, now, None).unwrap();
        let error = state
            .tick(Some(1), now, |_| Err("Unavailable".into()))
            .unwrap();
        assert_eq!(error, "Social stopped at line 1. Unavailable");
        state.tick(Some(1), now, |_| panic!("refused run resumed"));
        state.start(id, 1, now, None).unwrap();
        state.tick(Some(2), now, |_| panic!("stale run submitted"));
        assert!(state.run.is_none());
        state.start(id, 1, now, None).unwrap();
        state.reset();
        state.tick(Some(1), now, |_| panic!("reset run resumed"));
        state.start(id, 1, now, None).unwrap();
        assert!(state.cancel("cancelled"));
        state.tick(Some(1), now, |_| panic!("cancelled run resumed"));
    }
}

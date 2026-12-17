//! The one way the client's commands leave for the session. The outbox
//! stamps a command with the admission it belongs to and the time it was
//! made, refuses what the session cannot take (no session, something the
//! server does not offer, a full or closed queue) with one reason. By default
//! refusals go to chat. A caller with its own status can take the refusal and
//! report it there. Windows grey out
//! what the session does not offer from the same answer, the world's
//! capability report.
mod book;
mod cursor_drop;
pub(crate) use cursor_drop::{DropPublication, DropReceipt};

pub(crate) use self::book::{BOOK_TIMEOUT, BookEditReceipt};
use self::book::{BookQueue, Expected};
use crate::theme;
use bevy::prelude::*;
use eq_client_core::CastCommand;
use eq_client_core::PostureCommand;
use eq_client_core::buffs::BuffCommand;
use eq_client_core::chat::ChatCommand;
use eq_client_core::inventory::InventoryCommand;
use eq_client_core::locks::lock;
use eq_client_core::movement::MotionCommand;
use eq_client_core::settings::SettingCommand;
use eq_client_core::{Capability, ClientCommand, WorldEvent, chat::Tongue, world::ClientWorld};
use eq_client_core::{SpellbookCommand, StepCommand, stamp::Stamped};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{SyncSender, TrySendError},
    },
    time::Instant,
};

/// What a command must carry: the admission it was made in, and when. A
/// feature's command group goes out under it whole (`stamp.on(command)`).
pub(crate) use eq_client_core::stamp::Stamp;

/// Why a command did not leave, and what the code that sends sees of the
/// outbox.
pub(crate) use eq_client_core::outbox::{Refusal, Sender};

/// The line a window shows for a failed action of its own. A refusal from the
/// outbox is already said in the chat, so the window shows nothing for it.
pub(crate) fn window_line(error: &anyhow::Error) -> String {
    if error.downcast_ref::<Refusal>().is_some() {
        String::new()
    } else {
        error.to_string()
    }
}

/// The reason a control is greyed out, and the line a refused key shows.
pub(crate) use eq_client_core::outbox::UNAVAILABLE;

/// The reason a skin's control this client does not have yet is greyed out,
/// in the client's own words.
pub(crate) const MISSING: &str = "Not in this client yet";

/// The session's command queue, and the refusals not yet shown.
///
/// Its state sits behind locks and atomics, so that one outbox can be shared
/// with the facades a script's dispatch or a deferred request sends through
/// ([`Outbox::for_script`], [`Outbox::for_request`]), and so that a send
/// answers at once. Bevy cannot see a write made that way. So a system that
/// holds the outbox takes it as `ResMut`, whether or not it sends: Bevy then
/// treats each as a writer and never runs two at once, whatever order the
/// schedule leaves open. A test keeps the rule
/// (`every_system_takes_the_outbox_as_a_writer`).
#[derive(Resource)]
pub(crate) struct Outbox {
    queue: Option<SyncSender<ClientCommand>>,
    spell_ready: Arc<AtomicBool>,
    refused: Arc<Mutex<Vec<Refusal>>>,
    book: Arc<Mutex<BookQueue>>,
    cursor_drop: Arc<Mutex<cursor_drop::Pending>>,
    /// Present only on a short-lived facade passed by an identified script
    /// dispatch. The shared outbox never stores a script's context.
    chat_admission: Option<u64>,
    /// An explicit deferred action keeps its original admission and time.
    origin: Option<Stamp>,
    /// The language the active chat window speaks, by the servers' number
    /// (read R49-4 (b): the builder takes the last window's choice), kept
    /// by [`crate::languages::speak`].
    language: Arc<AtomicU8>,
    /// Whether this facade sent chat, which the session paces (6.523): a
    /// script step's typed line may send it, and a later refusal is then
    /// the step's.
    sent_chat: Arc<AtomicBool>,
    posture: Arc<Mutex<Option<crate::posture::Context>>>,
    /// A queued local seat ends autorun before the worker's posture answer.
    /// This changes input intent only, never the observed posture.
    seat_requested: Arc<Mutex<Option<u64>>>,
    #[cfg(test)]
    test_now: Option<Instant>,
}

/// Whether a command goes as chat, which the session paces (6.523). An emote
/// or a roll is its own request, outside the pace.
pub(crate) const fn is_chat(command: &ClientCommand) -> bool {
    matches!(
        command,
        ClientCommand::SendChat(_)
            | ClientCommand::Chat(Stamped {
                command: ChatCommand::InAdmission { .. },
                ..
            })
    )
}

#[derive(Clone, Copy)]
enum Dispatch {
    Ordinary,
    SpellSet,
    AfterSongStop,
}

/// A click that only stops a song has no cast wait. A melody can have
/// already sent its stop, even before the worker clears the old song.
fn cast_producer(
    world: &ClientWorld,
    dispatch: Dispatch,
    command: &ClientCommand,
) -> Option<(u64, eq_client_core::CastProducerKey)> {
    use eq_client_core::CastProducerKey;
    let key = match command {
        ClientCommand::Casting(Stamped {
            command: CastCommand::Spell { request_id, .. },
            ..
        }) if matches!(dispatch, Dispatch::AfterSongStop) || !world.casting().gem_stops_song() => {
            CastProducerKey::Gem {
                request_id: *request_id,
            }
        }
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Use(request),
            ..
        }) => CastProducerKey::ItemUse {
            request_id: request.request_id,
        },
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::UseBelt(request),
            ..
        }) => CastProducerKey::BeltUse {
            request_id: request.request_id,
        },
        ClientCommand::Casting(Stamped {
            command: CastCommand::Discipline { request_id, .. },
            ..
        }) if world.discipline_cast_wait() => CastProducerKey::Discipline {
            request_id: *request_id,
        },
        ClientCommand::Casting(Stamped {
            command: CastCommand::KnightAbility { request_id, .. },
            ..
        }) => CastProducerKey::KnightAbility {
            request_id: *request_id,
        },
        _ => return None,
    };
    Some((command.session_id()?, key))
}

fn interrupts_apply(command: &ClientCommand) -> bool {
    if let ClientCommand::Step(Stamped {
        command: StepCommand::Ground { state, .. },
        ..
    }) = command
    {
        return state.forward() || state.velocity().iter().any(|value| *value != 0.);
    }
    matches!(
        command,
        ClientCommand::Step(Stamped {
            command: StepCommand::Move(_) | StepCommand::Swim { .. },
            ..
        }) | ClientCommand::Posture(Stamped {
            command: PostureCommand::Jump { .. } | PostureCommand::Set { .. },
            ..
        }) | ClientCommand::Casting(Stamped {
            command: CastCommand::Spell { .. }
                | CastCommand::KnightAbility { .. }
                | CastCommand::Discipline { .. },
            ..
        }) | ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Use(_),
            ..
        }) | ClientCommand::Leave(_)
    )
}

/// Only Titanium's local sit/autorun transition is established by read R19.
/// A refused, redundant or non-player request must not change this input latch.
fn requested_seat(world: &ClientWorld, command: &ClientCommand) -> Option<u64> {
    use eq_client_core::{Posture, PostureState};
    if !crate::generations::dialect(world.generation()).latches_seat {
        return None;
    }
    let ClientCommand::Posture(Stamped {
        stamp,
        command:
            PostureCommand::Set {
                spawn_id,
                posture: Posture::Sitting,
            },
    }) = command
    else {
        return None;
    };
    (Some(stamp.session_id) == world.session_id()
        && world
            .player()
            .is_some_and(|player| player.spawn_id == *spawn_id)
        && world.posture(*spawn_id) != Some(PostureState::Sitting))
    .then_some(stamp.session_id)
}

impl Outbox {
    #[cfg(test)]
    pub(crate) fn set_test_time(&mut self, now: Instant) {
        self.test_now = Some(now);
    }

    #[cfg_attr(
        not(test),
        allow(clippy::unused_self, reason = "the injected test clock is per outbox")
    )]
    fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(now) = self.test_now {
            return now;
        }
        Instant::now()
    }

    pub(crate) fn new(queue: Option<SyncSender<ClientCommand>>) -> Self {
        Self {
            queue,
            spell_ready: Arc::new(AtomicBool::new(true)),
            refused: Arc::new(Mutex::new(Vec::new())),
            book: Arc::default(),
            cursor_drop: Arc::default(),
            chat_admission: None,
            origin: None,
            language: Arc::default(),
            sent_chat: Arc::default(),
            posture: Arc::default(),
            seat_requested: Arc::default(),
            #[cfg(test)]
            test_now: None,
        }
    }

    /// One synchronous script dispatch, sharing ordinary queue/book feedback
    /// while binding any legacy chat it emits to its originating admission.
    pub(crate) fn for_script(&self, chat_admission: Option<u64>) -> Self {
        Self {
            queue: self.queue.clone(),
            spell_ready: self.spell_ready.clone(),
            refused: self.refused.clone(),
            book: self.book.clone(),
            cursor_drop: self.cursor_drop.clone(),
            chat_admission,
            origin: self.origin,
            language: self.language.clone(),
            sent_chat: Arc::default(),
            posture: self.posture.clone(),
            seat_requested: self.seat_requested.clone(),
            #[cfg(test)]
            test_now: self.test_now,
        }
    }

    /// Whether this outbox has sent chat (see [`is_chat`]).
    pub(crate) fn sent_chat(&self) -> bool {
        self.sent_chat.load(Ordering::Relaxed)
    }

    pub(crate) fn script_world(&self, world: &ClientWorld) -> Option<crate::script::ExpectedWorld> {
        Some(crate::script::ExpectedWorld {
            admission_id: self.chat_admission?,
            zone: world.zone().to_owned(),
        })
    }

    /// The ordinary request path, bound to an already captured user action.
    pub(crate) fn for_request(&self, stamp: Stamp) -> Self {
        let mut facade = self.for_script(Some(stamp.session_id));
        facade.origin = Some(stamp);
        facade
    }

    /// Speaks every line in this language from now on.
    pub(crate) fn set_language(&self, language: u8) {
        self.language.store(language, Ordering::Relaxed);
    }

    /// The tongue a line goes out in (read R49-4 (b)): the active window's
    /// language where the profile gives skill in it, worded as the program
    /// words it ([`Tongue::spoken`]), else the common tongue.
    pub(crate) fn tongue(&self, world: &ClientWorld) -> Tongue {
        let language = self.language.load(Ordering::Relaxed);
        world
            .player()
            .and_then(|player| {
                Tongue::spoken(
                    player,
                    language,
                    eq_client_core::chat::Speaker {
                        game_master: crate::languages::game_master(player),
                        log_server_word_zero: world
                            .language_zero_selector()
                            .is_some_and(|selector| selector.0 != 0),
                    },
                )
            })
            .unwrap_or(Tongue::COMMON)
    }

    pub(crate) fn set_spell_ready(&self, ready: bool) {
        self.spell_ready.store(ready, Ordering::Relaxed);
    }

    /// Sends to another session's queue from now on, or to none.
    pub(crate) fn connect(&mut self, queue: Option<SyncSender<ClientCommand>>) {
        self.queue = queue;
        self.book = Arc::default();
        self.seat_requested = Arc::default();
        self.set_posture_context(None);
    }

    /// Consume only the current admission's accepted seat request. The native
    /// posture setter clears autorun immediately (Titanium 0x4835be); waiting
    /// for its worker answer can queue another autorun move after the sit.
    pub(super) fn take_seat_request(&self, world: &ClientWorld) -> bool {
        lock(&self.seat_requested)
            .take()
            .is_some_and(|session| Some(session) == world.session_id())
    }

    pub(super) fn set_posture_context(&self, context: Option<crate::posture::Context>) {
        *lock(&self.posture) = context;
    }

    pub(super) fn posture_allowed(
        &self,
        world: &ClientWorld,
        posture: eq_client_core::Posture,
    ) -> bool {
        // The lock is let go before the context is asked.
        let context = lock(&self.posture).clone();
        context.is_none_or(|context| context.allows(world, posture))
    }

    /// Claims the book between set steps only after any manual edit settles.
    pub(crate) fn begin_spell_set(&self, world: &ClientWorld, now: Instant) -> Result<(), Refusal> {
        let mut book = lock(&self.book);
        book.can_edit(world.session_id(), false, now)?;
        if crate::spellbook::action_pending(world) {
            return Err(Refusal::BookPending);
        }
        book.applying = true;
        book.interrupted = false;
        Ok(())
    }

    /// Feed ordered results before input can hand the spellbook to Apply.
    pub(crate) fn book_news(&self, event: &WorldEvent, session: Option<u64>) {
        if matches!(event, WorldEvent::BookAction(_) | WorldEvent::Spell(_)) {
            lock(&self.book).observe(event, session);
        }
    }

    /// A fresh admission supplies a new authoritative book and gem layout.
    pub(crate) fn reset_book(&self) {
        lock(&self.book).reset();
    }

    /// An interrupted link can resume with the same worker and book request.
    pub(crate) fn interrupt_book(&self, session: Option<u64>) {
        let newly_unconfirmed = lock(&self.book).interrupt(session);
        if newly_unconfirmed {
            self.refused(Refusal::BookUnconfirmed);
        }
    }

    pub(crate) fn applying_spell_set(&self) -> bool {
        lock(&self.book).applying
    }

    pub(crate) fn spell_set_interrupted(&self) -> bool {
        let book = lock(&self.book);
        !book.applying || book.interrupted
    }

    pub(crate) fn end_spell_set(&self) {
        lock(&self.book).applying = false;
    }

    /// The stamp for a command made now in the current admission.
    ///
    /// # Errors
    /// Refuses, and shows why, when there is no session or admission.
    pub(crate) fn stamp(&self, world: &ClientWorld) -> Result<Stamp, Refusal> {
        self.try_stamp(world)
            .inspect_err(|refusal| self.refused(*refusal))
    }

    fn try_stamp(&self, world: &ClientWorld) -> Result<Stamp, Refusal> {
        self.queue.as_ref().ok_or(Refusal::Offline)?;
        let session_id = world.session_id().ok_or(Refusal::NotAdmitted)?;
        if let Some(origin) = self.origin {
            return (origin.session_id == session_id)
                .then_some(origin)
                .ok_or(Refusal::Away);
        }
        Ok(Stamp {
            session_id,
            created: self.now(),
        })
    }

    /// The stamp a command made now would carry, for checking a request
    /// before the player makes it; nothing is refused or shown.
    pub(crate) fn peek(&self, world: &ClientWorld) -> Option<Stamp> {
        self.queue.as_ref()?;
        world.in_world().then_some(())?;
        self.try_stamp(world).ok()
    }

    /// Sends a command, or refuses it with one reason, which the chat says
    /// ([`show`]).
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub(crate) fn send(&self, world: &ClientWorld, command: ClientCommand) -> Result<(), Refusal> {
        self.try_send(world, command, Dispatch::Ordinary, None)
            .inspect_err(|refusal| self.refused(*refusal))
    }

    /// Stamps and sends the active set's single step through the same checks
    /// as a click. The set owns the refusal feedback, so nothing is shown here.
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub(crate) fn spell_set_step(
        &self,
        world: &ClientWorld,
        command: impl FnOnce(Stamp) -> ClientCommand,
    ) -> Result<BookEditReceipt, Refusal> {
        let stamp = self.try_stamp(world)?;
        self.try_book_edit(world, command(stamp), Dispatch::SpellSet)
    }

    /// Stamps a manual book edit and gives its caller its progress and result.
    pub(crate) fn post_book_edit(
        &self,
        world: &ClientWorld,
        command: impl FnOnce(Stamp) -> ClientCommand,
    ) -> Result<BookEditReceipt, Refusal> {
        let stamp = self.stamp(world)?;
        self.send_book_edit(world, command(stamp))
    }

    /// Sends a prepared manual book edit and gives its caller its progress and result.
    pub(crate) fn send_book_edit(
        &self,
        world: &ClientWorld,
        command: ClientCommand,
    ) -> Result<BookEditReceipt, Refusal> {
        self.try_book_edit(world, command, Dispatch::Ordinary)
            .inspect_err(|refusal| self.refused(*refusal))
    }

    fn try_book_edit(
        &self,
        world: &ClientWorld,
        command: ClientCommand,
        dispatch: Dispatch,
    ) -> Result<BookEditReceipt, Refusal> {
        debug_assert!(Expected::from_command(&command).is_some());
        let receipt = BookEditReceipt::new(command.session_id().ok_or(Refusal::NotAdmitted)?);
        self.try_send(world, command, dispatch, Some(&receipt))?;
        Ok(receipt)
    }

    fn try_send(
        &self,
        world: &ClientWorld,
        command: ClientCommand,
        dispatch: Dispatch,
        receipt: Option<&BookEditReceipt>,
    ) -> Result<(), Refusal> {
        // A typed line goes out in the active window's tongue, bound to the
        // admission it was typed in (a script's, or the one current).
        let tongue = self.tongue(world);
        let command = match (command, self.chat_admission.or(world.session_id())) {
            (ClientCommand::SendChat(message), Some(session_id))
                if self.chat_admission.is_some() || tongue != Tongue::COMMON =>
            {
                ClientCommand::Chat(
                    Stamp::now(session_id).on(ChatCommand::InAdmission { message, tongue }),
                )
            }
            (command, _) => command,
        };
        let producer = cast_producer(world, dispatch, &command);
        let edit = Expected::from_command(&command);
        let seat = requested_seat(world, &command);
        let interrupt = interrupts_apply(&command);
        let chat = is_chat(&command);
        self.check(world, &command).and_then(|queue| {
            // Both read programs silently keep a ducked player ducked when
            // the manual transition lacks room: no packet and no chat line.
            // Every source, including script facades, goes through here.
            if let ClientCommand::Posture(Stamped {
                command: PostureCommand::Set { posture, .. },
                ..
            }) = &command
                && !self.posture_allowed(world, *posture)
            {
                return Ok(());
            }
            let mut book = (edit.is_some() || interrupt).then(|| lock(&self.book));
            let edit = edit.map(|expected| (expected, command.session_id(), Instant::now()));
            if let (Some((_, session, now)), Some(book)) = (edit, book.as_mut()) {
                if session != world.session_id() {
                    return Err(Refusal::Away);
                }
                book.can_edit(session, matches!(dispatch, Dispatch::SpellSet), now)?;
            }
            queue.try_send(command).map_err(|error| match error {
                TrySendError::Full(_) => Refusal::Busy,
                TrySendError::Disconnected(_) => Refusal::Ended,
            })?;
            if let Some((session_id, key)) = producer {
                world.queued_cast_producer(session_id, key);
            }
            if let Some(session) = seat {
                *lock(&self.seat_requested) = Some(session);
            }
            if chat {
                self.sent_chat.store(true, Ordering::Relaxed);
            }
            if let Some(book) = book.as_mut() {
                if let Some((expected, session, now)) = edit {
                    book.sent(expected, session, now, receipt.cloned());
                }
                book.interrupted |= book.applying && interrupt;
            }
            Ok(())
        })
    }

    /// Sends a command the player did not ask for, such as a setting the
    /// session must know. A refusal is not shown; the caller tries again.
    pub(crate) fn tell(&self, world: &ClientWorld, command: ClientCommand) -> bool {
        (self as &dyn Sender).tell(world, command)
    }

    /// Send through the ordinary queue, carrying the melody's stop ordering.
    pub(crate) fn post_gem(
        &self,
        world: &ClientWorld,
        after_stop: bool,
        command: CastCommand,
    ) -> Result<(), Refusal> {
        let command = ClientCommand::Casting(self.stamp(world)?.on(command));
        let dispatch = if after_stop {
            Dispatch::AfterSongStop
        } else {
            Dispatch::Ordinary
        };
        self.try_send(world, command, dispatch, None)
            .inspect_err(|refusal| self.refused(*refusal))
    }

    /// Stamps a command made now and sends it.
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub(crate) fn post(
        &self,
        world: &ClientWorld,
        command: impl FnOnce(Stamp) -> ClientCommand,
    ) -> Result<(), Refusal> {
        (self as &dyn Sender).post(world, command)
    }

    /// Stamps and sends a command when the caller owns refusal feedback.
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub(super) fn try_post(
        &self,
        world: &ClientWorld,
        command: impl FnOnce(Stamp) -> ClientCommand,
    ) -> Result<(), Refusal> {
        (self as &dyn Sender).try_post(world, command)
    }

    /// Checks current admission and capability without reserving queue capacity.
    pub(super) fn check_command(
        &self,
        world: &ClientWorld,
        command: &ClientCommand,
    ) -> Result<(), Refusal> {
        // Availability is not a reservation of channel capacity. Publication
        // still uses try_send and its normal rollback on queue refusal.
        self.check(world, command).map(|_| ())
    }

    /// The queue, if the session can take this command now.
    fn check(
        &self,
        world: &ClientWorld,
        command: &ClientCommand,
    ) -> Result<&SyncSender<ClientCommand>, Refusal> {
        let queue = self.queue.as_ref().ok_or(Refusal::Offline)?;
        if let ClientCommand::Chat(Stamped {
            stamp: Stamp { session_id, .. },
            command: ChatCommand::InAdmission { .. },
        }) = command
            && Some(*session_id) != world.session_id()
        {
            return Err(Refusal::Away);
        }
        // The world server's commands need no zone; every other one needs a
        // player in the world and what the admission offers.
        if let Some(capability) = command.capability() {
            if world.session_id().is_none() {
                return Err(Refusal::NotAdmitted);
            }
            let preference = matches!(
                command,
                ClientCommand::Motion(Stamped {
                    command: MotionCommand::Options { .. },
                    ..
                }) | ClientCommand::Spellbook(Stamped {
                    command: SpellbookCommand::SetOptions { .. },
                    ..
                }) | ClientCommand::Casting(Stamped {
                    command: CastCommand::SetOptions { .. },
                    ..
                }) | ClientCommand::Setting(Stamped {
                    command: SettingCommand::ListPolls { .. },
                    ..
                })
            );
            if preference && command.session_id() != world.session_id() {
                return Err(Refusal::Away);
            }
            if world.is_dead() && !preference {
                return Err(Refusal::Dead);
            }
            if world.is_unconscious()
                && matches!(
                    command,
                    ClientCommand::Step(Stamped {
                        command: StepCommand::Move(_)
                            | StepCommand::Ground { .. }
                            | StepCommand::Turn { .. },
                        ..
                    }) | ClientCommand::Posture(_)
                )
            {
                return Err(Refusal::Unconscious);
            }
            if !(world.in_world() || preference && world.connected()) {
                return Err(Refusal::Away);
            }
            if !world.can(capability) {
                return Err(Refusal::Unavailable(capability));
            }
            if matches!(
                command,
                ClientCommand::Casting(Stamped {
                    command: CastCommand::Spell { .. },
                    ..
                }) | ClientCommand::Inventory(Stamped {
                    command: InventoryCommand::Use(_),
                    ..
                }) | ClientCommand::Buff(Stamped {
                    command: BuffCommand::Cancel(_),
                    ..
                })
            ) && !self.spell_ready.load(Ordering::Relaxed)
            {
                return Err(Refusal::SpellData);
            }
        }
        if cursor_drop::consumes_cursor(command)
            && lock(&self.cursor_drop).in_admission(world.session_id())
        {
            return Err(Refusal::CursorDropPending);
        }
        Ok(queue)
    }

    /// Queues a refusal for the normal chat feedback.
    pub(super) fn refused(&self, refusal: Refusal) {
        debug!(?refusal, "Command refused");
        lock(&self.refused).push(refusal);
    }

    /// The refusals since the last frame.
    pub(crate) fn take_refused(&self) -> Vec<Refusal> {
        std::mem::take(&mut *lock(&self.refused))
    }
}

impl Sender for Outbox {
    fn peek(&self, world: &ClientWorld) -> Option<Stamp> {
        Self::peek(self, world)
    }

    fn stamp_now(&self, world: &ClientWorld) -> Result<Stamp, Refusal> {
        self.try_stamp(world)
    }

    fn deliver(&self, world: &ClientWorld, command: ClientCommand) -> Result<(), Refusal> {
        self.try_send(world, command, Dispatch::Ordinary, None)
    }

    fn refused(&self, refusal: Refusal) {
        Self::refused(self, refusal);
    }

    fn check_command(&self, world: &ClientWorld, command: &ClientCommand) -> Result<(), Refusal> {
        Self::check_command(self, world, command)
    }

    fn posture_allowed(&self, world: &ClientWorld, posture: eq_client_core::Posture) -> bool {
        Self::posture_allowed(self, world, posture)
    }
}

/// Says this frame's last refusal queued for chat.
pub(crate) fn show(outbox: ResMut<Outbox>, mut chat: ResMut<super::chat::ChatState>) {
    if let Some(refusal) = outbox.take_refused().pop() {
        chat.refuse(refusal.text());
    }
}

/// What a control needs of the session: greyed out under a veil, with the
/// reason on hover, while the session does not offer it. One veil serves
/// every control, whatever it needs.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Needs {
    /// Something the session lets the player do, such as casting.
    Capability(Capability),
    /// A supported and reported corpse auto-consent value.
    AutoConsent(eq_client_core::corpses::ConsentAudience),
    /// Automatic looting requires item results, not receipt-only echoes.
    AutomaticLoot,
    /// A Titanium session offering interactive AA rank training.
    InteractiveAa,
    /// Native raid editing is restricted to the current raid leader.
    RaidLeader,
    /// Early-looter controls also require the explicit selected-looters mode.
    RaidLooter,
    /// Received raid-wide Find PC rank and expansion.
    RaidFind,
    /// Received leadership and roster permit a specific role.
    RaidDelegate(eq_client_core::raid::delegation::Role),
    /// An installed selector button whose window is gated by the client.
    Selector(crate::windows::selector::Gate),
    /// The local air simulation belongs to Titanium.
    TitaniumBreath,
    /// An ability, which the server type must also list.
    Ability(eq_client_core::abilities::Ability),
    /// The admitted player has this knight class action.
    KnightAbility(eq_client_core::knights::KnightAbility),
    /// The admitted player knows this discipline, by its spell.
    Discipline(u32),
    /// Nothing of the session, as an empty action bar slot needs: never
    /// veiled.
    Nothing,
    /// What this client does not have yet, as a skin's button for a window
    /// it lacks: never offered, and drawn in the skin's own disabled look
    /// rather than under a veil.
    Missing,
}

impl Needs {
    /// What an Options window checkbox needs of the session, if anything.
    pub(crate) fn of(toggle: eq_client_core::options::Toggle) -> Option<Self> {
        use eq_client_core::{options::Toggle, qol::Fix};
        match toggle {
            Toggle::Qol(Fix::AutoLoot) => Some(Self::AutomaticLoot),
            Toggle::FastAaPurchase => Some(Self::InteractiveAa),
            Toggle::Qol(Fix::GillsForDays) => Some(Self::TitaniumBreath),
            _ => toggle.needs().map(Self::Capability),
        }
    }

    /// Whether the session offers what the control needs.
    pub(crate) fn offered(self, world: &ClientWorld) -> bool {
        match self {
            Self::Capability(capability) => offered(world, capability),
            Self::AutoConsent(audience) => {
                offered(world, Capability::CorpseAutoConsent)
                    && world.corpse_auto_consent(audience).is_some()
            }
            Self::InteractiveAa => crate::purchases::aa_available(world),
            Self::RaidLeader => offered(world, Capability::Raiding) && world.leads_raid(),
            Self::RaidDelegate(role) => {
                offered(world, Capability::Raiding) && world.can_delegate_raid_role(role)
            }
            Self::RaidFind => crate::raid::find_pc::eligible(world),
            Self::RaidLooter => {
                Self::RaidLeader.offered(world)
                    && world.raid().is_some_and(|r| {
                        r.requested_loot_type
                            .map(eq_client_core::raid::LootType::value)
                            .or(r.loot_type)
                            == Some(3)
                    })
            }
            Self::Selector(gate) => gate.offered(world),
            Self::AutomaticLoot => {
                offered(world, Capability::Looting) && world.loot_continuation().automatic()
            }
            Self::Ability(ability) => {
                offered(world, Capability::Abilities) && world.ability_offered(ability)
            }
            Self::KnightAbility(ability) => {
                offered(world, Capability::KnightAbilities)
                    && super::abilities::knight(world) == Some(ability)
            }
            Self::Discipline(spell) => {
                offered(world, Capability::UsingDisciplines)
                    && super::disciplines::knows(world, spell)
            }
            Self::TitaniumBreath => {
                crate::generations::dialect(world.generation()).breath_departure
                    && offered(world, Capability::GameplayDepartures)
            }
            Self::Nothing => true,
            Self::Missing => false,
        }
    }

    /// Why the control is greyed out while it is not offered: shown on hover.
    pub(crate) fn reason(self) -> String {
        match self {
            Self::Missing => MISSING.to_owned(),
            Self::AutomaticLoot => {
                "Automatic looting needs supported item results on this session.".to_owned()
            }
            Self::TitaniumBreath => "Local breath simulation uses the Titanium client.".to_owned(),
            Self::AutoConsent(_) => {
                "This session has not reported a supported corpse auto-consent preference."
                    .to_owned()
            }
            Self::Capability(_)
            | Self::Selector(_)
            | Self::InteractiveAa
            | Self::RaidLeader
            | Self::RaidLooter
            | Self::RaidFind
            | Self::RaidDelegate(_)
            | Self::Ability(_)
            | Self::KnightAbility(_)
            | Self::Discipline(_)
            | Self::Nothing => UNAVAILABLE.to_owned(),
        }
    }
}

/// The veil over a control the session does not offer.
#[derive(Component)]
pub(crate) struct Veil;

/// Puts a veil over each new control that needs something, shown only while
/// the session does not offer it. A control the client does not have yet
/// is already drawn disabled, so it gets none.
pub(crate) fn veil(mut commands: Commands, added: Query<(Entity, &Needs), Added<Needs>>) {
    for (control, needs) in &added {
        if *needs == Needs::Missing {
            continue;
        }
        commands.entity(control).with_child((
            Veil,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: percent(100),
                height: percent(100),
                display: Display::None,
                ..default()
            },
            BackgroundColor(theme::VEIL),
            // Above the control's own icons and labels.
            ZIndex(10),
            bevy::ui::FocusPolicy::Pass,
        ));
    }
}

/// Shows each control's veil while the session does not offer what it needs
/// ([`eq_client_core::qol::Fix::GreyedControls`]). Offline, the preview
/// offers everything.
pub(crate) fn grey_out(
    (online, options): (
        Res<super::online::OnlineState>,
        Res<super::options::OptionsState>,
    ),
    controls: Query<(&Needs, &Children)>,
    mut veils: Query<&mut Node, With<Veil>>,
) {
    let greys = greys(&options);
    for (needs, children) in &controls {
        let display = if !greys || needs.offered(online.world()) {
            Display::None
        } else {
            Display::Flex
        };
        for child in children {
            if let Ok(mut node) = veils.get_mut(*child)
                && node.display != display
            {
                node.display = display;
            }
        }
    }
}

/// Whether a control for what the session does not offer is greyed out,
/// with the reason on hover.
pub(crate) const fn greys(options: &super::options::OptionsState) -> bool {
    options
        .options
        .qol
        .on(eq_client_core::qol::Fix::GreyedControls)
}

/// Whether the session lets the player do this; before any admission the
/// question does not arise, so nothing is greyed out.
pub(crate) fn offered(world: &ClientWorld, capability: Capability) -> bool {
    world.session_id().is_none() || world.can(capability)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod hud_tests {
    use super::*;

    #[test]
    fn hud_gems_grey_out_without_casting() {
        let mut app = crate::testing::app();
        app.add_systems(Startup, |mut commands: Commands| {
            crate::hud::spawn(&mut commands);
        })
        .add_systems(Update, (veil, grey_out).chain());
        let mut world = ClientWorld::default();
        for update in [
            eq_client_core::WorldUpdate::Game(eq_client_core::WorldEvent::Entered {
                capabilities: vec![Capability::Talking],
                choices: Vec::new(),
                session_id: 4,
                zone: "qeytoqrg".into(),
                player: Box::new(crate::preview::player(
                    eq_client_core::WorldPosition::default(),
                    [None; 8],
                )),
                far_clip: None,
                spell_landing_flag: None,
                zone_id: 0,
            }),
            eq_client_core::WorldUpdate::Connection(eq_client_core::world::Link::Connected),
        ] {
            world.apply(&update, Instant::now(), &eq_client_core::world::NoSpells);
        }
        crate::online::testing::set_world(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            world,
        );
        app.update();
        app.update();
        let mut gems = app
            .world_mut()
            .query_filtered::<&Children, With<crate::hud::SpellGem>>();
        let children: Vec<Vec<Entity>> = gems
            .iter(app.world())
            .map(|children| children.to_vec())
            .collect();
        assert_eq!(children.len(), 8);
        for children in children {
            let veils: Vec<_> = children
                .iter()
                .filter_map(|child| {
                    app.world()
                        .get::<Veil>(*child)
                        .map(|_| app.world().get::<Node>(*child).unwrap().display)
                })
                .collect();
            assert_eq!(veils, [Display::Flex]);
        }
    }
}

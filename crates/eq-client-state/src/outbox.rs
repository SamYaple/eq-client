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
pub use cursor_drop::{DropPublication, DropReceipt};

pub use self::book::{BOOK_TIMEOUT, BookEditReceipt};
use self::book::{BookQueue, Expected};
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
pub use eq_client_core::stamp::Stamp;

/// Why a command did not leave, and what the code that sends sees of the
/// outbox.
pub use eq_client_core::outbox::{Refusal, Sender};

/// The line a window shows for a failed action of its own. A refusal from the
/// outbox is already said in the chat, so the window shows nothing for it.
pub fn window_line(error: &anyhow::Error) -> String {
    if error.downcast_ref::<Refusal>().is_some() {
        String::new()
    } else {
        error.to_string()
    }
}

/// The reason a control is greyed out, and the line a refused key shows.
pub use eq_client_core::outbox::UNAVAILABLE;

/// The reason a skin's control this client does not have yet is greyed out,
/// in the client's own words.
pub const MISSING: &str = "Not in this client yet";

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
pub struct Outbox {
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
    posture: Arc<Mutex<Option<Arc<dyn PostureCheck>>>>,
    /// A queued local seat ends autorun before the worker's posture answer.
    /// This changes input intent only, never the observed posture.
    seat_requested: Arc<Mutex<Option<u64>>>,
    #[cfg(any(test, feature = "testing"))]
    test_now: Option<Instant>,
}

/// A check of a posture change against the scene, which the renderer makes
/// from the player's body and the zone's collision and hands the outbox.
pub trait PostureCheck: Send + Sync {
    /// Whether the player may take `posture` in `world` now.
    fn allows(&self, world: &ClientWorld, posture: eq_client_core::Posture) -> bool;
}

/// Whether the player speaks as a game master.
pub fn game_master(player: &eq_client_core::PlayerState) -> bool {
    player.appearance.titanium_gm.is_some_and(|flag| flag != 0) || player.listing.game_master
}

/// Whether a command goes as chat, which the session paces (6.523). An emote
/// or a roll is its own request, outside the pace.
pub const fn is_chat(command: &ClientCommand) -> bool {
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
}

/// Only the session knows whether a gem press will cast or stop a song.
/// In either case keep its key until the worker reports the disposition.
fn cast_producer(
    world: &ClientWorld,
    command: &ClientCommand,
) -> Option<(u64, eq_client_core::CastProducerKey)> {
    use eq_client_core::CastProducerKey;
    let key = match command {
        ClientCommand::Casting(Stamped {
            command: CastCommand::Spell { request_id, .. },
            ..
        }) => CastProducerKey::Gem {
            request_id: *request_id,
        },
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
    #[cfg(any(test, feature = "testing"))]
    /// Makes every stamp from now on carry `now`, for tests.
    pub fn set_test_time(&mut self, now: Instant) {
        self.test_now = Some(now);
    }

    #[cfg_attr(
        not(test),
        allow(clippy::unused_self, reason = "the injected test clock is per outbox")
    )]
    fn now(&self) -> Instant {
        #[cfg(any(test, feature = "testing"))]
        if let Some(now) = self.test_now {
            return now;
        }
        Instant::now()
    }

    /// An outbox sending to `queue`, or to none.
    pub fn new(queue: Option<SyncSender<ClientCommand>>) -> Self {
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
            #[cfg(any(test, feature = "testing"))]
            test_now: None,
        }
    }

    /// One synchronous script dispatch, sharing ordinary queue/book feedback
    /// while binding any legacy chat it emits to its originating admission.
    #[must_use]
    pub fn for_script(&self, chat_admission: Option<u64>) -> Self {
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
            #[cfg(any(test, feature = "testing"))]
            test_now: self.test_now,
        }
    }

    /// Whether this outbox has sent chat (see [`is_chat`]).
    pub fn sent_chat(&self) -> bool {
        self.sent_chat.load(Ordering::Relaxed)
    }

    /// The world a script started now would be for, in this facade's admission.
    pub fn script_world(&self, world: &ClientWorld) -> Option<eq_client_script::ExpectedWorld> {
        Some(eq_client_script::ExpectedWorld {
            admission_id: self.chat_admission?,
            zone: world.zone().to_owned(),
        })
    }

    /// The ordinary request path, bound to an already captured user action.
    #[must_use]
    pub fn for_request(&self, stamp: Stamp) -> Self {
        let mut facade = self.for_script(Some(stamp.session_id));
        facade.origin = Some(stamp);
        facade
    }

    /// Speaks every line in this language from now on.
    pub fn set_language(&self, language: u8) {
        self.language.store(language, Ordering::Relaxed);
    }

    /// The tongue a line goes out in (read R49-4 (b)): the active window's
    /// language where the profile gives skill in it, worded as the program
    /// words it ([`Tongue::spoken`]), else the common tongue.
    pub fn tongue(&self, world: &ClientWorld) -> Tongue {
        let language = self.language.load(Ordering::Relaxed);
        world
            .player()
            .and_then(|player| {
                Tongue::spoken(
                    player,
                    language,
                    eq_client_core::chat::Speaker {
                        game_master: game_master(player),
                        log_server_word_zero: world
                            .language_zero_selector()
                            .is_some_and(|selector| selector.0 != 0),
                    },
                )
            })
            .unwrap_or(Tongue::COMMON)
    }

    /// Whether the client may start a cast now.
    pub fn set_spell_ready(&self, ready: bool) {
        self.spell_ready.store(ready, Ordering::Relaxed);
    }

    /// Sends to another session's queue from now on, or to none.
    pub fn connect(&mut self, queue: Option<SyncSender<ClientCommand>>) {
        self.queue = queue;
        self.book = Arc::default();
        self.seat_requested = Arc::default();
        self.clear_posture_check();
    }

    /// Consume only the current admission's accepted seat request. The native
    /// posture setter clears autorun immediately (Titanium 0x4835be); waiting
    /// for its worker answer can queue another autorun move after the sit.
    pub fn take_seat_request(&self, world: &ClientWorld) -> bool {
        lock(&self.seat_requested)
            .take()
            .is_some_and(|session| Some(session) == world.session_id())
    }

    /// Checks every posture change against `check` from now on.
    pub fn set_posture_check(&self, check: impl PostureCheck + 'static) {
        *lock(&self.posture) = Some(Arc::new(check));
    }

    /// Lets every posture change through unchecked, as before a body and a
    /// zone are in place.
    pub fn clear_posture_check(&self) {
        *lock(&self.posture) = None;
    }

    /// Whether the posture check lets the player take `posture` now; with
    /// no check in place, any posture goes.
    pub fn posture_allowed(&self, world: &ClientWorld, posture: eq_client_core::Posture) -> bool {
        // The lock is let go before the context is asked.
        let context = lock(&self.posture).clone();
        context.is_none_or(|context| context.allows(world, posture))
    }

    /// Claims the book between set steps only after any manual edit settles.
    ///
    /// # Errors
    /// Refuses while a book edit or a cast is pending.
    pub fn begin_spell_set(&self, world: &ClientWorld, now: Instant) -> Result<(), Refusal> {
        let mut book = lock(&self.book);
        book.can_edit(world.session_id(), false, now)?;
        if crate::book_holds::action_pending(world) {
            return Err(Refusal::BookPending);
        }
        book.applying = true;
        book.interrupted = false;
        Ok(())
    }

    /// Feed ordered results before input can hand the spellbook to Apply.
    pub fn book_news(&self, event: &WorldEvent, session: Option<u64>) {
        if matches!(event, WorldEvent::BookAction(_) | WorldEvent::Spell(_)) {
            lock(&self.book).observe(event, session);
        }
    }

    /// A fresh admission supplies a new authoritative book and gem layout.
    pub fn reset_book(&self) {
        lock(&self.book).reset();
    }

    /// An interrupted link can resume with the same worker and book request.
    pub fn interrupt_book(&self, session: Option<u64>) {
        let newly_unconfirmed = lock(&self.book).interrupt(session);
        if newly_unconfirmed {
            self.refused(Refusal::BookUnconfirmed);
        }
    }

    /// Whether a spell set is being memorized.
    pub fn applying_spell_set(&self) -> bool {
        lock(&self.book).applying
    }

    /// Whether the spell set being memorized stopped, or none is.
    pub fn spell_set_interrupted(&self) -> bool {
        let book = lock(&self.book);
        !book.applying || book.interrupted
    }

    /// Ends the spell set being memorized.
    pub fn end_spell_set(&self) {
        lock(&self.book).applying = false;
    }

    /// The stamp for a command made now in the current admission.
    ///
    /// # Errors
    /// Refuses, and shows why, when there is no session or admission.
    pub fn stamp(&self, world: &ClientWorld) -> Result<Stamp, Refusal> {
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
    pub fn peek(&self, world: &ClientWorld) -> Option<Stamp> {
        self.queue.as_ref()?;
        world.in_world().then_some(())?;
        self.try_stamp(world).ok()
    }

    /// Sends a command, or refuses it with one reason, which the chat says
    /// (the renderer's `outbox::show`).
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub fn send(&self, world: &ClientWorld, command: ClientCommand) -> Result<(), Refusal> {
        self.try_send(world, command, Dispatch::Ordinary, None)
            .inspect_err(|refusal| self.refused(*refusal))
    }

    /// Stamps and sends the active set's single step through the same checks
    /// as a click. The set owns the refusal feedback, so nothing is shown here.
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub fn spell_set_step(
        &self,
        world: &ClientWorld,
        command: impl FnOnce(Stamp) -> ClientCommand,
    ) -> Result<BookEditReceipt, Refusal> {
        let stamp = self.try_stamp(world)?;
        self.try_book_edit(world, command(stamp), Dispatch::SpellSet)
    }

    /// Stamps a manual book edit and gives its caller its progress and result.
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub fn post_book_edit(
        &self,
        world: &ClientWorld,
        command: impl FnOnce(Stamp) -> ClientCommand,
    ) -> Result<BookEditReceipt, Refusal> {
        let stamp = self.stamp(world)?;
        self.send_book_edit(world, command(stamp))
    }

    /// Sends a prepared manual book edit and gives its caller its progress and result.
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub fn send_book_edit(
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
        let producer = cast_producer(world, &command);
        let edit = Expected::from_command(&command);
        let seat = requested_seat(world, &command);
        let interrupt = interrupts_apply(&command);
        let chat = is_chat(&command);
        let command_session = command.session_id();
        let intent = crate::event_log::Intent::of(&command);
        let result = self.check(world, &command).and_then(|queue| {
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
        });
        if let Some(intent) = intent {
            intent.log(command_session, result.is_ok());
        }
        result
    }

    /// Sends a command the player did not ask for, such as a setting the
    /// session must know. A refusal is not shown; the caller tries again.
    pub fn tell(&self, world: &ClientWorld, command: ClientCommand) -> bool {
        (self as &dyn Sender).tell(world, command)
    }

    /// Stamps a command made now and sends it.
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub fn post(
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
    pub fn try_post(
        &self,
        world: &ClientWorld,
        command: impl FnOnce(Stamp) -> ClientCommand,
    ) -> Result<(), Refusal> {
        (self as &dyn Sender).try_post(world, command)
    }

    /// Checks current admission and capability without reserving queue capacity.
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub fn check_command(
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
    pub fn refused(&self, refusal: Refusal) {
        debug!(?refusal, "Command refused");
        lock(&self.refused).push(refusal);
    }

    /// The refusals since the last frame.
    pub fn take_refused(&self) -> Vec<Refusal> {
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

/// Whether the session lets the player do this; before any admission the
/// question does not arise, so nothing is greyed out.
pub fn offered(world: &ClientWorld, capability: Capability) -> bool {
    world.session_id().is_none() || world.can(capability)
}

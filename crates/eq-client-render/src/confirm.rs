//! The skin's confirmation dialog, asking one Yes-or-No question at a time:
//! a resurrection the server offers first, then a translocate where the
//! installed client asks about one (`translocate`), then a registered Sacrifice
//! question (`sacrifice`), then another player's
//! challenge to a duel (`duel`), since the server waits for their answers,
//! then a question of the client's own before something
//! that cannot be undone, as Ask Before Deleting Spells asks before a spell
//! leaves the book, or before a bug report goes. Whoever asked acts on the
//! answer.
use crate::{
    online::OnlineState,
    outbox::Outbox,
    windows::{Shown, WindowId},
};
use bevy::prelude::*;
use eq_client_core::confirmations::{ConsentId, ConsentKind};

/// The confirmation dialog's Yes (true) or No (false).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AnswerButton(pub(crate) bool);

/// The confirmation dialog's Ok, shown only for a notice.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OkButton;

/// The confirmation dialog's text, which says what is asked.
#[derive(Component)]
pub(crate) struct QuestionText;

/// A question the client asks of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Question {
    /// Exact list and request token; the deletion owner retains the frozen name.
    DeleteCharacter {
        scope: eq_client_core::deletion::Scope,
        request_id: u64,
    },
    /// A frozen whole cursor item; the inventory controller owns its metadata.
    DestroyItem {
        session_id: u64,
        revision: u64,
        item_id: u32,
    },
    /// The coins on the cursor, in this admission, selected to destroy
    /// ([`crate::inventory::destruction`]).
    DestroyCoins {
        session_id: u64,
        coins: eq_client_core::Coins,
    },
    /// The exact cursor item selected for ground drop.
    DropItem {
        request_id: u64,
        session_id: u64,
        revision: u64,
        item_id: u32,
    },
    /// Whether to delete this spell from this place in the book for good
    /// ([`eq_client_core::qol::Fix::AskBeforeDeletingSpells`]).
    DeleteSpell {
        /// The spell's place in the book.
        slot: usize,
        /// The spell.
        spell: u32,
    },
    /// Whether to join a guild, or take a higher rank in it, as the player
    /// was invited ([`crate::guild::Invitations`] holds the words).
    GuildInvite,
    /// Frozen guild-window target/action owned by its management controller.
    GuildManagement { request_id: u64 },
    /// An exact received offer and the price presented before submission.
    Purchase(crate::purchases::OfferKey),
    /// Whether to send the surname named ([`crate::surname::Pending`] holds
    /// the word).
    Surname,
    /// Whether to loot a NO DROP item from this place on this corpse
    /// ([`crate::trade::no_drop`]).
    LootNoDrop {
        session_id: u64,
        corpse_id: u16,
        place: u16,
        item_id: u32,
        /// Retain the button's destination while the question is open.
        auto: bool,
    },
    /// `/guilddelete`'s question to the guild's leader
    /// ([`crate::guild::Disbanding`] holds when it was asked).
    GuildDisband,
    /// The bug report window's question before its report goes
    /// ([`crate::report_windows`]): every answer sends.
    BugReport,
}

impl Question {
    /// What the dialog says: the program's words where the installation
    /// has them and a read names them, else the client's own.
    pub(crate) fn text(
        self,
        names: &crate::spellbook::SpellNames,
        online: &OnlineState,
        messages: Option<&crate::hud::messages::Messages>,
        titles: Option<&crate::purchases::Titles>,
    ) -> String {
        match self {
            Self::DeleteCharacter { .. } => online.deletion.prompt().filter(|request| crate::character_delete::question(request) == self).map_or_else(String::new, |request| format!("Delete character {}? This may permanently remove the character. Choose Yes to confirm this exact name, or No to cancel.", request.name())),
            Self::DestroyItem { session_id, revision, item_id } => {
                let inventory = online.world().inventory();
                inventory.items().get(&eq_client_core::inventory::InventorySlot::CURSOR)
                    .filter(|item| online.world().session_id() == Some(session_id)
                        && inventory.revision() == revision && item.details.id == item_id)
                    .map_or_else(String::new, |item| {
                        let fallback = format!("Permanently destroy {}?", item.details.name);
                        messages.map_or_else(|| fallback.clone(), |messages|
                            messages.official(crate::inventory::destruction::ITEM_QUESTION,
                                std::slice::from_ref(&item.details.name), &fallback))
                    })
            }
            Self::DestroyCoins { session_id, coins } => {
                let world = online.world();
                if world.session_id() == Some(session_id)
                    && world.coins_in(eq_client_core::money::CoinPlace::Cursor) == Some(coins)
                {
                    // The program asks with its own string (read R49-11 b).
                    let ours = crate::inventory::destruction::coins_question(coins);
                    messages.map_or_else(|| ours.clone(), |messages| {
                        messages.official(crate::inventory::destruction::COINS_QUESTION, &[], &ours)
                    })
                } else {
                    String::new()
                }
            }
            Self::DropItem { session_id, revision, item_id, .. } => {
                let inventory = online.world().inventory();
                inventory.items().get(&eq_client_core::inventory::InventorySlot::CURSOR)
                    .filter(|item| online.world().session_id() == Some(session_id)
                        && inventory.revision() == revision && item.details.id == item_id)
                    .map_or_else(String::new, |item| {
                        let fallback = format!("Drop {} on the ground?", item.details.name);
                        messages.map_or_else(|| fallback.clone(), |messages|
                            messages.official(0x2361, std::slice::from_ref(&item.details.name), &fallback))
                    })
            }
            Self::DeleteSpell { spell, .. } => {
                format!(
                    "Delete {} from your spell book for good?",
                    names.label(spell)
                )
            }
            // The invitation's and the surname's own words; see [`show`].
            Self::GuildInvite | Self::GuildManagement { .. } | Self::Surname => String::new(),
            Self::LootNoDrop { .. } => crate::trade::no_drop::text(online.world(), self, messages),
            Self::Purchase(key) => crate::purchases::question(online.world(), key, titles),
            Self::GuildDisband => {
                let ours = "Are you sure you want to disband your guild?";
                messages.map_or_else(|| ours.to_owned(), |messages| {
                    messages.official(crate::guild::DISBAND_QUESTION, &[], ours)
                })
            }
            Self::BugReport => {
                // The program asks with its own string (read R49-52b).
                let ours = "Send your system information with this bug report?";
                messages.map_or_else(|| ours.to_owned(), |messages| {
                    messages.official(crate::report_windows::SYSTEM_INFO_QUESTION, &[], ours)
                })
            }
        }
    }
}

/// The client's own question waiting for Yes or No, and the answer given,
/// until whoever asked takes it.
#[derive(Resource, Default)]
pub(crate) struct Asked {
    question: Option<Question>,
    answer: Option<(Question, bool)>,
    presented: Option<ConsentId>,
    /// Words the dialog shows with only its Ok, as the program's message
    /// boxes do (0x548460 with buttons 1): waiting behind any question.
    notices: std::collections::VecDeque<String>,
}

impl Asked {
    /// Asks the question, unless another waits: false then.
    #[must_use = "another question may be waiting"]
    pub(crate) fn ask(&mut self, question: Question) -> bool {
        if self.question.is_some() {
            return false;
        }
        self.question = Some(question);
        self.answer = None;
        true
    }

    /// The question waiting for an answer, if any.
    pub(crate) const fn question(&self) -> Option<Question> {
        self.question
    }

    /// An answered question still belongs to its owner until taken.
    pub(crate) const fn has_pending_answer(&self) -> bool {
        self.answer.is_some()
    }

    /// The server offer whose question the confirmation window last drew.
    pub(crate) const fn presented(&self) -> Option<ConsentId> {
        self.presented
    }

    /// Shows these words with only Ok, after any question or notice
    /// already waiting.
    pub(crate) fn notify(&mut self, words: String) {
        self.notices.push_back(words);
    }

    /// The notice the dialog shows when no question waits.
    pub(crate) fn notice(&self) -> Option<&str> {
        self.notices.front().map(String::as_str)
    }

    /// Takes back the waiting question, unanswered.
    pub(crate) fn withdraw(&mut self) {
        self.question = None;
    }

    /// Answers the waiting question as Yes or No would.
    #[cfg(test)]
    pub(crate) fn give(&mut self, yes: bool) {
        if let Some(question) = self.question.take() {
            self.answer = Some((question, yes));
        }
    }

    /// Takes the answer to the question, once given: Yes (true) or No.
    pub(crate) fn answer(&mut self, question: Question) -> Option<bool> {
        self.answer
            .take_if(|(answered, _)| *answered == question)
            .map(|(_, yes)| yes)
    }
}

/// The server question that takes precedence in the confirmation window.
fn current_consent(
    online: &OnlineState,
    options: Option<&crate::options::OptionsState>,
    client: Option<eq_client_assets::ui::InstalledClient>,
) -> Option<ConsentId> {
    consent_in(
        online.world(),
        duel_card(options),
        client.is_some_and(|client| client.sacrifice_offer().is_some()),
    )
}

/// Whether a challenge to a duel is asked on a card
/// ([`eq_client_core::qol::Fix::DuelAnswerCard`]): the setting, or its
/// default before the options are loaded.
fn duel_card(options: Option<&crate::options::OptionsState>) -> bool {
    let fix = eq_client_core::qol::Fix::DuelAnswerCard;
    options.map_or_else(
        || eq_client_core::qol::Settings::default().on(fix),
        |options| options.options.qol.on(fix),
    )
}

/// The server question that takes precedence in the confirmation window of
/// this world: a resurrection, then a translocate, then a supported Sacrifice
/// question, then a duel where the
/// duel card is on. With it off, a challenge is only the program's chat
/// line, answered with `/duel` (read R49-6a).
pub(crate) fn consent_in(
    world: &eq_client_core::world::ClientWorld,
    duel_card: bool,
    sacrifice: bool,
) -> Option<ConsentId> {
    world
        .resurrection()
        .map(|question| question.id)
        .or_else(|| world.translocate().map(|question| question.id))
        .or_else(|| {
            world
                .sacrifice()
                .filter(|_| sacrifice)
                .map(|question| question.id)
        })
        .or_else(|| {
            world
                .duel()
                .filter(|_| duel_card)
                .map(|question| question.id)
        })
}

/// Keeps the confirmation dialog open while a question waits for an answer.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn window(
    online: Res<OnlineState>,
    asked: Res<Asked>,
    mut shown: ResMut<Shown>,
    options: Option<Res<crate::options::OptionsState>>,
    settings: Option<Res<crate::ViewerSettings>>,
) {
    let asking = current_consent(
        &online,
        options.as_deref(),
        settings.as_ref().map(|s| s.0.installed_client),
    )
    .is_some()
        || asked.question.is_some()
        || !asked.notices.is_empty();
    if asking != shown.is_open(WindowId::Confirmation) {
        if asking {
            shown.open(WindowId::Confirmation);
        } else {
            shown.close(WindowId::Confirmation);
        }
    }
}

/// Answers the question when Yes or No is pressed: a resurrection or a
/// translocate to the server, the client's own to whoever asked it.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn buttons(
    (mut online, outbox): (ResMut<OnlineState>, ResMut<Outbox>),
    (settings, messages, mut chat): (
        Res<crate::ViewerSettings>,
        Option<Res<crate::hud::messages::Messages>>,
        ResMut<crate::chat::ChatState>,
    ),
    (mut asked, options): (ResMut<Asked>, Option<Res<crate::options::OptionsState>>),
    (buttons, ok): (
        crate::clicks::Clicks<AnswerButton>,
        crate::clicks::Clicks<OkButton>,
    ),
) {
    if ok.any()
        && current_consent(
            &online,
            options.as_deref(),
            Some(settings.0.installed_client),
        )
        .is_none()
        && asked.question.is_none()
    {
        asked.notices.pop_front();
    }
    let Some(yes) = buttons.iter().next().map(|answer| answer.0) else {
        return;
    };
    let current = current_consent(
        &online,
        options.as_deref(),
        Some(settings.0.installed_client),
    );
    // A frame may have received a replacement before it draws the question.
    if current != asked.presented {
        return;
    }
    match current.map(|id| (id, id.kind)) {
        Some((id, ConsentKind::Resurrection)) => {
            super::resurrection::answer(&mut online, &outbox, id, yes);
        }
        Some((id, ConsentKind::Translocate)) => {
            let rules = settings.0.installed_client.translocate_offer();
            let declined = rules.declined.zip(messages.as_deref());
            if let Some(line) = super::translocate::answer(&mut online, &outbox, id, yes, declined)
            {
                chat.history.push(line);
            }
        }
        Some((id, ConsentKind::Sacrifice)) => {
            if let Ok(Some(line)) = super::sacrifice::answer(
                &mut online,
                &outbox,
                id,
                yes,
                settings.0.installed_client,
                messages.as_deref(),
            ) {
                chat.history.push(line);
            }
        }
        Some((id, ConsentKind::Duel)) => super::duel::answer(&mut online, &outbox, id, yes),
        None => {
            if let Some(question) = asked.question.take() {
                asked.answer = Some((question, yes));
            }
        }
    }
}

/// Those who hold the words of a question of the client's own.
type Holders<'w> = (
    Option<Res<'w, crate::guild::Invitations>>,
    Option<Res<'w, crate::surname::Pending>>,
    Option<Res<'w, crate::guild::management::State>>,
    Option<Res<'w, crate::purchases::Titles>>,
);

/// Shows the dialog's question.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn show(
    (online, mut asked, settings, options): (
        Res<OnlineState>,
        ResMut<Asked>,
        Res<crate::ViewerSettings>,
        Option<Res<crate::options::OptionsState>>,
    ),
    (messages, names, (invitations, surname, guild_management, titles)): (
        Option<Res<crate::hud::messages::Messages>>,
        Res<crate::spellbook::SpellNames>,
        Holders,
    ),
    mut texts: Query<&mut Text, With<QuestionText>>,
    controls: Query<Entity, With<AnswerButton>>,
    mouse: Option<ResMut<crate::clicks::LeftButton>>,
) {
    let current = if texts.is_empty() {
        None
    } else {
        current_consent(
            &online,
            options.as_deref(),
            Some(settings.0.installed_client),
        )
    };
    if asked.presented != current {
        // A press that began on the old question must not answer a new one.
        if let Some(mut mouse) = mouse {
            for control in &controls {
                mouse.claim(control);
            }
        }
        asked.presented = current;
    }
    if texts.is_empty() {
        return;
    }
    let wanted = match current.map(|id| id.kind) {
        Some(ConsentKind::Resurrection) => {
            super::resurrection::question(online.world(), messages.as_deref())
        }
        Some(ConsentKind::Translocate) => super::translocate::question(
            online.world(),
            settings.0.installed_client.translocate_offer(),
            messages.as_deref(),
        ),
        Some(ConsentKind::Sacrifice) => super::sacrifice::question(
            online.world(),
            settings.0.installed_client,
            messages.as_deref(),
        ),
        Some(ConsentKind::Duel) => super::duel::question(
            online.world(),
            settings.0.installed_client.duel_offer(),
            messages.as_deref(),
        ),
        None => match asked.question {
            Some(Question::GuildInvite) => invitations
                .map(|invitations| invitations.question())
                .unwrap_or_default(),
            Some(Question::Surname) => surname
                .map(|surname| surname.question(messages.as_deref()))
                .unwrap_or_default(),
            Some(Question::GuildManagement { request_id }) => guild_management
                .map(|state| state.question(request_id))
                .unwrap_or_default(),
            Some(question) => {
                question.text(&names, &online, messages.as_deref(), titles.as_deref())
            }
            None => asked.notice().unwrap_or_default().to_owned(),
        },
    };
    for mut text in &mut texts {
        if text.0 != wanted {
            text.0.clone_from(&wanted);
        }
    }
}

/// Shows Yes and No for a question and Ok alone for a notice, as the
/// program's dialog shows the buttons its caller names.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn faces(
    (online, asked, options): (
        Res<OnlineState>,
        Res<Asked>,
        Option<Res<crate::options::OptionsState>>,
    ),
    settings: Option<Res<crate::ViewerSettings>>,
    mut answers: Query<&mut Visibility, (With<AnswerButton>, Without<OkButton>)>,
    mut oks: Query<&mut Visibility, (With<OkButton>, Without<AnswerButton>)>,
) {
    let notice = current_consent(
        &online,
        options.as_deref(),
        settings.as_ref().map(|s| s.0.installed_client),
    )
    .is_none()
        && asked.question.is_none()
        && !asked.notices.is_empty();
    let shown = |on: bool| {
        if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        }
    };
    for mut visibility in &mut answers {
        visibility.set_if_neq(shown(!notice));
    }
    for mut visibility in &mut oks {
        visibility.set_if_neq(shown(notice));
    }
}

/// How the confirmation dialog binds its skin's buttons: Yes and No answer
/// a question, Ok shows alone for a notice ([`faces`]), and any other
/// button is left out.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn text_words(
        &self,
        _id: Option<&str>,
        _owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        words.insert(QuestionText);
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::Bound;
        match id {
            "Yes_Button" => Some(Bound::carries(AnswerButton(true))),
            "No_Button" => Some(Bound::carries(AnswerButton(false))),
            "OK_Button" | "CD_OK_Button" => Some(Bound::carries(OkButton)),
            _ => None,
        }
    }

    fn leaves_out(&self, id: &str) -> bool {
        !matches!(
            id,
            "Yes_Button" | "No_Button" | "OK_Button" | "CD_OK_Button"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_client_core::confirmations::ConsentCommand;
    use eq_client_core::{confirmations::DuelCommand, stamp::Stamp, stamp::Stamped};

    #[test]
    fn with_the_duel_card_off_a_challenge_asks_nothing() {
        use crate::online::testing;
        use eq_client_core::{WorldEvent, socials::DuelQuestion};
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        let id = ConsentId {
            session_id: 1,
            kind: ConsentKind::Duel,
            sequence: 1,
        };
        testing::news(
            &mut online,
            [WorldEvent::DuelOffer(DuelQuestion { id, challenger: 44 })],
        );
        // On, the default, the card asks; off, the program's chat line is
        // all, and /duel answers.
        assert_eq!(current_consent(&online, None, None), Some(id));
        assert_eq!(consent_in(online.world(), true, true), Some(id));
        assert_eq!(consent_in(online.world(), false, true), None);
    }

    #[test]
    fn the_players_click_answers_a_duel() {
        use crate::{clicks::testing as clicks, online::testing};
        use eq_client_core::{ClientCommand, WorldEvent, socials::DuelQuestion};

        let mut app = crate::testing::app();
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        app.insert_resource(Outbox::new(Some(tx)))
            .init_resource::<Asked>()
            .init_resource::<crate::chat::ChatState>()
            .add_systems(Update, (buttons, window, show).chain());
        let yes = app
            .world_mut()
            .spawn((Interaction::None, AnswerButton(true)))
            .id();
        let text = app.world_mut().spawn((QuestionText, Text::default())).id();
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        let id = ConsentId {
            session_id: 1,
            kind: ConsentKind::Duel,
            sequence: 1,
        };
        testing::news(
            &mut online,
            [WorldEvent::DuelOffer(DuelQuestion { id, challenger: 44 })],
        );
        app.insert_resource(online);
        app.update();
        assert_eq!(
            app.world().get::<Text>(text).unwrap().0,
            "Someone challenges you to a duel. Do you accept?"
        );
        assert!(rx.try_recv().is_err());
        clicks::click(&mut app, yes);
        assert!(matches!(
            rx.try_recv(),
            Ok(ClientCommand::Duel(Stamped { stamp: Stamp { session_id: 1, .. }, command: DuelCommand::Answer { offer_id, accept: true } })) if offer_id == id
        ));
        assert!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .duel()
                .is_none()
        );
    }

    #[test]
    fn a_notice_shows_with_ok_alone_until_ok_is_pressed() {
        use crate::clicks::testing as clicks;

        let mut app = crate::testing::app();
        app.insert_resource(Outbox::new(None))
            .insert_resource(OnlineState::new(true))
            .init_resource::<Asked>()
            .init_resource::<crate::chat::ChatState>()
            .add_systems(Update, (buttons, window, show, faces).chain());
        let yes = app
            .world_mut()
            .spawn((Interaction::None, AnswerButton(true), Visibility::Inherited))
            .id();
        let ok = app
            .world_mut()
            .spawn((Interaction::None, OkButton, Visibility::Hidden))
            .id();
        let text = app.world_mut().spawn((QuestionText, Text::default())).id();
        {
            let mut asked = app.world_mut().resource_mut::<Asked>();
            asked.notify("First.".into());
            asked.notify("Second.".into());
        }
        app.update();
        let visible = |app: &App, entity| {
            *app.world().get::<Visibility>(entity).unwrap() != Visibility::Hidden
        };
        assert!(
            app.world()
                .resource::<Shown>()
                .is_open(WindowId::Confirmation)
        );
        assert_eq!(app.world().get::<Text>(text).unwrap().0, "First.");
        assert!(visible(&app, ok) && !visible(&app, yes));
        clicks::click(&mut app, ok);
        app.update();
        assert_eq!(app.world().get::<Text>(text).unwrap().0, "Second.");
        clicks::click(&mut app, ok);
        app.update();
        assert!(
            !app.world()
                .resource::<Shown>()
                .is_open(WindowId::Confirmation)
        );
        assert!(visible(&app, yes) && !visible(&app, ok));
    }

    #[test]
    fn a_press_started_on_one_offer_cannot_answer_its_replacement() {
        use crate::{clicks::testing as clicks, online::testing};
        use eq_client_core::{ClientCommand, WorldEvent, confirmations::ConsentOffer};
        use std::time::{Duration, Instant};

        let mut app = crate::testing::app();
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        app.insert_resource(Outbox::new(Some(tx)))
            .init_resource::<Asked>()
            .init_resource::<crate::chat::ChatState>()
            .add_systems(Update, (buttons, window, show).chain());
        let yes = app
            .world_mut()
            .spawn((Interaction::None, AnswerButton(true)))
            .id();
        let text = app.world_mut().spawn((QuestionText, Text::default())).id();
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        let offer = |sequence, caster: &[u8]| {
            let mut body = vec![0; 92];
            body[..4].copy_from_slice(&4u32.to_le_bytes());
            body[4..8].copy_from_slice(&2000u32.to_le_bytes());
            body[12..12 + caster.len()].copy_from_slice(caster);
            WorldEvent::TranslocateOffer(ConsentOffer {
                id: ConsentId {
                    session_id: 1,
                    kind: ConsentKind::Translocate,
                    sequence,
                },
                offer: eq_client_core::confirmations::titanium_translocate(&body).unwrap(),
                expires_at: Instant::now() + Duration::from_secs(300),
            })
        };
        testing::news(&mut online, [offer(1, b"First")]);
        app.insert_resource(online);
        app.update();
        assert!(app.world().get::<Text>(text).unwrap().0.contains("First"));
        clicks::press(&mut app, Some(yes));
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [offer(2, b"Second")],
        );
        app.update();
        assert!(app.world().get::<Text>(text).unwrap().0.contains("Second"));
        clicks::release(&mut app, Some(yes));
        assert!(rx.try_recv().is_err());
        clicks::click(&mut app, yes);
        assert!(matches!(
            rx.try_recv(),
            Ok(ClientCommand::Consent(Stamped {
                stamp: Stamp { session_id: 1, .. },
                command: ConsentCommand::Translocate {
                    offer_id: ConsentId {
                        session_id: 1,
                        kind: ConsentKind::Translocate,
                        sequence: 2
                    },
                    accept: true
                }
            }))
        ));
    }

    #[test]
    fn a_question_of_the_clients_own_waits_for_its_answer() {
        let mut app = crate::testing::app();
        app.init_resource::<Asked>()
            .init_resource::<crate::chat::ChatState>()
            .add_systems(Update, (buttons, window, show).chain());
        let text = app.world_mut().spawn((QuestionText, Text::default())).id();
        let question = Question::DeleteSpell { slot: 3, spell: 0 };
        assert!(app.world_mut().resource_mut::<Asked>().ask(question));
        // One question at a time.
        let other = Question::DeleteSpell { slot: 4, spell: 0 };
        assert!(!app.world_mut().resource_mut::<Asked>().ask(other));
        app.update();
        let open = |app: &App| {
            app.world()
                .resource::<Shown>()
                .is_open(WindowId::Confirmation)
        };
        assert!(open(&app));
        assert!(
            app.world()
                .get::<Text>(text)
                .unwrap()
                .0
                .ends_with("from your spell book for good?")
        );
        // No answers it, and the dialog closes; the answer waits for the
        // asker, and only for its own question.
        let no = app
            .world_mut()
            .spawn((Interaction::None, AnswerButton(false)))
            .id();
        crate::clicks::testing::click(&mut app, no);
        assert!(!open(&app));
        let mut asked = app.world_mut().resource_mut::<Asked>();
        assert_eq!(asked.question(), None);
        assert_eq!(asked.answer(other), None);
        assert_eq!(asked.answer(question), Some(false));
        assert_eq!(asked.answer(question), None);
        // A question taken back goes unanswered.
        assert!(asked.ask(question));
        asked.withdraw();
        assert_eq!(asked.question(), None);
    }
}

//! A Bard's `/melody` (Titanium eqgame.exe 0x472156, read R49-33 c, plan
//! `plan-melody-r49-33c-20261123.md`): the command and each step, through
//! the gem press a click makes. The list is the world's
//! (`ClientWorld::start_melody`); the session adds nothing for it.

use crate::chat::commands::{Handled, Line};
use bevy::prelude::*;
use eq_client_core::CastCommand;
use eq_client_core::world::MelodyStep;
use eq_client_core::{Capability, ClientCommand};
use eq_client_state::{ask, asks::Asks};

/// The Bard's class number, as the program's song test reads it.
const BARD: u32 = 8;

/// Answers a typed `/melody` and makes each owed step. A step is the
/// program's two presses at the player's own gem refresh: the song stop,
/// then the next gem, cycling. A song broken off for an item
/// (`crate::inventory::song_break`) comes back as such a step, with or
/// without a list. A refused press says its line and the next
/// refresh plays on; with no refresh the melody stalls, as in the program,
/// which moves its index before the press and never looks at the result
/// (0x4590f7, 0x4828de). There is no timer or retry after a missed note.
pub(crate) fn melody(
    map: Res<crate::keys::KeyMap>,
    (mut chat, mut asks): (ResMut<crate::chat::ChatState>, ResMut<Asks>),
    mut online: ResMut<crate::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    definitions: (
        Res<crate::spellbook::SpellNames>,
        Res<super::messages::Messages>,
        Res<crate::ViewerSettings>,
    ),
    options: Option<Res<crate::options::OptionsState>>,
    real: crate::real_clock::RealClock,
) {
    let definitions = (&*definitions.0, &*definitions.1, &*definitions.2);
    if let Some(Asked(words)) = asks.take()
        && let Some(gem) = start(&words, &mut chat, &mut online, &outbox)
    {
        super::press_gem(
            super::GemIntent::Cast(gem),
            (&mut chat, &mut online, &outbox),
            definitions,
            (&map, options.as_deref()),
            real.now(),
        );
    }
    if let Some(step) = online.take_melody_step(real.now()) {
        stop_song(&online, &outbox);
        let (press, again) = match step {
            MelodyStep::Next(gem) => (super::GemIntent::Step(gem), false),
            MelodyStep::Again(song) => (super::GemIntent::Again(song), true),
        };
        let pressed = super::press_gem(
            press,
            (&mut chat, &mut online, &outbox),
            definitions,
            (&map, options.as_deref()),
            real.now(),
        );
        // A list goes on without a song that can't be sung again.
        if again && !pressed {
            online.pass_over_broken_song();
        }
    }
}

/// `/melody`'s own steps: where the server type takes it, a Bard's clears
/// the list, then stops the song while one is sung, or else starts the
/// list and gives the first gem to press. Anyone else's does nothing and
/// says nothing, as the program's. Where it isn't offered it answers as an
/// unknown game command does here.
fn start(
    words: &str,
    chat: &mut crate::chat::ChatState,
    online: &mut crate::online::OnlineState,
    outbox: &crate::outbox::Outbox,
) -> Option<u8> {
    let world = online.world();
    if !world.can(Capability::Melody) {
        let typed = if words.is_empty() {
            "/melody".to_owned()
        } else {
            format!("/melody {words}")
        };
        chat.refuse(format!("{typed} is not a game command"));
        return None;
    }
    if world.player()?.class != Some(BARD) {
        return None;
    }
    online.clear_melody();
    if online.world().casting().singing.is_some() {
        stop_song(online, outbox);
        return None;
    }
    online.start_melody(eq_client_core::world::melody_gems(words))
}

/// An internal stop between steps, or for an item, keeps the melody list
/// intact. Returns whether the stop was sent.
pub(crate) fn stop_song(
    online: &crate::online::OnlineState,
    outbox: &crate::outbox::Outbox,
) -> bool {
    outbox
        .post(online.world(), |stamp| {
            ClientCommand::Casting(stamp.on(CastCommand::StopSong))
        })
        .is_ok()
}

/// A `/melody` with the words after it, waiting for [`melody`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asked(pub(crate) String);
ask!(Asked, Replaces, SessionEnds, AnyWorld);

/// `/melody`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let words = line.words("melody")?.to_owned();
    Some(line.ask(Asked(words)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::{OnlineState, testing};
    use eq_client_core::stamp::Stamped;
    use eq_client_core::{CastAnswer, stamp::Admitted};
    use eq_client_core::{SpellUpdate, WorldEvent};
    use std::sync::mpsc::Receiver;

    /// Explicit synthetic song timing, through the installed-table parser.
    fn songs(recast_ms: u32) -> crate::spellbook::SpellNames {
        let recast = recast_ms.to_string();
        let text = (73..=75)
            .map(|spell| {
                let id = spell.to_string();
                let mut fields = vec!["0"; 120];
                fields[0] = &id;
                fields[1] = "Synthetic song";
                fields[14] = "1500";
                fields[15] = &recast;
                fields[104..120].fill("255");
                fields[111] = "1"; // Bard's class-level column.
                fields.join("^")
            })
            .collect::<Vec<_>>()
            .join("\n");
        crate::spellbook::SpellNames::parse(&text)
    }

    /// A Bard with synthetic zero-recast songs 73, 74 and 75 in gems 1 to 3,
    /// admitted in session 7 where the server type offers `/melody` or not.
    pub(super) fn bard_app(class: u32, offered: bool) -> (App, Receiver<ClientCommand>) {
        let mut player = crate::hud::tests::caster();
        player.class = Some(class);
        player.memorized_spells[1] = Some(74);
        player.memorized_spells[2] = Some(75);
        let mut online = OnlineState::new(true);
        let capabilities = Capability::ALL
            .into_iter()
            .filter(|capability| offered || *capability != Capability::Melody)
            .collect();
        testing::enter_with(&mut online, 7, player, None, capabilities);
        let mut app = App::new();
        crate::keys::testing::install(&mut app);
        let (tx, rx) = std::sync::mpsc::sync_channel(16);
        app.insert_resource(online)
            .insert_resource(crate::outbox::Outbox::new(Some(tx)))
            .init_resource::<crate::chat::ChatState>()
            .init_resource::<eq_client_state::asks::Asks>()
            .insert_resource(songs(0))
            .init_resource::<crate::ViewerSettings>()
            .init_resource::<super::super::messages::Messages>()
            // As production does, resolve received clocks from installed
            // timing before a melody press meets ordinary gem admission.
            .add_systems(Update, (crate::online::tick, melody).chain());
        (app, rx)
    }

    pub(super) fn typed(app: &mut App, words: &str) {
        app.world_mut()
            .resource_mut::<eq_client_state::asks::Asks>()
            .ask(crate::hud::melody::Asked(words.into()));
        app.update();
    }

    pub(super) fn news(app: &mut App, event: WorldEvent) {
        app.world_mut()
            .resource_scope(|world, mut online: Mut<OnlineState>| {
                testing::news_with(
                    &mut online,
                    [event],
                    world.resource::<crate::spellbook::SpellNames>(),
                );
            });
    }

    pub(super) fn refreshed(app: &mut App, gem: u32, spell_id: u32) {
        news(
            app,
            WorldEvent::Spell(SpellUpdate::BarRefresh {
                slot: gem,
                spell_id,
                reduction_ms: 0,
            }),
        );
        app.update();
    }

    /// What went out, as `s` for a stop and the gem's number for a cast.
    fn sent(rx: &Receiver<ClientCommand>) -> String {
        rx.try_iter()
            .map(|command| match command {
                ClientCommand::Casting(Stamped {
                    command: CastCommand::StopSong,
                    ..
                }) => "s".to_owned(),
                ClientCommand::Casting(Stamped {
                    command: CastCommand::Spell { gem, .. },
                    ..
                }) => (gem + 1).to_string(),
                other => format!("{other:?}"),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub(super) fn gems(app: &App) -> Vec<u8> {
        app.world()
            .resource::<OnlineState>()
            .world()
            .casting()
            .melody
            .gems()
            .to_vec()
    }

    #[test]
    fn a_bards_melody_presses_the_first_gem_then_a_stop_and_the_next_at_each_refresh() {
        let (mut app, rx) = bard_app(BARD, true);
        typed(&mut app, "1 3 2");
        assert_eq!(sent(&rx), "1");
        // Nothing moves it but the player's own gem refresh.
        app.update();
        assert_eq!(sent(&rx), "");
        refreshed(&mut app, 0, 73);
        assert_eq!(sent(&rx), "s 3");
        refreshed(&mut app, 2, 75);
        assert_eq!(sent(&rx), "s 2");
        refreshed(&mut app, 1, 74);
        assert_eq!(sent(&rx), "s 1");
        // A refresh for no gem of the player's makes no step.
        refreshed(&mut app, 5, 999);
        assert_eq!(sent(&rx), "");
        // A new admission starts with no melody.
        testing::admit(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            8,
            crate::hud::tests::caster(),
        );
        assert_eq!(gems(&app), Vec::<u8>::new());
    }

    #[test]
    fn a_melody_while_singing_only_stops_the_song_and_an_empty_one_only_clears() {
        let (mut app, rx) = bard_app(BARD, true);
        typed(&mut app, "1 2");
        assert_eq!(sent(&rx), "1");
        news(
            &mut app,
            WorldEvent::CastAnswer(Admitted {
                session_id: 7,
                event: CastAnswer::Singing { spell_id: Some(73) },
            }),
        );
        typed(&mut app, "2 3");
        assert_eq!(sent(&rx), "s");
        assert_eq!(gems(&app), Vec::<u8>::new());
        refreshed(&mut app, 0, 73);
        assert_eq!(sent(&rx), "");
        news(
            &mut app,
            WorldEvent::CastAnswer(Admitted {
                session_id: 7,
                event: CastAnswer::Singing { spell_id: None },
            }),
        );
        typed(&mut app, "1 2");
        assert_eq!(sent(&rx), "1");
        typed(&mut app, "");
        assert_eq!(sent(&rx), "");
        assert_eq!(gems(&app), Vec::<u8>::new());
    }

    #[test]
    fn missing_song_timing_keeps_a_refreshed_gem_unavailable_to_melody() {
        let (mut app, rx) = bard_app(BARD, true);
        app.insert_resource(crate::spellbook::SpellNames::default());
        typed(&mut app, "1 3 2");
        assert_eq!(sent(&rx), "1");
        refreshed(&mut app, 0, 73);
        assert_eq!(sent(&rx), "s 3");
        refreshed(&mut app, 2, 75);
        assert_eq!(sent(&rx), "s 2");
        refreshed(&mut app, 1, 74);
        assert_eq!(sent(&rx), "s");
        assert!(
            app.world()
                .resource::<crate::chat::ChatState>()
                .newest()
                .contains("Spell timing is unavailable")
        );
        app.update();
        assert_eq!(sent(&rx), "");
        assert_eq!(gems(&app), [0, 2, 1]);
    }

    #[test]
    fn a_song_that_lacks_its_target_says_so_and_the_next_refresh_plays_on() {
        // Song 75 needs a target; the last song still shows as sung as the
        // step comes, as the session has yet to answer the stop.
        let song = |id: &str, target_type| {
            let mut fields = vec!["0"; 183];
            fields[0] = id;
            fields[98] = target_type;
            fields[104..120].fill("255");
            fields[111] = "1"; // Bard's class-level column.
            fields.join("^")
        };
        let table = [song("73", "41"), song("75", "5")].join("\n");
        let refused = |app: &App| {
            let chat = app.world().resource::<crate::chat::ChatState>();
            chat.newest().contains("That spell needs a target.")
        };
        for (chosen, out) in [(None, "s"), (Some(12), "s 3")] {
            let (mut app, rx) = bard_app(BARD, true);
            app.insert_resource(crate::spellbook::SpellNames::parse(&table));
            app.world_mut()
                .resource_mut::<OnlineState>()
                .select_target(chosen);
            typed(&mut app, "1 3");
            assert_eq!(sent(&rx), "1");
            news(
                &mut app,
                WorldEvent::CastAnswer(Admitted {
                    session_id: 7,
                    event: CastAnswer::Singing { spell_id: Some(73) },
                }),
            );
            refreshed(&mut app, 0, 73);
            assert_eq!(sent(&rx), out);
            assert_eq!(refused(&app), chosen.is_none());
            // Nothing presses again by itself. The list stands, already past
            // the refused song.
            app.update();
            assert_eq!(sent(&rx), "");
            assert_eq!(gems(&app), [0, 2]);
            refreshed(&mut app, 0, 73);
            assert_eq!(sent(&rx), "s 1");
        }
        // The first press is no different.
        let (mut app, rx) = bard_app(BARD, true);
        app.insert_resource(crate::spellbook::SpellNames::parse(&table));
        typed(&mut app, "3 1");
        assert!(refused(&app));
        assert_eq!(sent(&rx), "");
        assert_eq!(gems(&app), [2, 0]);
        refreshed(&mut app, 0, 73);
        assert_eq!(sent(&rx), "s 1");
    }

    #[test]
    fn a_song_with_recast_keeps_its_own_wait_when_melody_cycles_back() {
        let (mut app, rx) = bard_app(BARD, true);
        app.insert_resource(songs(60_000));
        typed(&mut app, "1 3 2");
        assert_eq!(sent(&rx), "1");
        refreshed(&mut app, 0, 73);
        assert_eq!(sent(&rx), "s 3");
        refreshed(&mut app, 2, 75);
        assert_eq!(sent(&rx), "s 2");
        refreshed(&mut app, 1, 74);
        assert_eq!(sent(&rx), "s");
        assert!(
            app.world()
                .resource::<crate::chat::ChatState>()
                .newest()
                .contains("Spell available in")
        );
        app.update();
        assert_eq!(sent(&rx), "");
    }

    #[test]
    fn a_typed_or_scripted_melody_line_waits_for_this_system() {
        // A script's `slash("melody 1 2")` runs the line as typed.
        let mut chat = crate::chat::ChatState::default();
        let mut asks = eq_client_state::asks::Asks::default();
        assert_eq!(
            crate::chat::commands::testing::request("/melody 1 2", (&mut chat, &mut asks)),
            Some(Ok(()))
        );
        assert_eq!(asks.take(), Some(Asked("1 2".into())));
    }

    #[test]
    fn only_a_bard_where_the_server_type_offers_it_plays_a_melody() {
        // Anyone else: nothing sent and nothing said, as the program.
        let (mut app, rx) = bard_app(2, true);
        let said = |app: &App| {
            app.world()
                .resource::<crate::chat::ChatState>()
                .history
                .lines(eq_client_core::chat::ChatTab::All)
                .len()
        };
        let before = said(&app);
        typed(&mut app, "1 2");
        assert_eq!(sent(&rx), "");
        assert_eq!(said(&app), before);
        // Where it isn't offered, it answers as an unknown game command.
        let (mut app, rx) = bard_app(BARD, false);
        typed(&mut app, "1 2");
        assert_eq!(sent(&rx), "");
        assert!(
            app.world()
                .resource::<crate::chat::ChatState>()
                .newest()
                .contains("/melody 1 2 is not a game command")
        );
    }

    #[test]
    fn a_missed_note_waits_for_a_real_refresh_before_the_next_gem() {
        let (mut app, rx) = bard_app(BARD, true);
        typed(&mut app, "1 3 2");
        let first = rx.try_recv().unwrap();
        let ClientCommand::Casting(Stamped {
            stamp,
            command:
                CastCommand::Spell {
                    gem: 0,
                    spell_id: 73,
                    request_id,
                    ..
                },
        }) = first
        else {
            panic!("unexpected first press: {first:?}");
        };
        assert_eq!(stamp.session_id, 7);
        news(
            &mut app,
            WorldEvent::Spell(SpellUpdate::Interrupted {
                caster_id: 12,
                message_id: 180,
                caster_name: None,
            }),
        );
        news(
            &mut app,
            WorldEvent::Spell(SpellUpdate::Mana {
                spell_id: 73,
                keep_casting: false,
            }),
        );
        news(
            &mut app,
            WorldEvent::CastAnswer(Admitted {
                session_id: stamp.session_id,
                event: CastAnswer::ProducerSettled {
                    producer: eq_client_core::CastProducerKey::Gem { request_id },
                    outcome: eq_client_core::CastProducerOutcome::StatePublished,
                },
            }),
        );
        app.update();
        let casting = app.world().resource::<OnlineState>().world().casting();
        assert!(!casting.holds_actions());
        assert!(!casting.melody.due());
        assert_eq!(gems(&app), [0, 2, 1]);
        assert_eq!(sent(&rx), "");
        refreshed(&mut app, 0, 73);
        assert_eq!(sent(&rx), "s 3");
        app.update();
        assert_eq!(sent(&rx), "");
    }
}

#[cfg(test)]
mod song_break_tests;

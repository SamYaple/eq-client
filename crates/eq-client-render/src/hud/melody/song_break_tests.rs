//! Use Items While Singing: a song makes way for an item and comes back.
use super::BARD;
use super::tests::{bard_app, gems, news, refreshed, typed};
use crate::inventory::InventoryState;
use crate::online::{OnlineState, testing};
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use eq_client_core::inventory::{
    ClickEffect, ClickKind, InventoryCommand, InventorySlot, InventoryUpdate,
};
use eq_client_core::{
    CastAnswer, CastCommand, CastProducerKey, CastProducerOutcome, ClientCommand, PostureState,
    SpellUpdate, WorldEvent,
    qol::Fix,
    stamp::{Admitted, Stamped},
    targets::TargetCommand,
};
use std::{
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

/// The mob the song is sung at.
const FOE: u16 = 40;
const ITEM: InventorySlot = InventorySlot(23);
const ITEM_SPELL: u16 = 45;
const STOP_SINGING: &str = "You must stop singing to cast this spell!";

/// A Bard singing gem 1's song at `FOE`, with an item to click and a clock
/// the test moves.
struct Singer {
    app: App,
    sent: Receiver<ClientCommand>,
    now: Instant,
}

impl Singer {
    /// One singing with this `/melody`, or by a lone gem press where it is
    /// empty, with the option on or off.
    fn new(option: bool, melody: &str) -> Self {
        let (mut app, sent) = bard_app(BARD, true);
        let mut options = eq_client_core::options::Options::default();
        options.qol.set(Fix::UseItemsWhileSinging, option);
        app.insert_resource(crate::options::OptionsState::new(&options))
            .init_resource::<InventoryState>()
            .add_systems(
                Update,
                (
                    crate::inventory::song_break.before(super::melody),
                    crate::inventory::say_refusals.after(super::melody),
                ),
            );
        let mut singer = Self {
            app,
            sent,
            now: Instant::now(),
        };
        singer.hold(1);
        testing::spawns(
            &mut singer.online(),
            vec![testing::pet(FOE, 0), testing::pet(FOE + 1, 0)],
        );
        singer.online().select_target(Some(FOE));
        typed(
            &mut singer.app,
            if melody.is_empty() { "1" } else { melody },
        );
        if melody.is_empty() {
            singer.online().clear_melody();
        }
        assert_eq!(singer.out(), "1@40");
        singer.settled();
        singer.singing(Some(73));
        singer
    }

    /// Puts an item with this number in the slot clicked.
    fn hold(&mut self, id: u32) {
        let mut item = crate::preview::items().remove(0);
        item.slot = ITEM;
        item.details.id = id;
        item.bag_slots = 0;
        item.book = None;
        item.activation.effect = Some(ClickEffect {
            spell_id: u32::from(ITEM_SPELL),
            kind: ClickKind::Click,
            required_level: 1,
            effect_level: 1,
            cast_time_ms: 1000,
            recast_delay_seconds: 0,
            recast_type: 0,
        });
        testing::inventory(&mut self.online(), InventoryUpdate::Snapshot(vec![item]));
    }

    fn online(&mut self) -> Mut<'_, OnlineState> {
        self.app.world_mut().resource_mut::<OnlineState>()
    }

    fn answer(&mut self, event: CastAnswer) {
        news(
            &mut self.app,
            WorldEvent::CastAnswer(Admitted {
                session_id: 7,
                event,
            }),
        );
    }

    fn singing(&mut self, spell_id: Option<u32>) {
        self.answer(CastAnswer::Singing { spell_id });
    }

    /// The session settles every press and item use sent so far.
    fn settled(&mut self) {
        for request_id in 0..10 {
            for producer in [
                CastProducerKey::Gem { request_id },
                CastProducerKey::ItemUse { request_id },
            ] {
                self.answer(CastAnswer::ProducerSettled {
                    producer,
                    outcome: CastProducerOutcome::StatePublished,
                });
            }
        }
    }

    /// What the session says as it sends a song stop, with the song's own cast
    /// where its cast bar still ran.
    fn stopped(&mut self, casting: Option<u32>) {
        self.answer(CastAnswer::SongStopped {
            spell_id: casting.unwrap_or(73),
            string_id: 0x318f,
        });
        self.answer(CastAnswer::SongStopUnconfirmed { spell_id: casting });
        self.singing(None);
        self.later(16);
    }

    fn began(&mut self, spell_id: u16) {
        news(
            &mut self.app,
            WorldEvent::Spell(SpellUpdate::Began {
                caster_id: 12,
                spell_id,
                duration_ms: 1000,
            }),
        );
        self.settled();
    }

    /// The session's answers to a stop and a gem press sent together: the
    /// last song ended and this one is sung.
    fn starts(&mut self, spell_id: u16) {
        self.singing(None);
        self.began(spell_id);
        self.singing(Some(u32::from(spell_id)));
    }

    fn ended(&mut self, spell_id: u16) {
        news(
            &mut self.app,
            WorldEvent::Spell(SpellUpdate::Mana {
                spell_id: u32::from(spell_id),
                keep_casting: false,
            }),
        );
    }

    fn posture(&mut self, posture: PostureState) {
        news(
            &mut self.app,
            WorldEvent::Posture {
                spawn_id: 12,
                posture,
            },
        );
    }

    /// Clicks the item at the chosen target and draws a frame.
    fn click(&mut self) {
        let target = self.online().world().target().selected;
        self.click_at(target);
    }

    /// Clicks the item at this target, as both the inventory and the hotbar
    /// do, and draws a frame.
    fn click_at(&mut self, target: Option<u16>) {
        self.app
            .world_mut()
            .run_system_once(
                move |mut inventory: ResMut<InventoryState>,
                      online: Res<OnlineState>,
                      spells: Res<crate::spellbook::SpellNames>,
                      options: Res<crate::options::OptionsState>,
                      outbox: ResMut<crate::outbox::Outbox>| {
                    let _ = inventory.activate_shortcut(
                        ITEM,
                        (&online, &spells, &options.options.qol),
                        &outbox,
                        target,
                        Vec::new,
                    );
                },
            )
            .unwrap();
        self.app.update();
    }

    /// A frame, `ms` later.
    fn later(&mut self, ms: u64) {
        self.now += Duration::from_millis(ms);
        self.app
            .insert_resource(crate::real_clock::TestNow(self.now));
        self.app
            .world_mut()
            .resource_mut::<crate::outbox::Outbox>()
            .set_test_time(self.now);
        self.app.update();
    }

    /// What went out: `s` a stop, `i` the item, and a gem's number, each
    /// with its target, and `t` a target chosen.
    fn out(&self) -> String {
        self.sent
            .try_iter()
            .map(|command| match command {
                ClientCommand::Casting(Stamped {
                    command: CastCommand::StopSong,
                    ..
                }) => "s".to_owned(),
                ClientCommand::Casting(Stamped {
                    command: CastCommand::Spell { gem, target_id, .. },
                    ..
                }) => format!("{}@{target_id}", gem + 1),
                ClientCommand::Inventory(Stamped {
                    command: InventoryCommand::Use(request),
                    ..
                }) => format!("i@{}", request.target_id),
                ClientCommand::Target(Stamped {
                    command:
                        TargetCommand::Select {
                            spawn_id: Some(id), ..
                        },
                    ..
                }) => format!("t@{id}"),
                other => format!("{other:?}"),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn said(&self) -> String {
        self.app
            .world()
            .resource::<crate::chat::ChatState>()
            .newest()
    }

    /// The song stops for the item, which is then sent. `casting` is the
    /// song whose own cast bar still ran.
    fn item_goes(&mut self, casting: Option<u32>) {
        self.click();
        assert_eq!(self.out(), "s");
        self.stopped(casting);
        assert_eq!(self.out(), "i@40");
    }

    /// The item's cast runs and ends, and the time before the song passes.
    fn item_done(&mut self) {
        self.began(ITEM_SPELL);
        self.later(1000);
        assert_eq!(self.out(), "", "the item's cast holds the song");
        self.ended(ITEM_SPELL);
        self.rested();
    }

    fn rested(&mut self) {
        self.later(16);
        self.later(90);
        assert_eq!(self.out(), "", "the server takes no cast at once");
        self.later(16);
    }
}

#[test]
fn a_song_makes_way_for_an_item_and_is_sung_again_at_its_own_target() {
    let mut singer = Singer::new(true, "");
    singer.item_goes(None);
    // Another target chosen meanwhile is not the song's.
    singer.online().select_target(Some(FOE + 1));
    singer.item_done();
    assert_eq!(singer.out(), "s 1@40");
    // Once only, and it makes no list.
    singer.began(73);
    refreshed(&mut singer.app, 0, 73);
    singer.later(6000);
    assert_eq!(singer.out(), "");
    assert_eq!(gems(&singer.app), Vec::<u8>::new());
    // The next item breaks the same song off again.
    singer.singing(Some(73));
    singer
        .app
        .world_mut()
        .resource_mut::<InventoryState>()
        .item_use_result(7, 1, None, true);
    singer.click();
    assert_eq!(singer.out(), "s");
}

#[test]
fn a_potion_a_song_made_way_for_leaves_its_drinker_targeted() {
    let mut singer = Singer::new(true, "");
    let mut fields = vec!["0"; 183];
    fields[0] = "45";
    fields[98] = "5";
    singer
        .app
        .insert_resource(crate::spellbook::SpellNames::parse(&fields.join("^")));
    let mut potion = singer.online().world().inventory().items()[&ITEM].clone();
    potion.rules.titanium_item_class = Some(0);
    potion.rules.item_type = 21;
    testing::inventory(
        &mut singer.online(),
        InventoryUpdate::Snapshot(vec![potion]),
    );
    singer.click();
    assert_eq!(singer.out(), "s", "nothing is aimed until the song stopped");
    assert_eq!(singer.online().world().target().selected, Some(FOE));
    singer.stopped(None);
    singer.later(16);
    assert_eq!(singer.out(), "i@12 t@12");
    assert_eq!(singer.online().world().target().selected, Some(12));
}

#[test]
fn an_item_clicked_during_the_songs_own_cast_waits_for_the_stop() {
    let mut singer = Singer::new(true, "");
    singer.began(73);
    singer.click();
    assert_eq!(singer.out(), "s");
    // More clicks meanwhile add nothing.
    let before = singer.said();
    singer.click();
    assert_eq!(singer.out(), "");
    assert_eq!(singer.said(), before);
    singer.stopped(Some(73));
    assert_eq!(singer.out(), "i@40");
    singer.item_done();
    assert_eq!(singer.out(), "s 1@40");
}

#[test]
fn a_melody_sings_the_broken_song_again_and_then_goes_on() {
    let mut singer = Singer::new(true, "1 3 2");
    singer.began(73);
    singer.click();
    assert_eq!(singer.out(), "s");
    // The song's refresh can still be on its way; it earns no second step.
    refreshed(&mut singer.app, 0, 73);
    assert_eq!(singer.out(), "");
    singer.stopped(None);
    assert_eq!(singer.out(), "i@40");
    singer.item_done();
    assert_eq!(singer.out(), "s 1@40");
    singer.began(73);
    singer.later(1000);
    assert_eq!(singer.out(), "");
    refreshed(&mut singer.app, 0, 73);
    assert_eq!(singer.out(), "s 3@40");
}

#[test]
fn a_melody_goes_on_without_a_song_that_cannot_be_sung_again() {
    let mut singer = Singer::new(true, "1 3 2");
    singer.item_goes(None);
    singer.began(ITEM_SPELL);
    singer.ended(ITEM_SPELL);
    // The gem comes to hold no song before the item ends.
    news(
        &mut singer.app,
        WorldEvent::Spell(SpellUpdate::Slot {
            slot: 0,
            spell_id: 73,
            mode: 2,
        }),
    );
    singer.rested();
    assert_eq!(singer.out(), "s 3@40");
}

#[test]
fn any_song_of_a_melody_makes_way_and_comes_back_at_its_own_target() {
    let mut singer = Singer::new(true, "1 3 2");
    // The step goes out while the first song still shows as sung.
    singer.online().select_target(Some(FOE + 1));
    refreshed(&mut singer.app, 0, 73);
    assert_eq!(singer.out(), "s 3@41");
    singer.starts(75);
    singer.online().select_target(Some(FOE));
    singer.item_goes(Some(75));
    singer.item_done();
    assert_eq!(singer.out(), "s 3@41");
    singer.starts(75);
    refreshed(&mut singer.app, 2, 75);
    assert_eq!(singer.out(), "s 2@40");
}

#[test]
fn a_melody_of_one_song_brings_back_its_newest_press() {
    let mut singer = Singer::new(true, "1");
    singer.online().select_target(Some(FOE + 1));
    refreshed(&mut singer.app, 0, 73);
    assert_eq!(singer.out(), "s 1@41");
    singer.starts(73);
    singer.online().select_target(Some(FOE));
    singer.item_goes(Some(73));
    singer.item_done();
    assert_eq!(singer.out(), "s 1@41");
}

#[test]
fn a_song_pressed_right_after_a_stop_makes_way_too() {
    let mut singer = Singer::new(true, "");
    // A hot button with `/stopsong` and `/cast 3`: both go in one frame.
    singer
        .app
        .world_mut()
        .run_system_once(
            |mut chat: ResMut<crate::chat::ChatState>,
             mut online: ResMut<OnlineState>,
             outbox: ResMut<crate::outbox::Outbox>,
             names: Res<crate::spellbook::SpellNames>,
             messages: Res<crate::hud::messages::Messages>,
             settings: Res<crate::ViewerSettings>,
             map: Res<crate::keys::KeyMap>| {
                online.clear_melody();
                assert!(super::stop_song(&online, &outbox));
                assert!(crate::hud::press_gem(
                    crate::hud::GemIntent::Cast(2),
                    (&mut chat, &mut online, &outbox),
                    (&names, &messages, &settings),
                    (&map, None),
                    Instant::now(),
                ));
            },
        )
        .unwrap();
    assert_eq!(singer.out(), "s 3@40");
    singer.starts(75);
    singer.item_goes(Some(75));
    singer.item_done();
    assert_eq!(singer.out(), "s 3@40");
}

#[test]
fn a_song_comes_back_after_an_item_that_fails_or_is_interrupted() {
    // The session refuses the item before anything is sent.
    let mut singer = Singer::new(true, "");
    singer.item_goes(None);
    singer.settled();
    singer.rested();
    assert_eq!(singer.out(), "s 1@40");
    // The server interrupts its cast.
    let mut singer = Singer::new(true, "");
    singer.item_goes(None);
    singer.began(ITEM_SPELL);
    news(
        &mut singer.app,
        WorldEvent::Spell(SpellUpdate::Interrupted {
            caster_id: 12,
            message_id: 439,
            caster_name: None,
        }),
    );
    singer.rested();
    assert_eq!(singer.out(), "s 1@40");
    // Another item took the slot while the song stopped: neither is used.
    let mut singer = Singer::new(true, "");
    singer.click();
    assert_eq!(singer.out(), "s");
    singer.hold(2);
    singer.stopped(None);
    assert_eq!(singer.out(), "");
    singer.later(100);
    assert_eq!(singer.out(), "s 1@40");
}

#[test]
fn what_the_player_does_next_lets_the_song_go() {
    type Does = fn(&mut Singer);
    let cases: [(&str, Does); 5] = [
        // A gem press and `/stopsong` both clear the melody.
        ("a gem or a stop", |singer| singer.online().clear_melody()),
        ("sitting", |singer| singer.posture(PostureState::Sitting)),
        ("ducking and rising", |singer| {
            singer.posture(PostureState::Ducking);
            singer.later(16);
            singer.posture(PostureState::Standing);
        }),
        ("dying", |singer| {
            news(
                &mut singer.app,
                WorldEvent::Death(eq_client_core::Death {
                    spawn_id: 12,
                    killer_id: 0,
                    corpse_id: 12,
                    bind_zone_id: 2,
                    corpse_name: None,
                }),
            );
        }),
        ("another zone", |singer| {
            let mut bard = crate::hud::tests::caster();
            bard.class = Some(BARD);
            testing::admit(&mut singer.online(), 8, bard);
        }),
    ];
    for (what, does) in cases {
        for using in [false, true] {
            let mut singer = Singer::new(true, "");
            singer.posture(PostureState::Standing);
            singer.click();
            assert_eq!(singer.out(), "s");
            if using {
                singer.stopped(None);
                assert_eq!(singer.out(), "i@40");
                singer.began(ITEM_SPELL);
            }
            does(&mut singer);
            if using {
                singer.ended(ITEM_SPELL);
            } else {
                singer.stopped(None);
            }
            for _ in 0..5 {
                singer.later(100);
            }
            assert_eq!(singer.out(), "", "{what}, item under way: {using}");
        }
    }
}

#[test]
fn a_song_that_cannot_come_back_keeps_the_programs_refusal() {
    // The option off.
    let mut singer = Singer::new(false, "");
    singer.click();
    assert_eq!(singer.out(), "");
    assert_eq!(singer.said(), STOP_SINGING);
    // A song from an item, which no gem brings back.
    let mut singer = Singer::new(true, "");
    singer.singing(Some(99));
    singer.click();
    assert_eq!(singer.out(), "");
    assert_eq!(singer.said(), STOP_SINGING);
    // Seated: singing again would stand the player up.
    let mut singer = Singer::new(true, "");
    singer.posture(PostureState::Sitting);
    singer.click();
    assert_eq!(singer.out(), "");
    assert_eq!(singer.said(), STOP_SINGING);
    // Another cast under way refuses in silence, as the program does.
    let mut singer = Singer::new(true, "");
    singer.began(ITEM_SPELL);
    let before = singer.said();
    singer.click();
    assert_eq!(singer.out(), "");
    assert_eq!(singer.said(), before);
}

#[test]
fn an_item_that_could_not_be_used_leaves_the_song_alone() {
    let mut singer = Singer::new(true, "");
    // Its target left.
    news(&mut singer.app, WorldEvent::Despawn(FOE));
    singer.click_at(Some(FOE));
    singer.later(16);
    assert_eq!(singer.out(), "");
    assert_eq!(
        singer.online().world().casting().singing,
        Some(73),
        "the song goes on"
    );
}

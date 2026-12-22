use super::{Field, Observe, Sight, Value};
use crate::online::{OnlineState, testing as session};
use eq_client_assets::clock::{ClientClock, EQMAC, TITANIUM};
use eq_client_core::{
    Coins, SpawnKind, WorldEvent,
    combat::{ConColor, Consideration},
    targets::TargetState,
};
use eq_client_core::{stamp::Admitted, targets::TargetAnswer};

const PLAYER: u16 = 7;
const TARGET: u16 = 42;

#[test]
fn p99_script_gem_readiness_matches_the_inclusive_early_start_boundary() {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let at = start + Duration::from_secs(4);
    let names = crate::hud::p99_tests::names();
    let mut online = crate::hud::p99_tests::admitted(start, &names);
    crate::hud::p99_tests::completed(&mut online, at, &names);
    for (millis, ready) in [(5999, false), (6000, true), (6001, true)] {
        let sight = Sight {
            world: online.world(),
            spells: Some(&names),
            clock: TITANIUM,
            now: at + Duration::from_millis(millis),
            motion: None,
            chat: None,
            text_mark: 0,
            filters: None,
            pack_lines: [None; 4],
            shown: None,
        };
        assert_eq!(see(&sight, "gem1.ready"), Value::Bool(ready));
        assert_eq!(see(&sight, "gem2.ready"), Value::Bool(true));
        assert_eq!(see(&sight, "gem3.ready"), Value::Bool(ready));
    }
}

/// A field by its name, as the reader gives it.
fn see(sight: &Sight, name: &str) -> Value {
    sight.read(Field::parse(name).unwrap_or_else(|| panic!("{name} is a field")))
}

fn read(online: &OnlineState, name: &str) -> Value {
    read_with(online, name, None, TITANIUM)
}

fn read_with(
    online: &OnlineState,
    name: &str,
    spells: Option<&crate::spellbook::SpellNames>,
    clock: ClientClock,
) -> Value {
    see(
        &Sight {
            motion: None,
            world: online.world(),
            spells,
            clock,
            now: std::time::Instant::now(),
            chat: None,
            text_mark: 0,
            filters: None,
            pack_lines: [None; 4],
            shown: None,
        },
        name,
    )
}

fn read_chat(online: &OnlineState, name: &str, chat: &crate::chat::ChatState) -> Value {
    see(
        &Sight {
            motion: None,
            world: online.world(),
            spells: None,
            clock: TITANIUM,
            now: std::time::Instant::now(),
            chat: Some(chat),
            text_mark: 0,
            filters: None,
            pack_lines: [None; 4],
            shown: None,
        },
        name,
    )
}

fn text(word: &str) -> Value {
    Value::Text(word.into())
}

#[test]
fn melee_queries_are_typed_local_state_and_do_not_invent_an_admission_or_target() {
    let online = OnlineState::new(true);
    let controls = crate::motion::Controls::default();
    let sight = Sight {
        motion: Some(&controls),
        world: online.world(),
        spells: None,
        clock: TITANIUM,
        now: std::time::Instant::now(),
        chat: None,
        text_mark: 0,
        filters: None,
        pack_lines: [None; 4],
        shown: None,
    };
    for (name, expected) in [
        ("melee.state", text("disabled")),
        ("melee.reason", text("inactive")),
        ("melee.facing_owner", text("ordinary")),
        ("melee.motion_proposed", Value::Bool(false)),
        ("melee.target_id", Value::Unknown),
        ("melee.admission_id", Value::Unknown),
    ] {
        assert_eq!(see(&sight, name), expected);
    }
    let absent = Sight {
        motion: None,
        ..sight
    };
    assert_eq!(see(&absent, "melee.state"), Value::Unknown);
}

#[test]
fn pack_fields_read_the_open_options_labels_even_offline() {
    use crate::windows::{Shown, WindowId};
    let online = OnlineState::new(true);
    let mut shown = Shown::default();
    let read_labels = |shown: &Shown, lines| {
        let sight = Sight {
            world: online.world(),
            spells: None,
            clock: TITANIUM,
            now: std::time::Instant::now(),
            motion: None,
            chat: None,
            text_mark: 0,
            filters: None,
            shown: Some(shown),
            pack_lines: lines,
        };
        [
            "packs.title",
            "packs.name",
            "packs.priority",
            "packs.status",
        ]
        .map(|name| see(&sight, name))
    };
    let labels = [
        "Map packs  1/2  Installed",
        "A.4",
        "Active off     Draft 1/2",
        "",
    ];
    let unknown = || std::array::from_fn(|_| Value::Unknown);
    assert_eq!(read_labels(&shown, labels.map(Some)), unknown());
    shown.open(WindowId::Options);
    assert_eq!(read_labels(&shown, [None; 4]), unknown());
    assert_eq!(read_labels(&shown, labels.map(Some)), labels.map(text));
    shown.hide(WindowId::Options, true);
    assert_eq!(read_labels(&shown, labels.map(Some)), unknown());
}

#[test]
fn filter_fields_read_what_the_filters_page_shows() {
    use eq_client_core::filters::{FilterCategory, FilterMode};
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(PLAYER));
    let mut filters = eq_client_core::chat_filters::ChatFilters::default();
    filters.set(FilterCategory::Ooc, FilterMode::Hide);
    filters.set(FilterCategory::BardSongs, FilterMode::GroupOnly);
    let read = |name: &str, filters| {
        see(
            &Sight {
                motion: None,
                world: online.world(),
                spells: None,
                clock: TITANIUM,
                now: std::time::Instant::now(),
                chat: None,
                text_mark: 0,
                filters,
                pack_lines: [None; 4],
                shown: None,
            },
            name,
        )
    };
    assert_eq!(read("filter.ooc", Some(&filters)), text("hide"));
    assert_eq!(read("filter.bard_songs", Some(&filters)), text("group"));
    assert_eq!(read("filter.shouts", Some(&filters)), text("show"));
    // The bad-word filter starts on, as the original's does.
    assert_eq!(read("filter.bad_words", Some(&filters)), text("hide"));
    assert_eq!(read("filter.ooc", None), Value::Unknown);
}

#[test]
fn player_fields_read_what_the_hud_loc_and_purse_show() {
    let mut online = OnlineState::new(true);
    // Before admission each is unknown, as the existing fields are.
    for name in ["player.hp_percent", "player.posture", "player.platinum"] {
        assert_eq!(read(&online, name), Value::Unknown, "{name}");
    }
    let mut player = session::player(PLAYER);
    player.hp_percent = Some(64);
    player.position.x = 12.4;
    player.position.y = -300.6;
    player.position.z = 3.5;
    session::admit(&mut online, 1, player);
    assert_eq!(read(&online, "player.hp_percent"), Value::Int(64));
    assert_eq!(read(&online, "player.loc_x"), Value::Int(12));
    assert_eq!(read(&online, "player.loc_y"), Value::Int(-301));
    assert_eq!(read(&online, "player.loc_z"), Value::Int(4));
    assert_eq!(read(&online, "player.casting"), Value::Bool(false));
    assert_eq!(read(&online, "player.stunned"), Value::Bool(false));
    // No purse or experience reported yet: unknown, never zero.
    assert_eq!(read(&online, "player.gold"), Value::Unknown);
    assert_eq!(read(&online, "player.exp_percent"), Value::Unknown);
    session::news(
        &mut online,
        [
            WorldEvent::Posture {
                spawn_id: PLAYER,
                posture: eq_client_core::PostureState::Sitting,
            },
            WorldEvent::Coins(Coins {
                platinum: 3,
                gold: 2,
                silver: 1,
                copper: 9,
            }),
            WorldEvent::Experience(165),
        ],
    );
    assert_eq!(read(&online, "player.posture"), text("sitting"));
    assert_eq!(read(&online, "player.platinum"), Value::Int(3));
    assert_eq!(read(&online, "player.gold"), Value::Int(2));
    assert_eq!(read(&online, "player.silver"), Value::Int(1));
    assert_eq!(read(&online, "player.copper"), Value::Int(9));
    // 165 of 330 is half the bar.
    assert_eq!(read(&online, "player.exp_percent"), Value::Int(50));
}

#[test]
fn target_fields_read_its_window_and_a_consider() {
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(PLAYER));
    let mut spawn = session::pet(TARGET, 99);
    spawn.kind = SpawnKind::Npc;
    spawn.pet_owner = None;
    session::spawn_entry(&mut online, TARGET, spawn);
    // No target: unknown.
    assert_eq!(read(&online, "target.hp_percent"), Value::Unknown);
    // The server's answer to a selection, as the target window takes it.
    session::news(
        &mut online,
        [WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: TargetAnswer::Changed {
                request_id: 0,
                state: TargetState {
                    revision: 1,
                    spawn_id: Some(TARGET),
                    available: true,
                },
            },
        })],
    );
    session::news(
        &mut online,
        [WorldEvent::HealthPercent {
            spawn_id: TARGET,
            percent: 30,
        }],
    );
    assert_eq!(read(&online, "target.hp_percent"), Value::Int(30));
    assert_eq!(read(&online, "target.kind"), text("npc"));
    // Its con is unknown until the player considers it.
    assert_eq!(read(&online, "target.con"), Value::Unknown);
    session::news(
        &mut online,
        [WorldEvent::Consideration(Consideration {
            target_id: TARGET,
            faction: 5,
            color: ConColor::Red,
            hit_points: None,
        })],
    );
    assert!(matches!(read(&online, "target.con"), Value::Text(_)));
}

#[test]
fn pet_fields_read_the_pet_window() {
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(PLAYER));
    assert_eq!(read(&online, "pet.present"), Value::Bool(false));
    assert_eq!(read(&online, "pet.name"), Value::Unknown);
    assert_eq!(read(&online, "pet.hp_percent"), Value::Unknown);
    session::spawn_entry(&mut online, TARGET, session::pet(TARGET, PLAYER));
    session::news(
        &mut online,
        [WorldEvent::HealthPercent {
            spawn_id: TARGET,
            percent: 80,
        }],
    );
    assert_eq!(read(&online, "pet.present"), Value::Bool(true));
    assert!(matches!(read(&online, "pet.name"), Value::Text(_)));
    assert_eq!(read(&online, "pet.hp_percent"), Value::Int(80));
}

#[test]
fn each_field_is_stale_in_a_retained_admission() {
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(PLAYER));
    // A dropped connection keeps the admission, so its fields are stale.
    session::connect(&mut online, false);
    for name in [
        "player.hp_percent",
        "player.posture",
        "player.casting",
        "player.loc_x",
        "player.exp_percent",
        "player.copper",
        "target.con",
        "pet.present",
        "gem1.spell",
        "gem1.ready",
        "time.hour",
    ] {
        assert_eq!(read(&online, name), Value::Stale, "{name}");
    }
}

#[test]
fn gem_fields_read_the_gem_bar() {
    let mut online = OnlineState::new(true);
    let mut player = session::player(PLAYER);
    player.memorized_spells[0] = Some(202);
    session::admit(&mut online, 1, player);
    let names = crate::spellbook::SpellNames::default();
    assert_eq!(
        read_with(&online, "gem1.spell", Some(&names), TITANIUM),
        text("Spell 202")
    );
    // Without the installation's spell names the gem's name is unknown.
    assert_eq!(read(&online, "gem1.spell"), Value::Unknown);
    assert_eq!(read(&online, "gem1.ready"), Value::Bool(true));
    // An empty gem has no spell and is never lit.
    assert_eq!(read(&online, "gem8.spell"), Value::Unknown);
    assert_eq!(read(&online, "gem8.ready"), Value::Bool(false));
}

#[test]
fn gem_ready_observes_post_memorize_unknown_timing_and_the_same_local_refresh() {
    struct Catalog;
    impl eq_client_core::world::SpellCatalog for Catalog {
        fn timing(&self, _: u32) -> Option<eq_client_core::world::SpellTiming> {
            Some(eq_client_core::world::SpellTiming {
                recast_ms: 6000,
                recovery_ms: 1500,
            })
        }
        fn instant_effect(&self, _: u32) -> bool {
            false
        }
        fn feigns(&self, _: u32) -> bool {
            false
        }
    }
    let mut online = OnlineState::new(true);
    let mut player = session::player(PLAYER);
    player.memorized_spells[0] = Some(202);
    player.memorized_spells[1] = Some(203);
    session::admit(&mut online, 1, player);
    let now = std::time::Instant::now();
    let confirmation = || {
        WorldEvent::Spell(eq_client_core::SpellUpdate::Slot {
            slot: 0,
            spell_id: 202,
            mode: 1,
        })
    };
    session::news_at(&mut online, [confirmation()], now);
    assert_eq!(read(&online, "gem1.ready"), Value::Unknown);
    online.tick(now, &Catalog);
    assert_eq!(read(&online, "gem1.ready"), Value::Bool(false));
    assert_eq!(read(&online, "gem2.ready"), Value::Bool(true));
    session::news_at(
        &mut online,
        [confirmation()],
        now.checked_sub(std::time::Duration::from_secs(8)).unwrap(),
    );
    online.tick(now, &Catalog);
    assert_eq!(read(&online, "gem1.ready"), Value::Bool(true));
}

#[test]
fn time_fields_read_what_time_tells() {
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(PLAYER));
    assert_eq!(read(&online, "time.hour"), Value::Unknown);
    session::news(
        &mut online,
        [WorldEvent::TimeOfDay(eq_client_core::clock::GameTime {
            hour: 12,
            minute: 30,
            day: 3,
            month: 2,
            year: 3200,
        })],
    );
    // The Mac client names the calendar's hour 12 as 1 PM, Titanium as 12.
    assert_eq!(read(&online, "time.hour"), Value::Int(12));
    assert_eq!(read_with(&online, "time.hour", None, EQMAC), Value::Int(13));
    assert_eq!(read(&online, "time.day"), Value::Int(3));
    assert_eq!(read(&online, "time.month"), Value::Int(2));
    assert_eq!(read(&online, "time.year"), Value::Int(3200));
    // Where `/time` says the time can't be told, a script can't read it.
    session::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: eq_client_core::Capability::ALL.to_vec(),
            choices: Vec::new(),
            session_id: 1,
            zone: "potimea".into(),
            player: Box::new(session::player(PLAYER)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    assert_eq!(read(&online, "time.hour"), Value::Unknown);
    assert_eq!(read(&online, "time.minute"), Value::Unknown);
}

fn tell(sender: &str, text: &str) -> eq_client_core::chat::ChatLine {
    use eq_client_core::chat::{ChannelName, ChatLine, Message, Source};
    ChatLine {
        channel: ChannelName::Tell,
        message_type: None,
        tongue: None,
        sender: Some(sender.into()),
        target: None,
        message: Message {
            message: None,
            message_hex: None,
            text: text.into(),
            item_links: Vec::new(),
        },
        source: Source::Server,
    }
}

#[test]
fn group_fields_read_the_group_window() {
    use eq_client_core::group::GroupUpdate;
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(PLAYER));
    assert_eq!(read(&online, "group.present"), Value::Bool(false));
    assert_eq!(read(&online, "group.count"), Value::Int(0));
    assert_eq!(read(&online, "group.member1.name"), Value::Unknown);
    let mut friend = session::pet(TARGET, 99);
    friend.kind = SpawnKind::Player;
    friend.pet_owner = None;
    friend.name = "Friend".into();
    session::spawn_entry(&mut online, TARGET, friend);
    session::news(
        &mut online,
        [
            WorldEvent::Group(GroupUpdate::Members {
                leader: "Friend".into(),
                members: vec!["Friend".into(), "Faraway".into()],
            }),
            WorldEvent::HealthPercent {
                spawn_id: TARGET,
                percent: 64,
            },
        ],
    );
    assert_eq!(read(&online, "group.present"), Value::Bool(true));
    assert_eq!(read(&online, "group.count"), Value::Int(2));
    assert_eq!(read(&online, "group.member1.name"), text("Friend"));
    assert_eq!(read(&online, "group.member1.hp_percent"), Value::Int(64));
    // A member out of view has a name but no health bar.
    assert_eq!(read(&online, "group.member2.name"), text("Faraway"));
    assert_eq!(read(&online, "group.member2.hp_percent"), Value::Unknown);
    assert_eq!(read(&online, "group.member3.name"), Value::Unknown);
}

#[test]
fn buff_fields_read_the_effects_window_in_its_order() {
    use eq_client_core::Buff;
    let buff = |spell_id| Buff {
        spell_id,
        caster_level: 1,
        effect_type: 2,
        bard_modifier: 10,
        duration_ticks: 30,
        counters: 0,
        caster_id: u32::from(PLAYER),
    };
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(PLAYER));
    // Before the server lists the player's buffs, there is no count.
    let names = crate::spellbook::SpellNames::default();
    assert_eq!(read(&online, "buffs.count"), Value::Unknown);
    session::buffs(
        &mut online,
        std::collections::BTreeMap::from([(0, buff(202)), (3, buff(278))]),
    );
    assert_eq!(read(&online, "buffs.count"), Value::Int(2));
    // The window's icons in order: a hole in the slots is not a buff.
    assert_eq!(
        read_with(&online, "buff1.spell", Some(&names), TITANIUM),
        text("Spell 202")
    );
    assert_eq!(
        read_with(&online, "buff2.spell", Some(&names), TITANIUM),
        text("Spell 278")
    );
    assert_eq!(
        read_with(&online, "buff3.spell", Some(&names), TITANIUM),
        Value::Unknown
    );
    assert_eq!(read(&online, "buff1.spell"), Value::Unknown);
}

#[test]
fn tell_fields_read_the_last_tell_the_chat_window_shows() {
    use eq_client_core::chat::ChannelName;
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(PLAYER));
    let mut chat = crate::chat::ChatState::default();
    assert_eq!(read_chat(&online, "chat.last_tell", &chat), Value::Unknown);
    chat.history.push(tell("Friend", "first words"));
    chat.history.push(tell("Other", "later words"));
    // A say is no tell, and the echo of the player's own tell is not one
    // sent to them.
    let mut say = tell("Third", "said aloud");
    say.channel = ChannelName::Say;
    chat.history.push(say);
    let mut echo = tell("Third", "sent away");
    echo.channel = ChannelName::TellEcho;
    chat.history.push(echo);
    assert_eq!(
        read_chat(&online, "chat.last_tell", &chat),
        text("later words")
    );
    assert_eq!(
        read_chat(&online, "chat.last_tell_from", &chat),
        text("Other")
    );
}

#[test]
fn inventory_fields_read_the_inventory_and_bag_windows() {
    use super::super::language::Place;
    use crate::windows::{Shown, WindowId};
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(PLAYER));
    let mut shown = Shown::default();
    let sight = |online: &OnlineState, shown: &Shown, field: Field| {
        Sight {
            motion: None,
            world: online.world(),
            spells: None,
            clock: TITANIUM,
            now: std::time::Instant::now(),
            chat: None,
            text_mark: 0,
            filters: None,
            pack_lines: [None; 4],
            shown: Some(shown),
        }
        .read(field)
    };
    let cell = |pack, cell| Place {
        pack,
        cell: Some(cell),
    };
    let pack = |pack| Place { pack, cell: None };
    // Before the server's inventory arrives, nothing is known.
    assert_eq!(
        sight(&online, &shown, Field::ItemCount(cell(0, 0))),
        Value::Unknown
    );
    // The preview's inventory: a backpack of 8 in pack 1 with 20 rations
    // in its first cell, a satchel of 10 in pack 2 and a lantern on the
    // cursor.
    session::inventory(
        &mut online,
        InventoryUpdate::Snapshot(crate::preview::items()),
    );
    for (field, value) in [
        (Field::ItemName(cell(0, 0)), text("Preview rations")),
        (Field::ItemCount(cell(0, 0)), Value::Int(20)),
        (Field::ItemCount(cell(0, 2)), Value::Int(0)),
        (Field::ItemName(cell(0, 2)), text("")),
        (Field::ItemName(pack(0)), text("Preview backpack")),
        (Field::ItemCount(pack(0)), Value::Int(1)),
        (Field::ItemCount(cell(1, 0)), Value::Int(50)),
        (Field::IsBag(0), Value::Bool(true)),
        (Field::IsBag(2), Value::Bool(false)),
        (Field::BagSize(0), Value::Int(8)),
        (Field::BagSize(1), Value::Int(10)),
        (Field::BagSize(2), Value::Int(0)),
        (Field::BagOpen(0), Value::Bool(false)),
        (Field::BagOpen(2), Value::Bool(false)),
        (Field::CursorName, text("Preview lantern")),
        (Field::CursorCount, Value::Int(1)),
        (Field::InventoryOpen, Value::Bool(false)),
    ] {
        assert_eq!(sight(&online, &shown, field), value, "{field:?}");
    }
    shown.open(WindowId::Inventory);
    shown.open(WindowId::Bag(22));
    // A pack with no bag has no bag window, whatever is listed open.
    shown.open(WindowId::Bag(24));
    assert_eq!(
        sight(&online, &shown, Field::InventoryOpen),
        Value::Bool(true)
    );
    assert_eq!(sight(&online, &shown, Field::BagOpen(0)), Value::Bool(true));
    assert_eq!(
        sight(&online, &shown, Field::BagOpen(1)),
        Value::Bool(false)
    );
    assert_eq!(
        sight(&online, &shown, Field::BagOpen(2)),
        Value::Bool(false)
    );
    // An empty cursor holds nothing.
    let without_cursor = crate::preview::items()
        .into_iter()
        .filter(|item| item.slot != InventorySlot::CURSOR)
        .collect();
    session::inventory(&mut online, InventoryUpdate::Snapshot(without_cursor));
    assert_eq!(sight(&online, &shown, Field::CursorCount), Value::Int(0));
    assert_eq!(sight(&online, &shown, Field::CursorName), text(""));
}

#[test]
fn target_distance_and_motion_read_its_last_reported_place() {
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(PLAYER));
    let mut spawn = session::pet(TARGET, 99);
    spawn.kind = SpawnKind::Npc;
    spawn.pet_owner = None;
    // 30 north, 40 east and 0 up from the player at the origin: 50 away.
    spawn.position.x = 30.0;
    spawn.position.y = 40.0;
    spawn.velocity = [0.0, 2.5, 0.0];
    session::spawn_entry(&mut online, TARGET, spawn);
    assert_eq!(read(&online, "target.distance"), Value::Unknown);
    assert_eq!(read(&online, "target.moving"), Value::Unknown);
    session::news(
        &mut online,
        [WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: TargetAnswer::Changed {
                request_id: 0,
                state: TargetState {
                    revision: 1,
                    spawn_id: Some(TARGET),
                    available: true,
                },
            },
        })],
    );
    assert_eq!(read(&online, "target.distance"), Value::Int(50));
    assert_eq!(read(&online, "target.moving"), Value::Bool(true));
    // A server that sends no velocity moves its spawns on their forward
    // input alone; with neither, the target stands still.
    let still = |online: &mut OnlineState, forward: f32| {
        let mut position = online.world().spawn(TARGET).unwrap().state.position;
        position.x += 1.0;
        session::news(
            online,
            [WorldEvent::Position {
                spawn_id: TARGET,
                position,
                velocity: [0.0; 3],
                forward,
                turn: 0.0,
            }],
        );
    };
    still(&mut online, 0.5);
    assert_eq!(read(&online, "target.moving"), Value::Bool(true));
    still(&mut online, 0.0);
    assert_eq!(read(&online, "target.moving"), Value::Bool(false));
}

#[test]
fn chat_lines_count_for_seen_text_only_past_the_mark() {
    use eq_client_core::chat::ChannelName;
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(PLAYER));
    let mut chat = crate::chat::ChatState::default();
    assert_eq!(read_chat(&online, "chat.last", &chat), text(""));
    let mut line = tell("", "A gnoll's feet adhere to the ground.");
    line.channel = ChannelName::Say;
    line.sender = None;
    chat.history.push(line.clone());
    let mark = chat.history.revision();
    line.message.text = "Your Root spell has worn off.".into();
    chat.history.push(line);
    assert_eq!(
        read_chat(&online, "chat.last", &chat),
        text("Your Root spell has worn off.")
    );
    let seen = |mark: u64, words: &str| {
        Sight {
            motion: None,
            world: online.world(),
            spells: None,
            clock: TITANIUM,
            now: std::time::Instant::now(),
            chat: Some(&chat),
            text_mark: mark,
            filters: None,
            pack_lines: [None; 4],
            shown: None,
        }
        .seen_text(words)
    };
    // Case is ignored; a line at or before the mark is old news.
    assert_eq!(seen(0, "ADHERE to the ground"), Value::Bool(true));
    assert_eq!(seen(mark, "adhere to the ground"), Value::Bool(false));
    assert_eq!(seen(mark, "worn off"), Value::Bool(true));
    assert!(super::seen_since(&chat, mark, "worn off"));
    assert!(!super::seen_since(
        &chat,
        chat.history.revision(),
        "worn off"
    ));
}

#[test]
fn task_fields_read_the_offer_and_the_journal_in_their_windows_order() {
    use crate::skinned::{
        task_journal_tests::{TASK, described, quest},
        task_offer_tests::offered,
    };
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 5, session::player(PLAYER));
    assert_eq!(read(&online, "task_offer.count"), Value::Int(0));
    assert_eq!(read(&online, "task_offer.generation"), Value::Unknown);
    assert_eq!(read(&online, "journal.count"), Value::Int(0));
    session::news(
        &mut online,
        [
            offered(5, 4, &[1000, 1001]),
            described(1, quest(0), "Zebra", false),
            described(2, quest(1), "Apple", false),
            described(3, TASK, "Work", false),
        ],
    );
    for (name, value) in [
        ("task_offer.count", Value::Int(2)),
        ("task_offer.generation", Value::Int(4)),
        ("task_offer1.id", Value::Int(1000)),
        ("task_offer2.title", Value::Text("Task 1001".into())),
        // The first shows a word for its time, the second its seconds.
        ("task_offer1.duration", Value::Unknown),
        ("task_offer2.duration", Value::Int(3_725)),
        ("task_offer3.id", Value::Unknown),
        ("journal.count", Value::Int(3)),
        ("journal1.title", Value::Text("Work".into())),
        ("journal2.title", Value::Text("Apple".into())),
        ("journal3.id", Value::Int(1001)),
        ("journal1.time_left", Value::Unknown),
        ("journal4.id", Value::Unknown),
    ] {
        assert_eq!(read(&online, name), value, "{name}");
    }
}

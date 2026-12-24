mod admission_boundary;
mod alternate_advancement;
mod bandoliers;
mod banker;
mod bazaar;
mod boats;
mod buff_cancellation;
mod buff_order;
mod carriers;
mod cast_begin;
mod casting;
mod command_gate;
mod gem_readiness;
mod guild_roster;
mod guild_status;
mod levels;
mod loot_requests;
mod merchant_limits;
mod own_stun;
mod own_unconscious;
mod p99_gems;
mod pet_buffs;
mod qol;
mod sacrifice;
mod services;
mod spell_impact;
mod spell_scribe;
mod stealth;
mod target_end;
mod targeting;
mod task_journal;
mod task_offers;
mod trade_requests;
mod wear;
mod weather;
mod zone_line_zones;

use super::*;
use crate::ZoneOffer;
use crate::confirmations::ConsentOffer;
use eq_network_game::abilities::AbilityAnswer;
use eq_network_game::books::ReadAnswer;
use eq_network_game::chat::ChatAnswer;
use eq_network_game::combat::CombatAnswer;
use eq_network_game::confirmations::OfferAnswer;
use eq_network_game::control::ControlAnswer;
use eq_network_game::corpses::CorpseAnswer;
use eq_network_game::exchange::TradeAnswer;
use eq_network_game::food::FoodAnswer;
use eq_network_game::group::GroupAnswer;
use eq_network_game::hazards::HazardAnswer;
use eq_network_game::inspection::InspectionAnswer;
use eq_network_game::inventory::InventoryAnswer;
use eq_network_game::knights::KnightAnswer;
use eq_network_game::listing::ListingAnswer;
use eq_network_game::merchant::MerchantAnswer;
use eq_network_game::money::CoinAnswer;
use eq_network_game::movement::MotionAnswer;
use eq_network_game::objects::ObjectAnswer;
use eq_network_game::pets::PetAnswer;
use eq_network_game::poisons::PoisoningAnswer;
use eq_network_game::popups::PopupAnswer;
use eq_network_game::spells::CastAnswer;
use eq_network_game::tradeskills::CombineAnswer;
use eq_network_game::training::TrainingAnswer;
use eq_network_game::vision::SightAnswer;
use eq_network_game::zoning::ZoningAnswer;
use eq_network_game::{stamp::Admitted, targets::TargetAnswer};
mod inventory_moves;
mod local_notices;
mod trade_acceptance;
use crate::{
    CampStatus, Coins, SpawnKind, SpellUpdate, WorldPosition, ZoneRejection,
    camp::CampTo,
    combat::ConColor,
    doors::{Door, DoorUpdate},
    ground::ObjectUpdate,
    outfit::Appearance,
};

fn player(spawn_id: u16) -> PlayerState {
    PlayerState {
        name: "Example".into(),
        titanium_environment: None,
        titanium_profile_type: None,
        titanium_profile_expansions: None,
        titanium_aa_game_master: None,
        base_attributes: None,
        deity: None,
        class: Some(1),
        spawn_id,
        race: 1,
        gender: 0,
        level: 1,
        position: WorldPosition::default(),
        mana: 0,
        endurance: Some(0),
        skills: None,
        practice_points: None,
        languages: None,
        intoxication: None,
        disciplines: None,
        spell_refresh_ms: None,
        memorized_spells: [None; 8],
        size: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        hp_percent: Some(100),
        appearance: Appearance::default(),
        listing: crate::listing::Listing::default(),
        name_parts: crate::names::NameParts::default(),
        posture: None,
    }
}

fn spawn(spawn_id: u16) -> SpawnState {
    SpawnState {
        body_type: None,
        class: None,
        spawn_id,
        name: "a_rat".into(),
        kind: SpawnKind::Npc,
        race: 1,
        gender: 0,
        position: WorldPosition::default(),
        velocity: [0.0; 3],
        forward: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        size: 0.0,
        invisible: false,
        appearance: Appearance::default(),
        level: 0,
        listing: crate::listing::Listing::default(),
        name_parts: crate::names::NameParts::default(),
        pet_owner: None,
        hp_percent: None,
        posture: None,
    }
}

fn door(id: u8) -> Door {
    Door {
        id,
        model: "DOOR1".into(),
        position: WorldPosition::default(),
        incline: 0,
        size: 100,
        open_type: 5,
        state_at_spawn: 0,
        invert_state: 0,
        parameter: 0,
        action: None,
    }
}

pub(super) fn game(world: &mut ClientWorld, event: WorldEvent) -> Changes {
    world.apply(&WorldUpdate::Game(event), Instant::now(), &NoSpells)
}

#[test]
fn corpse_auto_consent_keeps_profile_and_submitted_preferences_separate() {
    use crate::corpses::ConsentAudience::{Group, Guild, Raid};
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::CorpseAutoConsent([Some(true), Some(false), None]),
    );
    assert_eq!(world.corpse_auto_consent(Group), Some(true));
    assert_eq!(world.corpse_auto_consent(Raid), Some(false));
    assert_eq!(world.corpse_auto_consent(Guild), None);
    let session_id = world.session_id().unwrap();
    let sent = |session_id| {
        WorldEvent::CorpseAnswer(Admitted {
            session_id,
            event: CorpseAnswer::AutoConsentSent {
                audience: Group,
                enabled: false,
            },
        })
    };
    assert!(game(&mut world, sent(session_id + 1)).ignored());
    assert_eq!(world.requested_auto_consent(Group), None);
    let change = game(&mut world, sent(session_id));
    assert!(matches!(
        change.notices.as_slice(),
        [Notice::CorpseAutoConsentRequested {
            audience: Group,
            enabled: false
        }]
    ));
    assert_eq!(world.corpse_auto_consent(Group), Some(true));
    assert_eq!(world.requested_auto_consent(Group), Some(false));
    game(
        &mut world,
        WorldEvent::CorpseAutoConsent([Some(false), None, None]),
    );
    assert_eq!(world.corpse_auto_consent(Group), Some(false));
    assert_eq!(world.requested_auto_consent(Group), None);
}

#[test]
fn find_pc_geometry_belongs_only_to_the_active_admission() {
    use crate::{raid::find_pc::Geometry, stamp::Admitted};
    let mut world = admitted();
    let reply = |session_id| {
        WorldEvent::FindGeometry(Admitted {
            session_id,
            event: Geometry::NoPath,
        })
    };
    let before = world.player().map(|player| player.position);
    let current = game(&mut world, reply(1));
    assert_eq!(
        current.find_geometry,
        Some(Admitted {
            session_id: 1,
            event: Geometry::NoPath
        })
    );
    assert_eq!(world.player().map(|player| player.position), before);
    let stale = game(&mut world, reply(2));
    assert!(stale.ignored() && stale.find_geometry.is_none());
    connection(&mut world, false, true);
    let late = game(&mut world, reply(1));
    assert!(late.ignored() && late.find_geometry.is_none());
}

#[test]
fn a_same_zone_relocation_requires_the_current_character_and_admission() {
    let mut world = admitted();
    let destination = WorldPosition {
        x: 14.0,
        y: -25.0,
        z: 4.0,
        heading: 90.0,
    };
    let relocation = |session_id, spawn_id| {
        WorldEvent::SameZoneRelocated(crate::SameZoneRelocation {
            session_id,
            spawn_id,
            position: destination,
        })
    };
    assert!(world.last_same_zone_relocation().is_none());
    assert!(game(&mut world, relocation(2, 9)).ignored());
    assert!(game(&mut world, relocation(1, 7)).ignored());

    let moved = game(&mut world, relocation(1, 9));
    assert_eq!(moved.placed, Some(destination));
    assert!(moved.same_zone_relocation);
    assert_eq!(world.player().unwrap().position, destination);
    assert!(matches!(world.last_same_zone_relocation(), Some((1, _))));
    game(&mut world, entered(2));
    assert!(world.last_same_zone_relocation().is_none());
}

#[test]
fn a_local_pad_does_not_settle_a_wait_for_received_relocation() {
    let mut world = admitted();
    let entry = world.player().unwrap().position;
    let landing = WorldPosition { x: 30.0, ..entry };
    let crossing = crate::LocalPadCrossing {
        revision: 1,
        session_id: 1,
        spawn_id: 9,
        entry,
        landing,
    };
    let stale = crate::LocalPadCrossing {
        session_id: 2,
        ..crossing
    };
    assert!(game(&mut world, WorldEvent::LocalPadCrossed(stale)).ignored());
    let changes = game(&mut world, WorldEvent::LocalPadCrossed(crossing));
    assert_eq!(changes.local_pad, Some(crossing));
    assert!(changes.placed.is_none());
    assert_eq!(world.player().unwrap().position, landing);
    assert_eq!(world.last_local_pad(), Some(crossing));
    assert!(world.last_same_zone_relocation().is_none());
    assert!(game(&mut world, WorldEvent::LocalPadCrossed(crossing)).ignored());
    game(&mut world, entered(2));
    assert!(world.last_local_pad().is_none());
}

#[test]
fn discipline_and_linked_reuse_are_separate_and_reset_on_admission() {
    use crate::disciplines::{Active, Reuse};
    use std::time::Duration;

    let mut world = admitted();
    let now = Instant::now();
    let apply =
        |world: &mut ClientWorld, event| world.apply(&WorldUpdate::Game(event), now, &NoSpells);
    apply(
        &mut world,
        WorldEvent::DisciplineReuse(Reuse {
            timer: 1,
            remaining: Duration::from_secs(20),
        }),
    );
    apply(
        &mut world,
        WorldEvent::LinkedReuse(Reuse {
            timer: 1,
            remaining: Duration::from_secs(42),
        }),
    );
    assert_eq!(
        world.casting().discipline_wait(1, now),
        Some(Duration::from_secs(20))
    );
    assert_eq!(
        world.casting().gem_wait(0, 300, Some(1), now),
        Some(Duration::from_secs(42))
    );
    assert_eq!(
        world.casting().gem_wait(0, 300, Some(2), now),
        Some(Duration::ZERO)
    );
    assert_eq!(world.casting().active_discipline(), Active::Unknown);
    apply(
        &mut world,
        WorldEvent::DisciplineReuse(Reuse {
            timer: 1,
            remaining: Duration::ZERO,
        }),
    );
    assert_eq!(
        world.casting().discipline_wait(1, now),
        Some(Duration::ZERO)
    );
    assert_eq!(
        world.casting().linked_wait(1, now),
        Some(Duration::from_secs(42))
    );
    apply(&mut world, entered(2));
    assert_eq!(world.casting().discipline_wait(1, now), None);
    assert_eq!(world.casting().linked_wait(1, now), None);
}

#[test]
fn only_the_admitted_discipline_slot_can_report_an_active_effect() {
    use crate::disciplines::{Active, TITANIUM_BUFF_SLOT};

    let mut world = admitted();
    game(&mut world, WorldEvent::BuffSnapshot(vec![Some(buff(42))]));
    let update = |entity_id, slot, spell_id, present: bool| {
        WorldEvent::Buff(crate::BuffUpdate {
            applies: eq_network_game::buffs::Applies::Received,
            record_type: 0,
            entity_id,
            slot,
            spell_id,
            buff: present.then(|| crate::Buff {
                spell_id,
                ..buff(3)
            }),
        })
    };
    game(&mut world, update(8, TITANIUM_BUFF_SLOT, 4499, true));
    game(&mut world, update(9, 3, 4499, true));
    assert_eq!(world.casting().active_discipline(), Active::Unknown);

    game(&mut world, update(9, TITANIUM_BUFF_SLOT, u32::MAX, false));
    assert_eq!(world.casting().active_discipline(), Active::Unknown);
    game(&mut world, update(9, TITANIUM_BUFF_SLOT, 4499, true));
    game(&mut world, update(9, TITANIUM_BUFF_SLOT, 4503, false));
    game(&mut world, update(9, TITANIUM_BUFF_SLOT, u32::MAX, false));
    assert_eq!(world.casting().active_discipline(), Active::Titanium(4499));
    game(&mut world, update(9, TITANIUM_BUFF_SLOT, 4499, false));
    assert_eq!(world.casting().active_discipline(), Active::Inactive);
    game(&mut world, update(9, TITANIUM_BUFF_SLOT, 4503, true));
    assert_eq!(
        world.buffs().slots().unwrap()[&TITANIUM_BUFF_SLOT].spell_id,
        4503
    );
    let WorldEvent::Buff(mut empty) = update(9, TITANIUM_BUFF_SLOT, u32::MAX, false) else {
        unreachable!();
    };
    empty.applies = eq_network_game::buffs::Applies::BySlot;
    game(&mut world, WorldEvent::Buff(empty));
    assert_eq!(world.casting().active_discipline(), Active::Inactive);
    assert!(
        !world
            .buffs()
            .slots()
            .unwrap()
            .contains_key(&TITANIUM_BUFF_SLOT)
    );
    assert_eq!(world.buffs().slots().unwrap()[&0].spell_id, 42);
}

#[test]
fn knight_reuse_belongs_to_the_current_admission() {
    use crate::knights::ReuseSource::{LocalEstimate, Profile};
    use std::time::Duration;

    let mut world = admitted();
    let now = Instant::now();
    let apply = |world: &mut ClientWorld, session_id, remaining, source| {
        world.apply(
            &WorldUpdate::Game(WorldEvent::KnightAnswer(Admitted {
                session_id,
                event: KnightAnswer::Reuse { remaining, source },
            })),
            now,
            &NoSpells,
        )
    };
    assert_eq!(world.casting().knight_wait(now), None);
    assert!(apply(&mut world, 2, Duration::from_secs(30), LocalEstimate).ignored());
    assert_eq!(world.casting().knight_wait(now), None);
    apply(&mut world, 1, Duration::from_mins(72), LocalEstimate);
    assert_eq!(world.casting().knight_reuse_source(), Some(LocalEstimate));
    apply(&mut world, 1, Duration::MAX, Profile);
    assert_eq!(world.casting().knight_reuse_source(), Some(LocalEstimate));
    assert_eq!(
        world.casting().knight_wait(now),
        Some(Duration::from_mins(72))
    );
    apply(&mut world, 1, Duration::from_secs(30), Profile);
    assert_eq!(world.casting().knight_reuse_source(), Some(Profile));
    assert_eq!(
        world.casting().knight_wait(now),
        Some(Duration::from_secs(30))
    );
    game(&mut world, entered(2));
    assert_eq!(world.casting().knight_wait(now), None);
}

#[test]
fn combat_submission_and_refusal_do_not_fabricate_server_results() {
    use crate::combat::{CombatRequest, CombatRequestStatus};
    let mut world = admitted();
    let original_player = world.player().cloned();
    let original_target = *world.target();
    for request in [
        CombatRequest::AutoAttack { enabled: true },
        CombatRequest::AutoAttack { enabled: false },
        CombatRequest::Consider { target_id: 5 },
    ] {
        let sent = game(
            &mut world,
            WorldEvent::CombatAnswer(Admitted {
                session_id: 1,
                event: CombatAnswer::Request {
                    request,
                    status: CombatRequestStatus::Sent,
                },
            }),
        );
        assert_eq!(sent.notices, []);
        assert_eq!(sent.replies, []);
        assert!(sent.reset.is_none());
        let refused = game(
            &mut world,
            WorldEvent::CombatAnswer(Admitted {
                session_id: 1,
                event: CombatAnswer::Request {
                    request,
                    status: CombatRequestStatus::Refused("Synthetic refusal".into()),
                },
            }),
        );
        assert_eq!(
            refused.notices,
            [Notice::CombatRefused("Synthetic refusal".into())]
        );
        assert_eq!(refused.replies, []);
        assert!(refused.reset.is_none());
        let stale = game(
            &mut world,
            WorldEvent::CombatAnswer(Admitted {
                session_id: 2,
                event: CombatAnswer::Request {
                    request,
                    status: CombatRequestStatus::Refused("Old request".into()),
                },
            }),
        );
        assert!(stale.ignored());
        assert_eq!(stale.notices, []);
    }
    assert_eq!(world.player(), original_player.as_ref());
    assert_eq!(*world.target(), original_target);
}

fn connection(world: &mut ClientWorld, connected: bool, terminal: bool) -> Changes {
    world.apply(
        &WorldUpdate::Connection(match (connected, terminal) {
            (true, _) => Link::Connected,
            (false, true) => Link::Ended,
            (false, false) => Link::Entering,
        }),
        Instant::now(),
        &NoSpells,
    )
}

pub(super) fn entered(session_id: u64) -> WorldEvent {
    entered_on(crate::GameDialect::Titanium, session_id)
}

/// Player 9's entry to a world of this generation.
fn entered_on(generation: crate::GameDialect, session_id: u64) -> WorldEvent {
    WorldEvent::Entered {
        capabilities: Vec::new(),
        choices: Vec::new(),
        session_id,
        zone: "qeytoqrg".into(),
        player: Box::new(player(9)),
        far_clip: None,
        server: crate::generations::stand_in(generation),
        zone_id: 0,
    }
}

/// Player 9 admitted in session 1, with a rat (5), a door (3) and a ground
/// item in the zone.
pub(super) fn admitted() -> ClientWorld {
    let mut world = ClientWorld::default();
    game(&mut world, entered(1));
    connection(&mut world, true, false);
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    game(
        &mut world,
        WorldEvent::Doors(DoorUpdate::Spawn(vec![door(3)])),
    );
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Spawn(crate::ground::GroundObject {
            drop_id: 7,
            model: "IT63_ACTORDEF".into(),
            position: WorldPosition::default(),
            object_type: 0,
        })),
    );
    world
}

#[test]
fn decoded_camera_shake_is_visual_news_only_in_an_admitted_titanium_zone() {
    let mut packet = 300u32.to_le_bytes().to_vec();
    packet.extend_from_slice(&4.0f32.to_le_bytes());
    let event = eq_network_game::world::titanium_update(0x0937, &packet)
        .unwrap()
        .unwrap();
    for generation in [
        crate::GameDialect::Titanium,
        crate::GameDialect::EqMac,
        crate::GameDialect::Rof2,
    ] {
        let mut world = admitted();
        world.carry_as(generation);
        let player = world.player().cloned();
        let changes = game(&mut world, event.clone());
        assert_eq!(world.player(), player.as_ref());
        let expected = match generation {
            crate::GameDialect::Titanium => Some((std::time::Duration::from_millis(300), 4.0)),
            crate::GameDialect::EqMac | crate::GameDialect::Rof2 => None,
        };
        assert_eq!(changes.camera_shake, expected);
        connection(&mut world, false, true);
        assert_eq!(game(&mut world, event.clone()).camera_shake, None);
    }
}

#[test]
fn a_sound_the_server_names_is_sound_news() {
    use crate::effects::{Cue, Effect};
    let mut world = admitted();
    let file = Cue::File("quests/Plain.wav".into());
    let sound = |cue: &Cue| WorldEvent::Effect(Effect::Sound(cue.clone()));
    assert_eq!(game(&mut world, sound(&file)).sounds, [file]);
    assert_eq!(
        game(&mut world, sound(&Cue::Number(12))).sounds,
        [Cue::Number(12)]
    );
    let shake = WorldEvent::Effect(Effect::CameraShake {
        duration: std::time::Duration::from_millis(500),
        intensity: 1.0,
    });
    assert_eq!(game(&mut world, shake).sounds, Vec::<Cue>::new());
    // EQEmu's fixed record is a reward of nothing to the Titanium program,
    // which plays its reward sound (read R49-6g).
    assert_eq!(
        game(&mut world, WorldEvent::Ding).sounds,
        [Cue::Number(0x8d)]
    );
}

#[test]
fn received_spawn_effects_follow_entry_and_connection_without_becoming_combat_news() {
    let mut world = ClientWorld::default();
    let effect = crate::effects::Effect::Particles {
        spawn_id: 5,
        effects: vec![crate::effects::Particle {
            effect: 77,
            slot: 1,
            ground: 0,
        }],
    };
    let event = WorldEvent::Effect(effect.clone());
    assert!(game(&mut world, event.clone()).ignored());
    game(&mut world, entered(1));
    let expected = Changes {
        spawn_effect: Some(effect),
        ..Changes::default()
    };
    assert_eq!(game(&mut world, event.clone()), expected);
    connection(&mut world, true, false);
    assert_eq!(game(&mut world, event.clone()), expected);
    for dialect in [crate::GameDialect::EqMac, crate::GameDialect::Rof2] {
        world.generation = dialect;
        let alternate = game(&mut world, event.clone());
        assert!(alternate.spawn_effect.is_none());
        assert!(alternate.unshown.is_some());
    }
    world.generation = crate::GameDialect::Titanium;
    connection(&mut world, false, false);
    assert!(game(&mut world, event).ignored());
}

#[test]
fn projectile_news_requires_an_active_admission_and_changes_no_combat_state() {
    let mut world = admitted();
    connection(&mut world, true, false);
    let projectile = crate::effects::Projectile {
        source_id: 1,
        target_id: Some(5),
        start: [1.0, 2.0, 3.0],
        velocity: 4.0,
        launch_angle: 0.0,
        tilt: 125.0,
        arc: 50.0,
        item_id: Some(123),
        item_type: 27,
        skill: 7,
        model: "IT68".into(),
        light: None,
        behavior: None,
    };
    let event = WorldEvent::Effect(crate::effects::Effect::Projectile(projectile.clone()));
    assert_eq!(
        game(&mut world, event.clone()),
        Changes {
            projectile: Some(projectile),
            ..Changes::default()
        }
    );
    connection(&mut world, false, false);
    assert!(game(&mut world, event).ignored());
}

fn zone_is_empty(world: &ClientWorld) -> bool {
    world.spawns().is_empty()
        && world.doors().entries().is_empty()
        && world.objects().entries().is_empty()
}

#[test]
fn a_zone_entry_keeps_what_arrives_with_it_before_the_connection() {
    let mut world = ClientWorld::default();
    let changes = game(&mut world, entered(2));
    assert!(changes.entered);
    assert_eq!(changes.reset, Some(Reset::Entered));
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    game(
        &mut world,
        WorldEvent::Posture {
            spawn_id: 5,
            posture: PostureState::Sitting,
        },
    );
    game(
        &mut world,
        WorldEvent::Doors(DoorUpdate::Spawn(vec![door(3)])),
    );
    assert_eq!(world.session_id(), Some(2));
    assert_eq!(world.player().map(|player| player.spawn_id), Some(9));
    assert_eq!(world.posture(5), Some(PostureState::Sitting));
    assert!(world.doors().entries().contains_key(&3));
    assert!(!world.in_world());
    connection(&mut world, true, false);
    assert!(world.in_world());
}

#[test]
fn every_admission_names_the_zone_the_player_arrived_in() {
    let mut world = ClientWorld::default();
    let changes = game(&mut world, entered(2));
    assert_eq!(
        changes.notices,
        [Notice::Arrived("The Qeynos Hills".into())]
    );
    assert_eq!(world.zone_long_name(), "The Qeynos Hills");
    // A zone the list lacks goes by its short name.
    let mut elsewhere = entered(3);
    if let WorldEvent::Entered { zone, .. } = &mut elsewhere {
        *zone = "testzone".into();
    }
    let changes = game(&mut world, elsewhere);
    assert_eq!(changes.notices, [Notice::Arrived("testzone".into())]);
}

#[test]
fn a_new_zone_entry_forgets_the_old_zone_and_death() {
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 9,
            killer_id: 0,
            corpse_id: 10,
            bind_zone_id: 2,
            corpse_name: None,
        }),
    );
    game(&mut world, entered(2));
    assert!(world.death().is_none());
    assert!(zone_is_empty(&world));
    assert_eq!(world.session_id(), Some(2));
}

#[test]
fn camping_forgets_the_admission_and_its_zone() {
    let mut world = admitted();
    game(&mut world, WorldEvent::Mana(25));
    game(&mut world, WorldEvent::Coins(Coins::default()));
    game(
        &mut world,
        WorldEvent::Spell(SpellUpdate::Began {
            caster_id: 9,
            spell_id: 42,
            duration_ms: 3000,
        }),
    );
    assert!(world.casting().cast.is_some());
    let changes = game(&mut world, WorldEvent::Camp(CampStatus::Camped));
    assert_eq!(changes.reset, Some(Reset::Camped));
    assert!(zone_is_empty(&world));
    assert!(world.session_id().is_none());
    assert!(world.player().is_none());
    assert!(!world.connected());
    // Nothing about the departed character lingers.
    assert_eq!(world.vitals().mana, None);
    assert!(world.casting().cast.is_none());
    assert!(world.coins().is_none());
}

#[test]
fn corpse_placement_stops_the_actor_before_or_after_the_death() {
    use std::time::Duration;

    for (id, placement_first) in [(9, true), (17, false)] {
        let mut world = admitted();
        let old = WorldPosition {
            z: 160.0,
            heading: 64.0,
            ..WorldPosition::default()
        };
        let placed = WorldPosition {
            x: -12.0,
            y: 33.0,
            z: 117.0,
            ..old
        };
        game(
            &mut world,
            WorldEvent::Spawns(vec![SpawnState {
                kind: SpawnKind::Player,
                position: old,
                velocity: [1.0, 2.0, -3.0],
                forward: 4.0,
                ..spawn(id)
            }]),
        );
        let death = WorldEvent::Death(Death {
            spawn_id: u32::from(id),
            killer_id: 0,
            corpse_id: u32::from(id),
            bind_zone_id: 0,
            corpse_name: None,
        });
        let position = WorldEvent::BecameCorpse {
            spawn_id: id,
            position: [placed.x, placed.y, placed.z],
        };
        let start = Instant::now();
        let (first, second) = if placement_first {
            (position, death)
        } else {
            (death, position)
        };
        world.apply(&WorldUpdate::Game(first), start, &NoSpells);
        if placement_first {
            let actor = world.spawn(id).unwrap();
            assert_eq!(actor.state.kind, SpawnKind::Player);
            assert_eq!(actor.state.position, placed);
            assert_eq!(actor.state.velocity, [0.0; 3]);
            assert_eq!(actor.state.forward.to_bits(), 0.0f32.to_bits());
        }
        let end = start + Duration::from_millis(500);
        world.apply(&WorldUpdate::Game(second), end, &NoSpells);
        let corpse = world.spawn(id).unwrap();
        assert_eq!(corpse.state.kind, SpawnKind::PlayerCorpse);
        assert_eq!(corpse.state.position, placed);
        assert_eq!(corpse.reported, end);
        assert_eq!(
            corpse.carried(world.generation(), end + Duration::from_secs(1)),
            placed
        );
    }
}

#[test]
fn only_the_player_dying_holds_them_and_every_death_leaves_a_corpse() {
    let mut world = admitted();
    let revision = world.spawn(5).unwrap().revision;
    let incarnation = world.spawn(5).unwrap().incarnation;
    let rat = Death {
        spawn_id: 5,
        killer_id: 9,
        corpse_id: 5,
        bind_zone_id: 0,
        corpse_name: Some("a_rat`s_corpse5".into()),
    };
    assert_eq!(game(&mut world, WorldEvent::Death(rat.clone())).reset, None);
    let corpse = world.spawn(5).unwrap();
    assert_eq!(corpse.state.kind, SpawnKind::NpcCorpse);
    assert_eq!(corpse.health, Some(0));
    assert!(corpse.revision > revision);
    assert_eq!(corpse.incarnation, incarnation);
    // It takes the name the death gives its corpse, once.
    assert_eq!(corpse.state.name, "a_rat`s_corpse5");
    game(
        &mut world,
        WorldEvent::Death(Death {
            corpse_name: Some("another".into()),
            ..rat
        }),
    );
    assert_eq!(world.spawn(5).unwrap().state.name, "a_rat`s_corpse5");
    assert!(world.in_world());
    let own = Death {
        spawn_id: 9,
        killer_id: 5,
        corpse_id: 10,
        bind_zone_id: 2,
        corpse_name: None,
    };
    assert_eq!(
        game(&mut world, WorldEvent::Death(own)).reset,
        Some(Reset::Died)
    );
    assert!(!world.in_world());
    assert_eq!(world.health(9), Some(0));
    // The zone stays drawn around the corpse.
    assert!(world.spawn(5).is_some());
}

#[test]
fn replacing_a_spawn_id_starts_a_new_actor_incarnation() {
    let mut world = admitted();
    let first = world.spawn(5).unwrap().incarnation;
    let replacement = world.spawn(5).unwrap().state.clone();
    game(&mut world, WorldEvent::Spawns(vec![replacement.clone()]));
    let second = world.spawn(5).unwrap().incarnation;
    assert_ne!(second, first);
    assert_eq!(second, world.spawn(5).unwrap().revision);
    game(&mut world, WorldEvent::Despawn(5));
    game(&mut world, WorldEvent::Spawns(vec![replacement]));
    assert_ne!(world.spawn(5).unwrap().incarnation, second);
}

#[test]
fn death_bind_has_no_packet_or_corpse_details_and_clears_on_admission() {
    for packet_first in [false, true] {
        let mut world = admitted();
        let session_id = world.session_id().unwrap();
        let own = Death {
            spawn_id: 9,
            killer_id: 5,
            corpse_id: 10,
            bind_zone_id: 2,
            corpse_name: None,
        };
        let revision = world.spawn(5).unwrap().revision;
        let stale = game(
            &mut world,
            WorldEvent::ZoningAnswer(Admitted {
                session_id: session_id + 1,
                event: ZoningAnswer::DeathBind,
            }),
        );
        assert!(stale.ignored());
        assert!(!world.is_dead());
        if packet_first {
            game(&mut world, WorldEvent::Death(own.clone()));
        }
        let changes = game(
            &mut world,
            WorldEvent::ZoningAnswer(Admitted {
                session_id,
                event: ZoningAnswer::DeathBind,
            }),
        );
        assert_eq!(changes.reset, (!packet_first).then_some(Reset::Died));
        assert_eq!(changes.notices.len(), usize::from(!packet_first));
        assert!(world.is_dead());
        let since = world.death_since().unwrap();
        assert_eq!(world.death().is_some(), packet_first);
        assert_eq!(world.spawn(5).unwrap().revision, revision);
        if !packet_first {
            assert!(
                world.died_at(9).is_none(),
                "bind knowledge alone creates no corpse"
            );
        }
        let repeat = game(
            &mut world,
            WorldEvent::ZoningAnswer(Admitted {
                session_id,
                event: ZoningAnswer::DeathBind,
            }),
        );
        assert_eq!(repeat.notices, []);
        assert_eq!(repeat.reset, None);
        let packet = game(&mut world, WorldEvent::Death(own));
        assert!(
            packet.notices.is_empty(),
            "later details do not announce a second death"
        );
        assert!(world.death().is_some());
        assert_eq!(world.death_since(), Some(since));
        let player = world.player().unwrap().clone();
        world.entered(
            (&[], &[], session_id + 1),
            ("synthetic", 0, None),
            &player,
            Instant::now(),
        );
        assert!(!world.is_dead());
        assert!(world.death().is_none());
        assert!(world.death_since().is_none());
    }
}

#[test]
fn a_death_in_view_names_who_died_and_who_killed_them() {
    use crate::world::Party;
    let mut world = admitted();
    let named = |spawn_id, name: &str| SpawnState {
        body_type: None,
        name: name.into(),
        ..spawn(spawn_id)
    };
    game(
        &mut world,
        WorldEvent::Spawns(vec![
            named(6, "Guard_Example01"),
            named(7, "a_gnoll02"),
            named(8, "a_bear03"),
        ]),
    );
    let death = |spawn_id, killer_id| {
        WorldEvent::Death(Death {
            spawn_id,
            killer_id,
            corpse_id: spawn_id,
            bind_zone_id: 0,
            corpse_name: None,
        })
    };
    let slain = |victim, killer| [Notice::Slain { victim, killer }];
    // Whose line it is goes by spawn ID: the player (9) slew the rat.
    assert_eq!(
        game(&mut world, death(5, 9)).notices,
        slain(Party::Named("a rat".into()), Party::Player)
    );
    // Someone slew someone else, each named as players see them.
    assert_eq!(
        game(&mut world, death(7, 6)).notices,
        slain(
            Party::Named("a gnoll".into()),
            Party::Named("Guard Example".into())
        )
    );
    // No killer (0) is no one the player can name.
    assert_eq!(
        game(&mut world, death(6, 0)).notices,
        slain(Party::Named("Guard Example".into()), Party::Unseen)
    );
    // A death of no one the player knows says nothing.
    assert_eq!(game(&mut world, death(77, 9)).notices, []);
    // The player's own death names their killer, first of what it says.
    let own = game(&mut world, death(9, 8));
    assert_eq!(
        own.notices.first(),
        Some(&Notice::Slain {
            victim: Party::Player,
            killer: Party::Named("a bear".into()),
        })
    );
}

#[test]
fn a_corpse_seen_dying_is_named_as_one_first_seen_dead() {
    // A Titanium spawn record as the server sends a corpse it names.
    let fresh = |name: &[u8], kind: u8, id: u32| {
        let mut record = [0u8; 385];
        record[7..7 + name.len()].copy_from_slice(name);
        record[83] = kind;
        record[340..344].copy_from_slice(&id.to_le_bytes());
        eq_network_game::world::titanium_spawns(&record)
            .unwrap()
            .spawns
            .remove(0)
    };
    let mut world = admitted();
    let mut gnoll = spawn(12);
    gnoll.name = "a_gnoll00".into();
    let mut examplar = spawn(4);
    examplar.name = "Examplar".into();
    examplar.kind = SpawnKind::Player;
    game(
        &mut world,
        WorldEvent::Spawns(vec![gnoll.clone(), examplar.clone()]),
    );
    for (living, server_name, kind) in [
        (gnoll, b"a_gnoll`s_corpse12".as_slice(), 3),
        (examplar, b"Examplar's corpse4".as_slice(), 2),
    ] {
        let id = living.spawn_id;
        // The session names the corpse by the Titanium rule.
        let corpse_name = eq_network_game::world::corpse_name(
            eq_network_game::GameDialect::Titanium,
            &living.name,
            living.kind,
            id,
        );
        game(
            &mut world,
            WorldEvent::Death(Death {
                spawn_id: u32::from(id),
                killer_id: 9,
                corpse_id: u32::from(id),
                bind_zone_id: 0,
                corpse_name,
            }),
        );
        let seen = fresh(server_name, kind, u32::from(id));
        let corpse = &world.spawn(id).unwrap().state;
        assert_eq!((&corpse.name, corpse.kind), (&seen.name, seen.kind));
    }
    // A death that names no corpse (an EqMac session's, until TAKP is
    // checked) leaves the living name.
    let mut world = admitted();
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    game(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 5,
            killer_id: 9,
            corpse_id: 5,
            bind_zone_id: 0,
            corpse_name: None,
        }),
    );
    assert_eq!(world.spawn(5).unwrap().state.name, "a_rat");
}

fn transfer_offered() -> WorldEvent {
    WorldEvent::ZoneTransfer(ZoneOffer {
        zone_id: 2,
        instance_id: 0,
        position: WorldPosition::default(),
        reason: 0,
        to_bind: false,
        solicited: true,
    })
}

fn transfer_refused(session_id: u64) -> WorldEvent {
    WorldEvent::ZoningAnswer(Admitted {
        session_id,
        event: ZoningAnswer::TransferRejected {
            reason: ZoneRejection::Cancelled,
        },
    })
}

#[test]
fn a_transfer_holds_the_player_and_a_refusal_lets_them_go() {
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::SpeedInputsRequired { revision: 7 },
        }),
    );
    let changes = game(&mut world, transfer_offered());
    assert_eq!(changes.reset, Some(Reset::Zoning { to_bind: false }));
    assert!(!world.in_world());
    assert!(game(&mut world, transfer_refused(7)).ignored());
    assert!(world.pending_transfer().is_some());
    assert!(!game(&mut world, transfer_refused(1)).ignored());
    assert!(world.in_world());
    assert!(world.spawn(5).is_some());
    assert_eq!(world.speed_input_revision(), Some(7));
}

#[test]
fn a_target_chosen_after_a_refused_transfer_can_be_used() {
    let mut world = admitted();
    game(&mut world, target_changed(1, 0, 1, Some(5), true));
    game(&mut world, transfer_offered());
    connection(&mut world, false, false);
    game(&mut world, transfer_refused(1));
    connection(&mut world, true, false);
    assert_eq!(world.target().selected, None);
    world.select_target(Some(5));
    game(&mut world, target_changed(1, 1, 2, Some(5), true));
    assert_eq!(world.target_intent().unwrap().spawn_id, Some(5));
}

#[test]
fn input_acceptance_is_current_and_never_supplies_movement_permission() {
    let mut world = admitted();
    let accepted = crate::SpeedInputAcceptance {
        session_id: 1,
        revision: 7,
        report_id: 19,
        inputs: crate::SpeedInputs {
            eqmac_fatigue: None,
            rate: 0,
            weight: 0,
            capacity: 90,
        },
        granted: true,
    };
    game(
        &mut world,
        WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::SpeedInputsRequired { revision: 7 },
        }),
    );
    for stale in [
        crate::SpeedInputAcceptance {
            session_id: 2,
            ..accepted
        },
        crate::SpeedInputAcceptance {
            revision: 6,
            ..accepted
        },
    ] {
        assert!(game(&mut world, WorldEvent::SpeedInputsAccepted(stale)).ignored());
        assert_eq!(world.accepted_speed_inputs(), None);
    }
    let changes = game(&mut world, WorldEvent::SpeedInputsAccepted(accepted));
    assert!(!changes.motion);
    assert_eq!(
        world.motion(),
        None,
        "a receipt never creates a movement grant"
    );
    assert_eq!(world.accepted_speed_inputs(), Some(accepted));
    game(
        &mut world,
        WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::State {
                swim: None,
                diagonal: crate::DiagonalRates::default(),
                units_per_second: None,
                backward_units_per_second: None,
                walk_units_per_second: None,
                strafe_units_per_second: None,
                strafe_walk_units_per_second: None,
                swim_backward_units_per_second: None,
                falls: true,
                jump_factor: 1.0,
            },
        }),
    );
    assert_eq!(world.accepted_speed_inputs(), None);
    game(&mut world, WorldEvent::SpeedInputsAccepted(accepted));
    game(
        &mut world,
        WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::SpeedInputsRequired { revision: 8 },
        }),
    );
    assert_eq!(world.accepted_speed_inputs(), None);
    assert!(game(&mut world, WorldEvent::SpeedInputsAccepted(accepted)).ignored());
    let current = crate::SpeedInputAcceptance {
        revision: 8,
        ..accepted
    };
    game(&mut world, WorldEvent::SpeedInputsAccepted(current));
    connection(&mut world, false, false);
    assert_eq!(world.accepted_speed_inputs(), None);
    assert!(game(&mut world, WorldEvent::SpeedInputsAccepted(current)).ignored());
    game(&mut world, entered(2));
    connection(&mut world, true, false);
    assert!(game(&mut world, WorldEvent::SpeedInputsAccepted(current)).ignored());
    assert_eq!(world.accepted_speed_inputs(), None);
}

#[test]
fn a_dropped_connection_keeps_the_zone_until_the_session_ends() {
    let mut world = admitted();
    let changes = connection(&mut world, false, false);
    assert_eq!(
        changes.reset,
        Some(Reset::Lost {
            ended: false,
            transferring: false
        })
    );
    assert!(world.spawn(5).is_some());
    let changes = connection(&mut world, false, true);
    assert_eq!(
        changes.reset,
        Some(Reset::Lost {
            ended: true,
            transferring: false
        })
    );
    assert!(world.ended());
    assert!(zone_is_empty(&world));
}

#[test]
fn replies_for_an_earlier_admission_change_nothing() {
    let mut world = admitted();
    let moved = WorldPosition {
        x: 5.0,
        ..WorldPosition::default()
    };
    let sent = |session_id| {
        WorldEvent::MotionAnswer(Admitted {
            session_id,
            event: MotionAnswer::Sent {
                created: Instant::now(),
                position: moved,
                refused: None,
            },
        })
    };
    assert!(game(&mut world, sent(2)).ignored());
    assert_eq!(world.player().unwrap().position, WorldPosition::default());
    assert!(!game(&mut world, sent(1)).ignored());
    assert_eq!(world.player().unwrap().position, moved);
    assert!(world.accepts_reply(1));
    assert!(!world.accepts_reply(2));
}

#[test]
fn the_server_placing_the_player_says_where() {
    let mut world = admitted();
    let there = WorldPosition {
        x: 1.0,
        y: 2.0,
        z: 3.0,
        heading: 0.0,
    };
    let changes = game(
        &mut world,
        WorldEvent::Position {
            spawn_id: 9,
            position: there,
            velocity: [0.0; 3],
            forward: 0.0,
            turn: 0.0,
        },
    );
    assert_eq!(changes.placed, Some(there));
    assert_eq!(world.player().unwrap().position, there);
    // Another spawn moving is not the player being placed.
    let changes = game(
        &mut world,
        WorldEvent::Position {
            spawn_id: 5,
            position: there,
            velocity: [1.0, 0.0, 0.0],
            forward: 0.0,
            turn: 0.0,
        },
    );
    assert_eq!(changes.placed, None);
    assert_eq!(
        world.spawn(5).unwrap().state.velocity.map(f32::to_bits),
        [1.0_f32, 0.0, 0.0].map(f32::to_bits)
    );
}

#[test]
fn every_update_but_a_movement_gives_the_facts_a_new_revision() {
    let mut world = admitted();
    let before = world.facts_revision();
    let moved = WorldEvent::Position {
        spawn_id: 5,
        position: WorldPosition::default(),
        velocity: [0.0; 3],
        forward: 0.0,
        turn: 0.0,
    };
    game(&mut world, moved);
    assert_eq!(world.facts_revision(), before);
    game(&mut world, WorldEvent::Mana(3));
    let after = world.facts_revision();
    assert_ne!(after, before);
    // A new session never comes back to a revision already given.
    world.restart();
    assert!(world.facts_revision().0 > after.0);
}

#[test]
fn a_spawn_sent_again_starts_over_with_a_new_revision() {
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::HealthPercent {
            spawn_id: 5,
            percent: 40,
        },
    );
    game(
        &mut world,
        WorldEvent::Posture {
            spawn_id: 5,
            posture: PostureState::Sitting,
        },
    );
    let before = world.spawn(5).unwrap().revision;
    assert_eq!(world.health(5), Some(40));
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    let again = world.spawn(5).unwrap();
    assert!(again.revision > before);
    assert_eq!((again.health, again.posture), (None, None));
    game(&mut world, WorldEvent::Despawn(5));
    assert!(world.spawn(5).is_none());
}

/// Knows spell 42 as instant, and nothing else.
struct InstantFortyTwo;

impl SpellCatalog for InstantFortyTwo {
    fn timing(&self, _spell: u32) -> Option<SpellTiming> {
        None
    }

    fn instant_effect(&self, spell: u32) -> bool {
        spell == 42
    }

    fn feigns(&self, _spell: u32) -> bool {
        false
    }
}

fn buff(duration_ticks: i32) -> crate::Buff {
    crate::Buff {
        spell_id: 42,
        caster_level: 1,
        effect_type: 2,
        bard_modifier: 10,
        duration_ticks,
        counters: 0,
        caster_id: 9,
    }
}

fn effect(target_id: u16, effect_flag: u8) -> crate::SpellEffect {
    crate::SpellEffect {
        target_id,
        caster_id: 9,
        caster_level: 1,
        instrument_modifier: 10,
        spell_id: 42,
        spell_level: 1,
        effect_flag,
        push: None,
    }
}

/// Knows spell 42 as carrying the feign effect, and nothing else.
struct FeignFortyTwo;

impl SpellCatalog for FeignFortyTwo {
    fn timing(&self, _spell: u32) -> Option<SpellTiming> {
        None
    }

    fn instant_effect(&self, _spell: u32) -> bool {
        false
    }

    fn feigns(&self, spell: u32) -> bool {
        spell == 42
    }
}

/// Titanium lies the player down for a feign spell's landing on them,
/// by the program's own landing test (kind 231 and flag 0x04; read R21);
/// auto attack is left as it is.
#[test]
fn a_feign_spell_landing_on_the_player_asks_the_session_to_lie_them_down() {
    let landing =
        |world: &mut ClientWorld, effect: crate::SpellEffect, spells: &dyn SpellCatalog| {
            world.apply(
                &WorldUpdate::Game(WorldEvent::SpellEffect(effect)),
                Instant::now(),
                spells,
            )
        };
    for (flag, lies) in [(4, true), (0x0c, true), (0, false), (8, false)] {
        let mut world = admitted();
        let changes = landing(&mut world, effect(9, flag), &FeignFortyTwo);
        assert_eq!(changes.feign_landed, lies, "{flag:#x}");
        assert!(!changes.attack_ended);
    }
    let mut world = admitted();
    // Another spawn, a spell without the effect, or unknown spell data.
    assert!(!landing(&mut world, effect(5, 4), &FeignFortyTwo).feign_landed);
    let other = crate::SpellEffect {
        spell_id: 43,
        ..effect(9, 4)
    };
    assert!(!landing(&mut world, other, &FeignFortyTwo).feign_landed);
    assert!(!landing(&mut world, effect(9, 4), &NoSpells).feign_landed);
    // The Mac-era client's landing is unread (6.455).
    world.carry_as(crate::GameDialect::EqMac);
    assert!(!landing(&mut world, effect(9, 4), &FeignFortyTwo).feign_landed);
}

#[test]
fn an_instant_effect_never_removes_a_buff_the_server_slotted() {
    let mut world = admitted();
    game(&mut world, WorldEvent::BuffSnapshot(Vec::new()));
    game(
        &mut world,
        WorldEvent::Buff(crate::BuffUpdate {
            applies: eq_network_game::buffs::Applies::Received,
            record_type: 0,
            entity_id: 9,
            slot: 2,
            spell_id: 42,
            buff: Some(buff(10)),
        }),
    );
    world.apply(
        &WorldUpdate::Game(WorldEvent::SpellEffect(effect(9, 4))),
        Instant::now(),
        &InstantFortyTwo,
    );
    assert_eq!(world.buffs().slots().unwrap()[&2].duration_ticks, 10);
    assert!(world.buffs().effects().is_empty());
}

#[test]
fn only_the_players_lasting_effects_wait_for_a_slot_and_a_fade_clears_them() {
    let mut world = admitted();
    game(&mut world, WorldEvent::BuffSnapshot(Vec::new()));
    // Another spawn's effect, or one without the lasting flag, is not the player's buff.
    assert!(game(&mut world, WorldEvent::SpellEffect(effect(5, 4))).ignored());
    game(&mut world, WorldEvent::SpellEffect(effect(9, 0)));
    assert!(world.buffs().effects().is_empty());
    game(&mut world, WorldEvent::SpellEffect(effect(9, 4)));
    game(&mut world, WorldEvent::SpellEffect(effect(9, 4)));
    assert_eq!(world.buffs().effects().len(), 1);
    assert!(world.buffs().slots().unwrap().is_empty());
    game(
        &mut world,
        WorldEvent::Buff(crate::BuffUpdate {
            applies: eq_network_game::buffs::Applies::Received,
            record_type: 0,
            entity_id: 9,
            slot: 3,
            spell_id: 42,
            buff: None,
        }),
    );
    assert!(world.buffs().effects().is_empty());
}

/// How long the gem that holds this spell waits, or any gem for a spell in
/// none. The program's shared recovery is over only just after its end.
fn gem_remaining(world: &ClientWorld, spell: u32, now: Instant) -> std::time::Duration {
    let gem = world.gems().iter().position(|held| *held == Some(spell));
    let gem = u8::try_from(gem.unwrap_or(7)).unwrap();
    let wait = world.casting().gem_wait(gem, spell, None, now).unwrap();
    if wait == std::time::Duration::from_nanos(1) {
        std::time::Duration::ZERO
    } else {
        wait
    }
}

#[test]
fn a_silent_song_stop_releases_only_its_local_cast_hold() {
    let mut world = admitted();
    game(&mut world, WorldEvent::BuffSnapshot(vec![Some(buff(10))]));
    let buff_revision = world.buffs().revision();
    let now = Instant::now();
    world.casting.gems = super::gems::Gems::restore(
        super::gems::Rule::Spell,
        &[Some(43), None, None, None, None, None, None, None],
        Some([3000, 0, 0, 0, 0, 0, 0, 0]),
        now,
    );

    for began in [false, true] {
        game(
            &mut world,
            WorldEvent::CastAnswer(Admitted {
                session_id: 1,
                event: CastAnswer::Pending {
                    spell_id: Some(42),
                    gem: None,
                },
            }),
        );
        if began {
            game(
                &mut world,
                WorldEvent::CastAnswer(Admitted {
                    session_id: 1,
                    event: CastAnswer::Pending {
                        spell_id: None,
                        gem: None,
                    },
                }),
            );
            game(
                &mut world,
                WorldEvent::Spell(SpellUpdate::Began {
                    caster_id: 9,
                    spell_id: 42,
                    duration_ms: 3000,
                }),
            );
        }
        let different = game(
            &mut world,
            WorldEvent::CastAnswer(Admitted {
                session_id: 1,
                event: CastAnswer::SongStopUnconfirmed { spell_id: Some(43) },
            }),
        );
        assert!(different.ignored());
        assert_eq!(world.casting().cast.is_some(), began);
        assert_eq!(world.casting().pending.is_some(), !began);

        let stop = game(
            &mut world,
            WorldEvent::CastAnswer(Admitted {
                session_id: 1,
                event: CastAnswer::SongStopUnconfirmed { spell_id: Some(42) },
            }),
        );
        assert_eq!(
            stop.notices,
            [Notice::SongStopUnconfirmed {
                released_cast: true
            }]
        );
        assert_eq!(stop.cast, None);
        assert!(world.casting().cast.is_none());
        assert!(world.casting().pending.is_none());
        assert!(world.casting().interrupted.is_none());
        assert!(!world.zone.casts.contains_key(&9));
        assert!(world.completed_cast_of(9).is_none());
        assert_eq!(world.buffs().revision(), buff_revision);
        assert_eq!(world.buffs().slots().unwrap()[&0].duration_ticks, 10);
        assert_eq!(world.player().unwrap().mana, 0);
        assert!(gem_remaining(&world, 42, now).is_zero());
        assert_eq!(
            gem_remaining(&world, 43, now),
            std::time::Duration::from_secs(3),
        );
    }
}

#[test]
fn the_song_a_bard_sings_holds_nothing_back_but_another_cast_does() {
    let mut world = admitted();
    let begin = |spell_id| {
        WorldEvent::Spell(SpellUpdate::Began {
            caster_id: 9,
            spell_id,
            duration_ms: 3000,
        })
    };
    game(&mut world, begin(42));
    assert!(world.casting().holds_actions());
    game(
        &mut world,
        WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Singing { spell_id: Some(42) },
        }),
    );
    assert_eq!(world.casting().singing, Some(42));
    assert!(!world.casting().holds_actions());
    assert!(world.casting().holds_item_use());
    // Another cast alongside the song holds as any cast.
    game(
        &mut world,
        WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Pending {
                spell_id: Some(77),
                gem: None,
            },
        }),
    );
    assert!(world.casting().holds_actions());
    game(
        &mut world,
        WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Pending {
                spell_id: None,
                gem: None,
            },
        }),
    );
    game(&mut world, begin(77));
    assert!(world.casting().holds_actions());
    // Another admission's word changes nothing; the session's end does.
    let stale = game(
        &mut world,
        WorldEvent::CastAnswer(Admitted {
            session_id: 7,
            event: CastAnswer::Singing { spell_id: None },
        }),
    );
    assert!(stale.ignored());
    assert_eq!(world.casting().singing, Some(42));
    game(
        &mut world,
        WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Singing { spell_id: None },
        }),
    );
    assert_eq!(world.casting().singing, None);
}

#[test]
fn a_song_stop_says_the_programs_line_in_its_colour_for_this_admission_only() {
    let mut world = admitted();
    let stopped = |session_id| {
        WorldEvent::CastAnswer(Admitted {
            session_id,
            event: CastAnswer::SongStopped {
                spell_id: 42,
                string_id: 0x318f,
            },
        })
    };
    let changes = game(&mut world, stopped(1));
    assert_eq!(
        changes.notices,
        [Notice::SongStopped {
            spell_id: 42,
            string_id: 0x318f
        }]
    );
    assert_eq!(changes.notices[0].message_type(), Some(0x108));
    let stale = game(&mut world, stopped(7));
    assert!(stale.ignored());
    assert_eq!(stale.notices, []);
}

/// Song 42 has no recast; spell 43 has a 6 s one.
struct SongFortyTwo;

impl SpellCatalog for SongFortyTwo {
    fn timing(&self, spell: u32) -> Option<SpellTiming> {
        let recast_ms = match spell {
            42 => 0,
            43 => 6000,
            _ => return None,
        };
        Some(SpellTiming {
            recovery_ms: 1500,
            recast_ms,
        })
    }

    fn instant_effect(&self, _spell: u32) -> bool {
        false
    }

    fn feigns(&self, _spell: u32) -> bool {
        false
    }
}

#[test]
fn a_song_stop_for_this_admission_resets_the_gems_with_no_recast() {
    let mut world = ClientWorld::default();
    let mut bard = player(9);
    bard.memorized_spells[0] = Some(42);
    bard.memorized_spells[1] = Some(43);
    bard.spell_refresh_ms = Some([5000, 5000, 0, 0, 0, 0, 0, 0]);
    let now = Instant::now();
    world.apply(
        &WorldUpdate::Game(WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 1,
            zone: "qeytoqrg".into(),
            player: Box::new(bard),
            far_clip: None,
            server: crate::server_rules::Server::EqEmu,
            zone_id: 0,
        }),
        now,
        &SongFortyTwo,
    );
    connection(&mut world, true, false);
    let stopped = |session_id| {
        WorldUpdate::Game(WorldEvent::CastAnswer(Admitted {
            session_id,
            event: CastAnswer::SongStopped {
                spell_id: 42,
                string_id: 0x318f,
            },
        }))
    };
    let five = std::time::Duration::from_secs(5);
    // Another admission's stop changes nothing.
    world.apply(&stopped(7), now, &SongFortyTwo);
    world.tick(now, &SongFortyTwo);
    assert_eq!(gem_remaining(&world, 42, now), five);
    world.apply(&stopped(1), now, &SongFortyTwo);
    world.tick(now, &SongFortyTwo);
    assert!(gem_remaining(&world, 42, now).is_zero());
    assert_eq!(gem_remaining(&world, 43, now), five);
}

#[test]
fn titanium_bards_use_native_recovery_while_other_dialects_keep_capability_policy() {
    let refreshed = |dialect, class, capabilities: Vec<crate::Capability>| {
        let mut world = ClientWorld::default();
        let mut caster = player(9);
        caster.class = Some(class);
        caster.memorized_spells[0] = Some(42);
        let now = Instant::now();
        world.apply(
            &WorldUpdate::Game(WorldEvent::Entered {
                capabilities,
                choices: Vec::new(),
                session_id: 1,
                zone: "qeytoqrg".into(),
                player: Box::new(caster),
                far_clip: None,
                server: crate::generations::stand_in(dialect),
                zone_id: 0,
            }),
            now,
            &SongFortyTwo,
        );
        connection(&mut world, true, false);
        world.apply(
            &WorldUpdate::Game(WorldEvent::Spell(SpellUpdate::BarRefresh {
                slot: 0,
                spell_id: 42,
                reduction_ms: 0,
            })),
            now,
            &SongFortyTwo,
        );
        world.tick(now, &SongFortyTwo);
        // Spell 43 is in no gem here: only the shared recovery holds it.
        gem_remaining(&world, 43, now)
    };
    let offered = vec![crate::Capability::BardRefreshTimers];
    let recovery = std::time::Duration::from_millis(1500);
    for dialect in [
        crate::GameDialect::Titanium,
        crate::GameDialect::EqMac,
        crate::GameDialect::Rof2,
    ] {
        assert!(refreshed(dialect, 8, offered.clone()).is_zero());
        assert_eq!(refreshed(dialect, 2, offered.clone()), recovery);
        let expected = if dialect == crate::GameDialect::Titanium {
            std::time::Duration::ZERO
        } else {
            recovery
        };
        assert_eq!(refreshed(dialect, 8, Vec::new()), expected);
    }
}

#[test]
fn an_idle_song_stop_or_an_old_admission_cannot_release_a_new_cast() {
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Pending {
                spell_id: Some(42),
                gem: None,
            },
        }),
    );
    game(&mut world, entered(2));
    connection(&mut world, true, false);
    assert!(world.casting().pending.is_none());
    game(&mut world, WorldEvent::SpellEffect(effect(9, 4)));
    let effect_revision = world.buffs().revision();
    assert_eq!(world.buffs().effects().len(), 1);
    game(
        &mut world,
        WorldEvent::Spell(SpellUpdate::Began {
            caster_id: 9,
            spell_id: 42,
            duration_ms: 3000,
        }),
    );

    let stale = game(
        &mut world,
        WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::SongStopUnconfirmed { spell_id: Some(42) },
        }),
    );
    assert!(stale.ignored());
    assert_eq!(stale.notices, []);
    let idle = game(
        &mut world,
        WorldEvent::CastAnswer(Admitted {
            session_id: 2,
            event: CastAnswer::SongStopUnconfirmed { spell_id: None },
        }),
    );
    assert_eq!(
        idle.notices,
        [Notice::SongStopUnconfirmed {
            released_cast: false
        }]
    );
    assert_eq!(idle.cast, None);
    assert_eq!(world.buffs().revision(), effect_revision);
    assert_eq!(world.buffs().effects().len(), 1);
    assert_eq!(world.casting().cast.map(|(spell, ..)| spell), Some(42));
}

#[test]
fn a_cleared_cast_cannot_end_the_different_cast_that_started() {
    let begin = |spell_id| {
        WorldEvent::Spell(SpellUpdate::Began {
            caster_id: 9,
            spell_id,
            duration_ms: 3000,
        })
    };
    let mana = |spell_id| {
        WorldEvent::Spell(SpellUpdate::Mana {
            spell_id,
            keep_casting: false,
        })
    };
    let pending = |spell_id| {
        WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Pending {
                spell_id,
                gem: None,
            },
        })
    };

    for old_began in [false, true] {
        let mut world = admitted();
        game(&mut world, pending(Some(42)));
        if old_began {
            game(&mut world, pending(None));
            game(&mut world, begin(42));
        }

        let cleared = game(
            &mut world,
            WorldEvent::CastAnswer(Admitted {
                session_id: 1,
                event: CastAnswer::Cleared { spell_id: 42 },
            }),
        );
        assert!(!cleared.ignored());
        assert_eq!(cleared.notices, []);
        assert_eq!(cleared.cast, None);
        assert_eq!(world.casting().pending, None);
        assert_eq!(world.casting().cast, None);
        assert_eq!(game(&mut world, begin(43)).cast, Some(CastNews::Began));
        assert_eq!(game(&mut world, mana(42)).cast, None);
        assert_eq!(world.casting().cast.map(|(spell, ..)| spell), Some(43));
        assert_eq!(game(&mut world, mana(43)).cast, Some(CastNews::Ended));
    }
}

#[test]
fn clearing_an_old_cast_releases_it_before_the_new_pending_spell_begins() {
    let mut world = admitted();
    let pending = |spell_id| {
        WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Pending {
                spell_id,
                gem: None,
            },
        })
    };
    let begin = |spell_id| {
        WorldEvent::Spell(SpellUpdate::Began {
            caster_id: 9,
            spell_id,
            duration_ms: 3000,
        })
    };
    let clear = |session_id| {
        WorldEvent::CastAnswer(Admitted {
            session_id,
            event: CastAnswer::Cleared { spell_id: 42 },
        })
    };
    game(&mut world, pending(Some(42)));
    game(&mut world, pending(None));
    game(&mut world, begin(42));
    game(&mut world, pending(Some(43)));
    assert!(game(&mut world, clear(2)).ignored());
    assert_eq!(world.casting().cast.map(|(spell, ..)| spell), Some(42));

    let released = game(&mut world, clear(1));
    assert!(!released.ignored());
    assert_eq!(released.cast, None);
    assert!(world.casting().cast.is_none());
    assert_eq!(world.casting().pending, Some(43));
    assert!(!world.zone.casts.contains_key(&9));
    assert!(world.completed_cast_of(9).is_none());
    assert!(game(&mut world, clear(1)).ignored());
    assert_eq!(world.casting().pending, Some(43));

    game(&mut world, pending(None));
    assert_eq!(game(&mut world, begin(43)).cast, Some(CastNews::Began));
    assert!(game(&mut world, clear(1)).ignored());
    assert_eq!(world.casting().cast.map(|(spell, ..)| spell), Some(43));
}

#[test]
fn the_titanium_program_prints_interruptions_in_its_colour_and_a_bards_behind_its_filter() {
    // OP_InterruptCast's print tail (0x45e233, reads R49-51 and R49-51b):
    // colour 0x108 for every line, and the player's own as a Bard behind
    // filter 9.
    let interruption = |dialect, class| {
        let mut world = ClientWorld::default();
        let mut caster = player(9);
        caster.class = class;
        game(
            &mut world,
            WorldEvent::Entered {
                capabilities: Vec::new(),
                choices: Vec::new(),
                session_id: 1,
                zone: "qeytoqrg".into(),
                player: Box::new(caster),
                far_clip: None,
                server: crate::generations::stand_in(dialect),
                zone_id: 0,
            },
        );
        connection(&mut world, true, false);
        let now = Instant::now();
        for update in [
            SpellUpdate::Began {
                caster_id: 9,
                spell_id: 42,
                duration_ms: 3000,
            },
            SpellUpdate::Interrupted {
                caster_id: 9,
                message_id: 0x318e,
                caster_name: None,
            },
        ] {
            let changes = world.apply(
                &WorldUpdate::Game(WorldEvent::Spell(update)),
                now,
                &NoSpells,
            );
            if let [notice] = changes.notices.as_slice() {
                return Some(notice.clone());
            }
        }
        None
    };
    let line = |print| {
        Some(Notice::CastInterrupted {
            string_id: 0x318e,
            print,
        })
    };
    let titanium = crate::GameDialect::Titanium;
    assert_eq!(
        interruption(titanium, Some(8)),
        line(InterruptPrint::TitaniumBard)
    );
    // Another class's own line always shows, in the same colour.
    assert_eq!(
        interruption(titanium, Some(2)),
        line(InterruptPrint::Titanium)
    );
    assert_eq!(interruption(titanium, None), line(InterruptPrint::Titanium));
    for print in [InterruptPrint::TitaniumBard, InterruptPrint::Titanium] {
        assert_eq!(line(print).and_then(|n| n.message_type()), Some(0x108));
    }
    // The other programs are unread: this client's default.
    for dialect in [crate::GameDialect::EqMac, crate::GameDialect::Rof2] {
        assert_eq!(interruption(dialect, Some(8)), line(InterruptPrint::Unread));
    }
    assert_eq!(
        line(InterruptPrint::Unread).and_then(|n| n.message_type()),
        None
    );
}

#[test]
fn another_casters_interruption_says_who_they_are_for_the_titanium_filters() {
    // OP_InterruptCast's print tail (0x45e233, read R49-51b) tests a Bard
    // by class, a group member by the group's names, and an NPC.
    let mut world = admitted();
    let caster = |spawn_id, name: &str, kind, class| SpawnState {
        name: name.into(),
        kind,
        class,
        ..spawn(spawn_id)
    };
    game(
        &mut world,
        WorldEvent::Spawns(vec![
            caster(20, "Friend", SpawnKind::Player, Some(8)),
            caster(21, "Stranger", SpawnKind::Player, Some(8)),
            caster(22, "friend_two", SpawnKind::Player, Some(2)),
            caster(23, "Passerby", SpawnKind::Player, Some(2)),
            caster(24, "a_bard_npc", SpawnKind::Npc, Some(8)),
            caster(25, "a_rat", SpawnKind::Npc, Some(1)),
        ]),
    );
    game(
        &mut world,
        WorldEvent::Group(crate::group::GroupUpdate::Members {
            leader: "Friend".into(),
            members: vec!["Friend".into(), "Friend_Two".into()],
        }),
    );
    let who = |world: &mut ClientWorld, caster_id| {
        let update = SpellUpdate::Interrupted {
            caster_id,
            message_id: 0x318e,
            caster_name: Some("Someone".into()),
        };
        match game(world, WorldEvent::Spell(update)).notices.as_slice() {
            [Notice::OtherCastInterrupted { print, .. }] => Some(*print),
            _ => None,
        }
    };
    let other = |caster| Some(InterruptPrint::TitaniumOther(caster));
    assert_eq!(
        who(&mut world, 20),
        other(OtherCaster::Bard { grouped: true })
    );
    assert_eq!(
        who(&mut world, 21),
        other(OtherCaster::Bard { grouped: false })
    );
    assert_eq!(
        who(&mut world, 22),
        other(OtherCaster::Player { grouped: true })
    );
    assert_eq!(
        who(&mut world, 23),
        other(OtherCaster::Player { grouped: false })
    );
    assert_eq!(
        who(&mut world, 24),
        other(OtherCaster::Bard { grouped: false })
    );
    assert_eq!(who(&mut world, 25), other(OtherCaster::Npc));
    assert_eq!(who(&mut world, 99), other(OtherCaster::Unknown));
    // The other programs are unread.
    world.carry_as(crate::GameDialect::EqMac);
    assert_eq!(who(&mut world, 20), Some(InterruptPrint::Unread));
}

#[test]
fn an_interruption_is_the_players_own_and_mana_cannot_undo_it() {
    let mut world = admitted();
    let now = Instant::now();
    let spell = |world: &mut ClientWorld, update| {
        world.apply(
            &WorldUpdate::Game(WorldEvent::Spell(update)),
            now,
            &NoSpells,
        )
    };
    let began = SpellUpdate::Began {
        caster_id: 9,
        spell_id: 42,
        duration_ms: 3000,
    };
    assert_eq!(spell(&mut world, began.clone()).cast, Some(CastNews::Began));
    let interrupted = |caster_id| SpellUpdate::Interrupted {
        caster_id,
        message_id: 439,
        caster_name: None,
    };
    let others = spell(&mut world, interrupted(8));
    assert_eq!((others.cast, others.notices), (None, Vec::new()));
    assert!(world.casting().cast.is_some());
    assert!(world.casting().interrupted.is_none());
    // Another caster's interruption, which the server names, says whose it
    // was, and leaves the player's cast alone.
    let named = |caster_id, caster_name: &str| SpellUpdate::Interrupted {
        caster_id,
        message_id: 444,
        caster_name: Some(caster_name.into()),
    };
    assert_eq!(
        spell(&mut world, named(8, "Examplar")).notices,
        [Notice::OtherCastInterrupted {
            string_id: 444,
            caster: "Examplar".into(),
            print: InterruptPrint::TitaniumOther(OtherCaster::Unknown),
        }]
    );
    assert!(world.casting().cast.is_some());
    // Whose it was goes by spawn ID: a name never makes it the player's,
    // and an empty one says nothing.
    assert_eq!(
        spell(&mut world, named(9, "Examplar")).notices,
        [Notice::CastInterrupted {
            string_id: 444,
            print: InterruptPrint::Titanium,
        }]
    );
    assert_eq!(spell(&mut world, began.clone()).cast, Some(CastNews::Began));
    assert_eq!(spell(&mut world, named(8, "")).notices, []);
    let mana = |spell_id, keep_casting| SpellUpdate::Mana {
        spell_id,
        keep_casting,
    };
    spell(&mut world, mana(42, true));
    assert!(world.casting().cast.is_some());
    // The player's own interruption also tells them why.
    let own = spell(&mut world, interrupted(9));
    assert_eq!(own.cast, Some(CastNews::Interrupted));
    assert_eq!(
        own.notices,
        [Notice::CastInterrupted {
            string_id: 439,
            print: InterruptPrint::Titanium,
        }]
    );
    assert!(world.casting().cast.is_none());
    assert_eq!(world.casting().interrupted, Some((now, 439)));
    spell(&mut world, mana(42, false));
    assert_eq!(world.casting().interrupted, Some((now, 439)));
    spell(&mut world, began);
    assert!(world.casting().interrupted.is_none());
    spell(&mut world, mana(99, false));
    assert!(world.casting().cast.is_some());
    assert_eq!(
        spell(&mut world, mana(42, false)).cast,
        Some(CastNews::Ended)
    );
    assert!(world.casting().cast.is_none());
}

#[test]
fn a_dead_or_disconnected_player_casts_nothing() {
    let mut world = admitted();
    connection(&mut world, false, false);
    let began = SpellUpdate::Began {
        caster_id: 9,
        spell_id: 42,
        duration_ms: 3000,
    };
    assert_eq!(game(&mut world, WorldEvent::Spell(began)).cast, None);
    assert!(world.casting().cast.is_none());
}

fn swing(spawn_id: u16, action: u16) -> WorldEvent {
    WorldEvent::Animation(crate::combat::Animation {
        spawn_id,
        action,
        speed: 1.0,
    })
}

#[test]
fn each_spawns_latest_swing_is_kept_with_a_count_that_never_repeats() {
    let mut world = admitted();
    assert!(!game(&mut world, swing(5, 5)).ignored());
    let first = world.motion_of(5).unwrap();
    assert_eq!((first.action, first.speed), (5, 1.0));
    // Two alike in a row still differ, and the player's own is kept too.
    game(&mut world, swing(5, 5));
    let second = world.motion_of(5).unwrap();
    assert_eq!(second.action, 5);
    assert_ne!(second.count, first.count);
    game(&mut world, swing(9, 8));
    assert_eq!(world.motion_of(9).map(|motion| motion.action), Some(8));
    // A spawn not in view is no one's.
    assert!(game(&mut world, swing(77, 5)).ignored());
    assert_eq!(world.motion_of(77), None);
    // The record goes with the spawn, and the zone.
    game(&mut world, WorldEvent::Despawn(5));
    assert_eq!(world.motion_of(5), None);
    game(&mut world, entered(2));
    assert_eq!(world.motion_of(9), None);
    // A new session's counts go on from the old one's.
    let last = second.count.max(world.motion_count);
    world.restart();
    game(&mut world, entered(3));
    game(&mut world, swing(9, 8));
    assert!(world.motion_of(9).unwrap().count > last);
}

#[test]
fn damage_gives_its_target_the_programs_motion() {
    use crate::combat::{Damage, DamageOutcome, SPELL_DAMAGE_KIND};
    struct Spells;
    impl SpellCatalog for Spells {
        fn target_animation(&self, spell: u32) -> Option<u16> {
            [None, Some(16), Some(0), Some(79)][usize::try_from(spell).unwrap()]
        }
        fn timing(&self, _: u32) -> Option<SpellTiming> {
            None
        }
        fn instant_effect(&self, _: u32) -> bool {
            true
        }
        fn feigns(&self, _: u32) -> bool {
            false
        }
    }
    let hit = |kind, spell_id| Damage {
        target_id: 5,
        source_id: 9,
        kind,
        spell_id,
        outcome: DamageOutcome::Hit(1),
        push: None,
    };
    let given = |damage: Damage| {
        let mut world = admitted();
        world.flinch(&damage, &Spells);
        world
            .motion_of(damage.target_id)
            .map(|motion| motion.action)
    };
    for (kind, action) in [
        (0, Some(13)),
        (30, Some(13)),
        (230, Some(13)),
        (232, None),
        (242, None),
        (243, Some(12)),
        (249, Some(12)),
        (250, Some(15)),
        (251, Some(15)),
        (252, Some(14)),
        (253, Some(14)),
        (255, None),
    ] {
        assert_eq!(given(hit(kind, None)), action, "{kind}");
    }
    for (spell, action) in [(0, None), (1, Some(16)), (2, None), (3, None)] {
        assert_eq!(given(hit(SPELL_DAMAGE_KIND, Some(spell))), action);
    }
    // The player's own, and none for a miss or no damage.
    let own = Damage {
        target_id: 9,
        ..hit(1, None)
    };
    assert_eq!(given(own), Some(13));
    for outcome in [
        DamageOutcome::Miss,
        DamageOutcome::Hit(0),
        DamageOutcome::Rune,
    ] {
        assert_eq!(given(Damage { outcome, ..own }), None);
    }
}

#[test]
fn a_replaced_spawn_cannot_complete_or_keep_the_previous_actors_cast() {
    let mut world = admitted();
    let began = |spell_id| {
        WorldEvent::Spell(SpellUpdate::Began {
            caster_id: 5,
            spell_id,
            duration_ms: 3000,
        })
    };
    let mut landing = effect(5, 4);
    landing.caster_id = 5;
    game(&mut world, began(42));
    game(&mut world, WorldEvent::SpellEffect(landing.clone()));
    game(&mut world, swing(5, 5));
    game(&mut world, began(43));
    game(&mut world, swing(9, 8));
    let own_motion = world.motion_of(9);
    assert!(world.motion_of(5).is_some());
    assert!(world.completed_cast_of(5).is_some());
    assert!(world.landing_on(5).is_some());
    assert_eq!(world.casting_of(5), Some(43));

    // A Spawn record is a new incarnation even without a preceding Despawn.
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    assert_eq!(world.motion_of(5), None);
    assert_eq!(world.completed_cast_of(5), None);
    assert_eq!(world.landing_on(5), None);
    assert_eq!(world.casting_of(5), None);
    assert_eq!(world.motion_of(9), own_motion);
    // The former actor's delayed landing cannot complete the new one's cast.
    game(&mut world, WorldEvent::SpellEffect(landing.clone()));
    assert_eq!(world.completed_cast_of(5), None);
    // New received activity still works and has a later motion identity.
    game(&mut world, began(44));
    landing.spell_id = 44;
    game(&mut world, WorldEvent::SpellEffect(landing));
    assert_eq!(world.completed_cast_of(5).unwrap().spell_id, 44);
    assert!(world.completed_cast_of(5).unwrap().count > own_motion.unwrap().count);
}

#[test]
fn a_cast_completes_when_its_spell_lands_while_it_is_under_way() {
    use std::time::Duration;
    let mut world = admitted();
    let start = Instant::now();
    let at = |world: &mut ClientWorld, event, seconds: f32| {
        world.apply(
            &WorldUpdate::Game(event),
            start + Duration::from_secs_f32(seconds),
            &NoSpells,
        )
    };
    let began = |caster_id, spell_id| {
        WorldEvent::Spell(SpellUpdate::Began {
            caster_id,
            spell_id,
            duration_ms: 3000,
        })
    };
    let landing = |caster_id| {
        let mut landing = effect(5, 0);
        landing.caster_id = caster_id;
        WorldEvent::SpellEffect(landing)
    };
    // A landing with no cast under way completes nothing.
    at(&mut world, landing(5), 0.0);
    assert_eq!(world.completed_cast_of(5), None);
    // Its landing completes it, whoever it lands on, after the caster's
    // last motion.
    game(&mut world, swing(5, 5));
    at(&mut world, began(5, 42), 0.0);
    assert_eq!(world.completed_cast_of(5), None);
    at(&mut world, landing(5), 2.5);
    let done = world.completed_cast_of(5).unwrap();
    assert_eq!(done.spell_id, 42);
    assert!(done.count > world.motion_of(5).unwrap().count);
    // The landing that follows for the same cast completes nothing more.
    at(&mut world, landing(5), 2.6);
    assert_eq!(world.completed_cast_of(5), Some(done));
    // Nor does one after the cast ran a second past its duration, nor after
    // an interruption, a death or the caster's next beginning.
    at(&mut world, began(5, 43), 10.0);
    at(&mut world, landing(5), 14.0);
    at(&mut world, began(5, 43), 20.0);
    world.tick(start + Duration::from_secs(25), &NoSpells);
    at(&mut world, landing(5), 22.0);
    at(&mut world, began(5, 43), 30.0);
    at(
        &mut world,
        WorldEvent::Spell(SpellUpdate::Interrupted {
            caster_id: 5,
            message_id: 439,
            caster_name: None,
        }),
        31.0,
    );
    at(&mut world, landing(5), 31.5);
    assert_eq!(world.completed_cast_of(5), Some(done));
    at(&mut world, began(5, 43), 40.0);
    at(&mut world, began(5, 44), 40.5);
    at(&mut world, landing(5), 41.0);
    assert_eq!(
        world.completed_cast_of(5).map(|done| done.spell_id),
        Some(44)
    );
    let last = world.completed_cast_of(5);
    at(&mut world, began(5, 42), 50.0);
    game(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 5,
            killer_id: 9,
            corpse_id: 5,
            bind_zone_id: 0,
            corpse_name: None,
        }),
    );
    at(&mut world, landing(5), 51.0);
    assert_eq!(world.completed_cast_of(5), last);
    // A spawn not in view completes nothing, and one leaving forgets its
    // own.
    at(&mut world, began(77, 42), 60.0);
    at(&mut world, landing(77), 61.0);
    assert_eq!(world.completed_cast_of(77), None);
    game(&mut world, WorldEvent::Despawn(5));
    assert_eq!(world.completed_cast_of(5), None);
    // The player's own goes with the zone.
    at(&mut world, began(9, 44), 70.0);
    at(&mut world, landing(9), 71.0);
    assert_eq!(
        world.completed_cast_of(9).map(|done| done.spell_id),
        Some(44)
    );
    game(&mut world, entered(2));
    assert_eq!(world.completed_cast_of(9), None);
}

#[test]
fn the_players_own_cast_ends_where_their_cast_bar_does() {
    let mut world = ClientWorld::default();
    let mut caster = player(9);
    caster.memorized_spells[0] = Some(42);
    game(
        &mut world,
        WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 1,
            zone: "qeytoqrg".into(),
            player: Box::new(caster),
            far_clip: None,
            server: crate::server_rules::Server::EqEmu,
            zone_id: 0,
        },
    );
    connection(&mut world, true, false);
    let began = WorldEvent::Spell(SpellUpdate::Began {
        caster_id: 9,
        spell_id: 42,
        duration_ms: 3000,
    });
    let landing = || {
        let mut landing = effect(5, 0);
        landing.caster_id = 9;
        WorldEvent::SpellEffect(landing)
    };
    // A gem's refresh ends it, and so does the spell's mana, as TAKP ends
    // every cast, landed or not, and EQEmu a fizzle; neither completes it,
    // so a landing after them plays nothing.
    for end in [
        SpellUpdate::BarRefresh {
            slot: 0,
            spell_id: 42,
            reduction_ms: 0,
        },
        SpellUpdate::Mana {
            spell_id: 42,
            keep_casting: false,
        },
    ] {
        game(&mut world, began.clone());
        game(&mut world, WorldEvent::Spell(end));
        game(&mut world, landing());
        assert_eq!(world.completed_cast_of(9), None);
    }
    // Its landing first completes it.
    game(&mut world, began);
    game(&mut world, landing());
    assert_eq!(
        world.completed_cast_of(9).map(|done| done.spell_id),
        Some(42)
    );
}

#[test]
fn the_profile_restores_gem_timers_and_vitals_at_admission() {
    let mut world = ClientWorld::default();
    let mut caster = player(9);
    caster.memorized_spells[0] = Some(42);
    caster.spell_refresh_ms = Some([5000, 0, 0, 0, 0, 0, 0, 0]);
    caster.mana = 30;
    let now = Instant::now();
    world.apply(
        &WorldUpdate::Game(WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 1,
            zone: "qeytoqrg".into(),
            player: Box::new(caster),
            far_clip: None,
            server: crate::server_rules::Server::EqEmu,
            zone_id: 0,
        }),
        now,
        &NoSpells,
    );
    assert_eq!(
        gem_remaining(&world, 42, now),
        std::time::Duration::from_secs(5)
    );
    assert_eq!(world.vitals().mana, Some(30));
    assert_eq!(world.vitals().experience, None);
}

#[test]
fn a_book_change_holds_until_confirmed_and_every_reply_counts() {
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::BookAction(crate::BookActionStatus::Preparing),
    );
    game(
        &mut world,
        WorldEvent::BookAction(crate::BookActionStatus::Preparing),
    );
    assert_eq!(world.book_action_revision(), 2);
    assert_eq!(
        world.book_action(),
        Some(&crate::BookActionStatus::Preparing)
    );
    game(
        &mut world,
        WorldEvent::BookAction(crate::BookActionStatus::Confirmed),
    );
    assert!(world.book_action().is_none());
    // A zone transfer drops a change still in flight.
    game(
        &mut world,
        WorldEvent::BookAction(crate::BookActionStatus::AwaitingReply),
    );
    game(&mut world, transfer_offered());
    assert!(world.book_action().is_none());
}

#[test]
fn a_received_gem_clear_changes_the_slot_without_finishing_an_edit() {
    use crate::BookActionStatus;

    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::Spell(SpellUpdate::Slot {
            slot: 0,
            spell_id: 42,
            mode: 1,
        }),
    );
    game(
        &mut world,
        WorldEvent::BookAction(BookActionStatus::Submitted),
    );
    game(
        &mut world,
        WorldEvent::Spell(SpellUpdate::Slot {
            slot: 0,
            spell_id: 73,
            mode: 2,
        }),
    );
    assert_eq!(world.gem(0), None);
    assert_eq!(world.book_action(), Some(&BookActionStatus::Submitted));
}

/// A worn chest that gives 100 HP.
fn chest() -> crate::inventory::InventoryItem {
    use crate::inventory::{InventoryItem, InventorySlot, ItemActivation, ItemPlacement};
    InventoryItem {
        activation: ItemActivation::default(),
        scroll_spell: None,
        book: None,
        rules: ItemPlacement {
            item_type: 10,
            ..ItemPlacement::default()
        },
        slot: InventorySlot(17),
        details: crate::ItemDetails {
            base_held_model: None,
            equipment: Some(crate::EquipmentRules::default()),
            bonuses: Some(crate::ItemBonuses {
                hit_points: 100,
                ..crate::ItemBonuses::default()
            }),
            id: 1,
            name: "Chest".into(),
            lore: String::new(),
            weight_tenths: 10,
            slots: 1 << 17,
            classes: u32::MAX,
            races: u32::MAX,
            flags: Vec::new(),
            stats: Vec::new(),
            price: None,
            icon: None,
        },
        stack_count: None,
        charges: 0,
        bag_slots: 0,
        augments: Default::default(),
    }
}

fn hit_points(spawn_id: u16, current: i32, maximum: i32) -> WorldEvent {
    WorldEvent::HitPoints {
        spawn_id,
        current,
        maximum,
        items: crate::ItemHitPoints::LeftOut,
    }
}

fn inventory(items: Vec<crate::inventory::InventoryItem>) -> WorldEvent {
    WorldEvent::Inventory(crate::inventory::InventoryUpdate::Snapshot(items))
}

#[test]
fn shown_hp_adds_back_what_equipped_items_give() {
    let mut world = admitted();
    assert!(game(&mut world, inventory(vec![chest()])).inventory);
    // Alive at 80 of 250 with a +100 HP chest, the server reports -20 of 150.
    game(&mut world, hit_points(9, -20, 150));
    assert_eq!(world.hit_points(), Some((80, 250)));
    assert_eq!(world.health(9), Some(32));
    // Taking the chest off leaves the last report short of its bonus until the
    // server reports again, as in the official client.
    game(&mut world, inventory(Vec::new()));
    assert_eq!(world.hit_points(), Some((0, 150)));
    assert_eq!(world.health(9), Some(0));
    // Another spawn's report is not the player's.
    assert!(game(&mut world, hit_points(5, 1, 2)).ignored());
    assert_eq!(world.hit_points(), Some((0, 150)));
}

#[test]
fn a_swapped_item_counts_in_the_shown_hp_at_once() {
    use crate::inventory::{InventorySlot, InventoryUpdate::Prediction};
    let mut world = admitted();
    let mut packed = chest();
    packed.slot = InventorySlot(22);
    game(&mut world, inventory(vec![packed.clone()]));
    game(&mut world, hit_points(9, 150, 150));
    assert_eq!(world.hit_points(), Some((150, 150)));
    assert!(world.hit_points_settled());
    for (items, shown) in [(vec![chest()], 250), (vec![packed], 150)] {
        game(&mut world, WorldEvent::Inventory(Prediction(items.clone())));
        assert_eq!(world.hit_points(), Some((shown, shown)));
        // The server's report of the swap comes before the swap is settled.
        game(&mut world, hit_points(9, 150, 150));
        assert_eq!(world.hit_points(), Some((shown, shown)));
        assert!(world.hit_points_settled());
        assert_eq!(world.counted_hit_points(), None);
        game(&mut world, inventory(items));
        assert_eq!(world.hit_points(), Some((shown, shown)));
        assert!(world.hit_points_settled());
    }
}

#[test]
fn signed_counted_hp_keeps_display_zero_and_death_as_separate_facts() {
    let mut world = admitted();
    assert_eq!(world.counted_hit_points(), None);
    game(&mut world, hit_points(9, -20, 150));
    // A report without equipment facts cannot establish the full signed HP.
    assert_eq!(world.counted_hit_points(), None);
    game(&mut world, inventory(vec![chest()]));
    assert_eq!(world.counted_hit_points(), Some(80));
    assert_eq!(world.vitals().reported_hp.unwrap().current, -20);
    game(&mut world, inventory(Vec::new()));
    for current in [1, 0, -1, -20, 15] {
        game(&mut world, hit_points(9, current, 150));
        assert_eq!(world.counted_hit_points(), Some(i64::from(current)));
        assert!(!world.is_dead());
    }
    game(&mut world, hit_points(9, 1, 150));
    assert_eq!(world.health(9), Some(0));
    assert_eq!(world.counted_hit_points(), Some(1));
    // A positive report after a real death remains a report, not recovery.
    game(
        &mut world,
        WorldEvent::ZoningAnswer(Admitted {
            session_id: 1,
            event: ZoningAnswer::DeathBind,
        }),
    );
    game(&mut world, hit_points(9, 15, 150));
    assert_eq!(world.counted_hit_points(), Some(15));
    assert!(world.is_dead());
    assert_eq!(world.hit_points(), Some((0, 150)));
    game(&mut world, entered(2));
    assert_eq!(world.counted_hit_points(), None);
}

#[test]
fn the_players_health_follows_their_hp_report_once_there_is_one() {
    let mut world = admitted();
    // Before any report, the server's percent is the player's health.
    game(
        &mut world,
        WorldEvent::HealthPercent {
            spawn_id: 9,
            percent: 40,
        },
    );
    assert_eq!(world.health(9), Some(40));
    // EQMac's own update with a +100 HP chest: 175 of 250, sent as 75 of 250
    // (the current without the chest), whose percent alone says 30.
    assert!(game(&mut world, inventory(vec![chest()])).inventory);
    game(
        &mut world,
        WorldEvent::HitPoints {
            spawn_id: 9,
            current: 75,
            maximum: 250,
            items: crate::ItemHitPoints::LeftOutOfCurrent,
        },
    );
    assert_eq!(world.hit_points(), Some((175, 250)));
    assert_eq!(world.health(9), Some(70));
    game(
        &mut world,
        WorldEvent::HealthPercent {
            spawn_id: 9,
            percent: 30,
        },
    );
    assert_eq!(world.health(9), Some(70));
}

#[test]
fn the_dead_show_no_hp_and_a_new_admission_forgets_the_report() {
    let mut world = admitted();
    game(&mut world, hit_points(9, 75, 150));
    game(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 9,
            killer_id: 0,
            corpse_id: 10,
            bind_zone_id: 2,
            corpse_name: None,
        }),
    );
    assert_eq!(world.hit_points(), Some((0, 150)));
    assert_eq!(world.health(9), Some(0));
    game(&mut world, entered(2));
    assert_eq!(world.hit_points(), None);
    assert_eq!(world.vitals().reported_hp, None);
}

/// Player 9 admitted in session 1 with these capabilities, and told the
/// HP at which the server takes them as dead (-11).
fn bleeding(capabilities: Vec<crate::Capability>) -> ClientWorld {
    let mut world = ClientWorld::default();
    game(
        &mut world,
        WorldEvent::Entered {
            capabilities,
            choices: Vec::new(),
            session_id: 1,
            zone: "qeytoqrg".into(),
            player: Box::new(player(9)),
            far_clip: None,
            server: crate::server_rules::Server::EqEmu,
            zone_id: 0,
        },
    );
    connection(&mut world, true, false);
    game(&mut world, WorldEvent::DeathThreshold(-11));
    world
}

/// `EQMac`'s report of the player's HP, whose current leaves out what items
/// add.
fn eqmac_hp(current: i32) -> WorldEvent {
    WorldEvent::HitPoints {
        spawn_id: 9,
        current,
        maximum: 150,
        items: crate::ItemHitPoints::LeftOutOfCurrent,
    }
}

#[test]
fn a_report_at_the_threshold_with_the_items_added_says_the_player_bled_out() {
    let mut world = bleeding(vec![crate::Capability::BleedingOut]);
    // Before the inventory comes, what the items add is unknown: the
    // server's -11 could be a player alive in HP gear.
    game(&mut world, eqmac_hp(-11));
    assert_eq!(world.bled_out(), None);
    // With the +100 HP chest counted, -110 is -10, alive, and -111 is -11.
    game(&mut world, inventory(vec![chest()]));
    game(&mut world, eqmac_hp(-110));
    assert_eq!(world.bled_out(), None);
    game(&mut world, eqmac_hp(-111));
    assert_eq!(world.bled_out(), Some(-11));
    // A front end reports it once, and the server's next report asks again
    // until a death is named.
    assert_eq!(world.take_bled_out(), Some(-11));
    assert_eq!(world.take_bled_out(), None);
    game(&mut world, eqmac_hp(-112));
    assert_eq!(world.bled_out(), Some(-12));
    // A heal before anyone reported it takes it back.
    game(&mut world, eqmac_hp(-50));
    assert_eq!(world.bled_out(), None);
}

#[test]
fn a_bleed_out_counts_the_gear_as_it_was_last_changed() {
    use crate::inventory::{InventorySlot, InventoryUpdate::Prediction};
    let mut world = bleeding(vec![crate::Capability::BleedingOut]);
    game(&mut world, inventory(vec![chest()]));
    // Taken off, and no word of it comes: the EQMac servers answer a move
    // only when they refuse it.
    let mut packed = chest();
    packed.slot = InventorySlot(22);
    game(&mut world, WorldEvent::Inventory(Prediction(vec![packed])));
    game(&mut world, eqmac_hp(-10));
    assert_eq!(world.bled_out(), None);
    game(&mut world, eqmac_hp(-11));
    assert_eq!(world.bled_out(), Some(-11));
    // Put on again, it adds its 100.
    game(&mut world, WorldEvent::Inventory(Prediction(vec![chest()])));
    game(&mut world, eqmac_hp(-110));
    assert_eq!(world.bled_out(), None);
    game(&mut world, eqmac_hp(-111));
    assert_eq!(world.bled_out(), Some(-11));
}

#[test]
fn only_a_server_type_that_takes_the_clients_word_hears_of_a_bleed_out() {
    let mut world = bleeding(Vec::new());
    game(&mut world, inventory(Vec::new()));
    game(&mut world, eqmac_hp(-20));
    assert_eq!(world.bled_out(), None);
}

#[test]
fn the_dead_bleed_out_no_more_and_an_admission_forgets_the_threshold() {
    let mut world = bleeding(vec![crate::Capability::BleedingOut]);
    game(&mut world, inventory(Vec::new()));
    game(&mut world, eqmac_hp(-11));
    assert_eq!(world.bled_out(), Some(-11));
    // The player's death, the session's or the server's, ends it.
    game(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 9,
            killer_id: 0,
            corpse_id: 9,
            bind_zone_id: 0,
            corpse_name: None,
        }),
    );
    assert_eq!(world.bled_out(), None);
    game(&mut world, eqmac_hp(-12));
    assert_eq!(world.bled_out(), None);
    // A new admission waits for the session to name the threshold again.
    game(
        &mut world,
        WorldEvent::Entered {
            capabilities: vec![crate::Capability::BleedingOut],
            choices: Vec::new(),
            session_id: 2,
            zone: "qeynos".into(),
            player: Box::new(player(9)),
            far_clip: None,
            server: crate::server_rules::Server::EqEmu,
            zone_id: 0,
        },
    );
    game(&mut world, inventory(Vec::new()));
    game(&mut world, eqmac_hp(-11));
    assert_eq!(world.bled_out(), None);
}

#[test]
fn the_inventory_lasts_until_the_admission_or_session_ends() {
    let held = |world: &ClientWorld| !world.inventory().items().is_empty();
    let mut world = admitted();
    game(&mut world, inventory(vec![chest()]));
    // Zoning, dying and a dropped connection that will come back keep it.
    game(&mut world, transfer_offered());
    connection(&mut world, false, false);
    assert!(held(&world));
    // A new admission waits for the server to send it again.
    game(&mut world, entered(2));
    assert!(!held(&world));
    game(&mut world, inventory(vec![chest()]));
    connection(&mut world, false, true);
    assert!(!held(&world));
    let mut world = admitted();
    game(&mut world, inventory(vec![chest()]));
    game(&mut world, WorldEvent::Camp(CampStatus::Camped));
    assert!(!held(&world));
}

#[test]
fn the_target_follows_the_choice_and_the_sessions_word_on_it() {
    let mut world = admitted();
    let state = |revision, spawn_id| eq_network_game::targets::TargetState {
        revision,
        spawn_id,
        available: true,
    };
    world.select_target(Some(5));
    assert_eq!(world.target().selected, Some(5));
    assert!(!world.target().sent);
    // News of another choice is not this one's.
    assert!(
        game(
            &mut world,
            WorldEvent::TargetAnswer(Admitted {
                session_id: 2,
                event: TargetAnswer::Sent {
                    request_id: 1,
                    state: state(1, Some(5))
                }
            })
        )
        .ignored()
    );
    assert!(
        !game(
            &mut world,
            WorldEvent::TargetAnswer(Admitted {
                session_id: 1,
                event: TargetAnswer::Sent {
                    request_id: 1,
                    state: state(1, Some(5))
                }
            })
        )
        .ignored()
    );
    assert!(world.target().sent);
    world.select_target(Some(4));
    let refusal = |session_id, request_id, spawn_id| {
        WorldEvent::TargetAnswer(Admitted {
            session_id,
            event: TargetAnswer::Rejected {
                request_id,
                spawn_id,
                state: Some(state(1, Some(5))),
                reason: "Too far away".into(),
            },
        })
    };
    assert!(game(&mut world, refusal(2, 2, Some(4))).ignored());
    assert!(game(&mut world, refusal(1, 1, Some(4))).ignored());
    assert!(!game(&mut world, refusal(1, 2, Some(4))).ignored());
    assert_eq!(
        world.target().selected,
        Some(5),
        "restore session authority"
    );
    assert!(world.target_intent().is_some());
}

fn target_changed(
    session_id: u64,
    request_id: u64,
    revision: u64,
    spawn_id: Option<u16>,
    available: bool,
) -> WorldEvent {
    WorldEvent::TargetAnswer(Admitted {
        session_id,
        event: TargetAnswer::Changed {
            request_id,
            state: eq_network_game::targets::TargetState {
                revision,
                spawn_id,
                available,
            },
        },
    })
}

#[test]
fn a_server_target_of_a_refused_or_hidden_body_type_is_kept() {
    let mut world = admitted();
    let mut controller = spawn(6);
    controller.body_type = Some(65);
    game(&mut world, WorldEvent::Spawns(vec![controller]));
    let state = world.spawn(6).unwrap().state.clone();
    assert!(world.refuses_target(&state) && world.hides_by_body(&state));
    // Hidden by its body type apart from invisibility (R44, 0x480409), so
    // See Invisible does not reveal it and can_see keeps it.
    game(
        &mut world,
        WorldEvent::SightAnswer(Admitted {
            session_id: 1,
            event: SightAnswer::Observer {
                sees_invisible: true,
            },
        }),
    );
    assert!(world.can_see(&state) && world.hides_by_body(&state));
    // R44 (e): nothing drops a target the program holds by its body type.
    game(&mut world, target_changed(1, 0, 1, Some(6), true));
    assert_eq!(world.target().selected, Some(6));
    assert!(!world.target_stale());
    // The Mac-era generation hides and refuses nothing by body type.
    world.carry_as(crate::GameDialect::EqMac);
    assert!(!world.refuses_target(&state) && !world.hides_by_body(&state));
    assert!(world.interacts_with(&state));
}

#[test]
fn server_targets_and_clears_project_without_becoming_local_requests() {
    let mut world = admitted();
    game(&mut world, WorldEvent::Spawns(vec![spawn(6)]));
    // Raw wire facts alone are not admission-scoped authority.
    game(&mut world, WorldEvent::Target(Some(5)));
    assert_eq!(world.target().selected, None);
    for (revision, selected) in [(1, Some(5)), (2, Some(6)), (3, None)] {
        game(&mut world, target_changed(1, 0, revision, selected, true));
        assert_eq!(world.target().selected, selected);
        assert!(world.target().server_selected);
        let intent = world.target_intent().unwrap();
        assert_eq!((intent.revision, intent.spawn_id), (revision, selected));
    }
    assert!(game(&mut world, target_changed(1, 0, 2, Some(6), true)).ignored());
    assert_eq!(world.target().selected, None);
}

#[test]
fn older_same_id_submission_cannot_acknowledge_a_newer_pending_choice() {
    let mut world = admitted();
    game(&mut world, WorldEvent::Spawns(vec![spawn(6)]));
    for selected in [5, 6, 5] {
        world.select_target(Some(selected));
    }
    game(
        &mut world,
        WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: TargetAnswer::Sent {
                request_id: 1,
                state: eq_network_game::targets::TargetState {
                    revision: 1,
                    spawn_id: Some(5),
                    available: true,
                },
            },
        }),
    );
    assert_eq!(world.target().selected, Some(5));
    assert!(!world.target().sent);
    assert_eq!(world.target_intent(), None);
    game(&mut world, target_changed(1, 1, 2, Some(6), true));
    assert_eq!(
        world.target().selected,
        Some(5),
        "newer local choice stays pending"
    );
    assert_eq!(world.target_intent(), None);
    game(
        &mut world,
        WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: TargetAnswer::Sent {
                request_id: 3,
                state: eq_network_game::targets::TargetState {
                    revision: 3,
                    spawn_id: Some(5),
                    available: true,
                },
            },
        }),
    );
    assert!(world.target().sent);
    assert_eq!(world.target_intent().unwrap().revision, 3);
    game(&mut world, target_changed(1, 3, 4, None, true));
    assert_eq!(world.target().selected, None);
}

#[test]
fn unknown_server_target_resolves_once_and_never_rebinds_a_replacement() {
    let mut world = admitted();
    game(&mut world, target_changed(1, 0, 1, Some(44), false));
    assert_eq!(world.target().selected, Some(44));
    assert!(world.target_stale());
    assert_eq!(world.target_intent(), None);
    game(&mut world, WorldEvent::Spawns(vec![spawn(44)]));
    game(&mut world, target_changed(1, 0, 2, Some(44), true));
    assert!(world.target_intent().is_some());
    game(&mut world, WorldEvent::Spawns(vec![spawn(44)]));
    assert_eq!(
        world.target_intent(),
        None,
        "local incarnation changed already"
    );
    game(&mut world, target_changed(1, 0, 3, Some(44), false));
    game(&mut world, WorldEvent::Spawns(vec![spawn(44)]));
    assert!(world.target_stale());
    assert_eq!(world.target_intent(), None);
    game(&mut world, target_changed(1, 0, 4, Some(44), true));
    assert!(
        world.target_intent().is_some(),
        "fresh explicit authority can select it"
    );
}

#[test]
fn late_target_projections_do_not_repopulate_a_lost_or_new_admission() {
    let mut world = admitted();
    game(&mut world, target_changed(1, 0, 1, Some(5), true));
    connection(&mut world, false, false);
    assert!(game(&mut world, target_changed(1, 0, 2, Some(5), true)).ignored());
    assert_eq!(world.target().selected, None);
    game(&mut world, entered(2));
    assert!(game(&mut world, target_changed(1, 0, 3, Some(5), true)).ignored());
    assert_eq!(world.target_intent(), None);
    game(&mut world, target_changed(2, 0, 0, None, true));
    connection(&mut world, true, false);
    assert_eq!(world.target_intent().unwrap().spawn_id, None);
}

#[test]
fn target_projection_stages_between_entered_and_connected_but_not_after_reset() {
    let mut world = ClientWorld::default();
    game(&mut world, entered(1));
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    assert!(!game(&mut world, target_changed(1, 0, 1, Some(5), true)).ignored());
    assert_eq!(world.target().selected, Some(5));
    assert_eq!(world.target_intent(), None, "not connected yet");
    connection(&mut world, true, false);
    assert_eq!(world.target_intent().unwrap().spawn_id, Some(5));
    connection(&mut world, false, false);
    connection(&mut world, true, false);
    assert!(game(&mut world, target_changed(1, 0, 2, Some(5), true)).ignored());
    assert_eq!(
        world.target_intent(),
        None,
        "Connected alone cannot reopen old projections"
    );
}

#[test]
fn a_shared_gate_refusal_does_not_invent_a_processed_selection_sequence() {
    let mut world = admitted();
    game(&mut world, target_changed(1, 0, 1, Some(5), true));
    world.select_target(None);
    game(
        &mut world,
        WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: TargetAnswer::Rejected {
                request_id: 1,
                spawn_id: None,
                state: None,
                reason: "Action held".into(),
            },
        }),
    );
    assert_eq!(world.target().selected, Some(5));
    assert_eq!(world.target_intent().unwrap().revision, 1);
    assert!(!game(&mut world, target_changed(1, 0, 2, None, true)).ignored());
    assert_eq!(world.target_intent().unwrap().spawn_id, None);
}

#[test]
fn a_local_target_receipt_cannot_bind_a_spawn_replaced_while_the_choice_waited() {
    let mut world = admitted();
    world.select_target(Some(5));
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    assert!(world.target_stale());
    game(
        &mut world,
        WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: TargetAnswer::Sent {
                request_id: 1,
                state: eq_network_game::targets::TargetState {
                    revision: 1,
                    spawn_id: Some(5),
                    available: true,
                },
            },
        }),
    );
    assert_eq!(world.target().selected, Some(5));
    assert!(
        world.target_stale(),
        "submission is not a fresh choice of the replacement"
    );
    assert_eq!(world.target_intent(), None);
    // An explicit choice after observing the replacement is fresh.
    world.select_target(Some(5));
    game(
        &mut world,
        WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: TargetAnswer::Sent {
                request_id: 2,
                state: eq_network_game::targets::TargetState {
                    revision: 2,
                    spawn_id: Some(5),
                    available: true,
                },
            },
        }),
    );
    assert!(!world.target_stale());
    assert_eq!(world.target_intent().unwrap().revision, 2);
}

#[test]
fn a_target_goes_stale_on_hide_or_replacement_and_clears_on_despawn() {
    let mut world = admitted();
    world.select_target(Some(9));
    assert!(!world.target_stale(), "the player choosing themselves");
    world.select_target(Some(5));
    assert!(!world.target_stale());
    game(
        &mut world,
        WorldEvent::Visibility {
            spawn_id: 5,
            state: crate::vision::Invisibility::Titanium(1),
        },
    );
    assert!(world.target_stale());
    world.select_target(Some(5));
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    assert!(world.target_stale(), "replaced under the same ID");
    world.select_target(Some(5));
    assert!(!world.target_stale());
    game(&mut world, WorldEvent::Despawn(5));
    assert_eq!(world.target().selected, None);
    assert!(!world.target_stale());
}

#[test]
fn every_reset_forgets_the_target() {
    let mut world = admitted();
    world.select_target(Some(5));
    connection(&mut world, false, false);
    assert_eq!(world.target().selected, None);
    let mut world = admitted();
    world.select_target(Some(5));
    game(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 9,
            killer_id: 0,
            corpse_id: 10,
            bind_zone_id: 2,
            corpse_name: None,
        }),
    );
    assert_eq!(world.target().selected, None);
}

#[test]
fn consider_colors_last_while_the_spawn_does() {
    let consider = |target_id| {
        WorldEvent::Consideration(crate::combat::Consideration {
            target_id,
            faction: 5,
            color: ConColor::Red,
            hit_points: None,
        })
    };
    let mut world = admitted();
    game(&mut world, consider(5));
    assert_eq!(world.considered(5), Some(ConColor::Red));
    // A spawn replacing it has not been considered.
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    assert_eq!(world.considered(5), None);
    game(&mut world, consider(5));
    game(&mut world, WorldEvent::Despawn(5));
    assert_eq!(world.considered(5), None);
    game(&mut world, consider(5));
    game(&mut world, entered(2));
    assert_eq!(world.considered(5), None);
}

#[test]
fn classic_npc_consider_uses_current_levels_without_overwriting_the_reply() {
    let mut world = admitted();
    change_rules(&mut world, |rules| rules.considers_by_level.value = true);
    let guard = SpawnState {
        body_type: None,
        name: "a_guard".into(),
        level: 20,
        ..spawn(5)
    };
    game(&mut world, WorldEvent::Spawns(vec![guard.clone()]));
    assert_eq!(world.consider_color(5), None);

    let reply = crate::combat::Consideration {
        target_id: 5,
        faction: 9,
        color: ConColor::Other(77),
        hit_points: None,
    };
    assert_eq!(
        game(&mut world, WorldEvent::Consideration(reply)).notices,
        [Notice::Consideration {
            consideration: reply,
            name: Some("a_guard".into()),
            color: Some(ConColor::Red),
        }],
    );
    assert_eq!(world.considered(5), Some(ConColor::Other(77)));
    assert_eq!(world.consider_color(5), Some(ConColor::Red));

    game(
        &mut world,
        WorldEvent::Level {
            current: 20,
            previous: 1,
            experience: 0,
        },
    );
    assert_eq!(world.consider_color(5), Some(ConColor::White));
    assert_eq!(world.considered(5), Some(ConColor::Other(77)));

    // The next zone clears the old reply.
    game(&mut world, entered(2));
    change_rules(&mut world, |rules| rules.considers_by_level.value = true);
    game(&mut world, WorldEvent::Spawns(vec![guard.clone()]));
    assert_eq!(world.considered(5), None);
    game(&mut world, WorldEvent::Consideration(reply));
    assert_eq!(world.consider_color(5), Some(ConColor::Red));

    // A server without the rule shows its reply.
    world.restart();
    game(&mut world, entered(3));
    game(&mut world, WorldEvent::Spawns(vec![guard]));
    game(&mut world, WorldEvent::Consideration(reply));
    assert_eq!(world.consider_color(5), None);
    let reply = crate::combat::Consideration {
        color: ConColor::Blue,
        ..reply
    };
    game(&mut world, WorldEvent::Consideration(reply));
    assert_eq!(world.consider_color(5), Some(ConColor::Blue));
}

#[test]
fn classic_consider_uses_the_reply_when_either_level_is_unavailable() {
    for (own_level, target_level) in [(1, None), (1, Some(0)), (0, Some(20))] {
        let mut world = admitted();
        change_rules(&mut world, |rules| rules.considers_by_level.value = true);
        game(
            &mut world,
            WorldEvent::Level {
                current: own_level,
                previous: 1,
                experience: 0,
            },
        );
        if let Some(level) = target_level {
            game(
                &mut world,
                WorldEvent::Spawns(vec![SpawnState { level, ..spawn(5) }]),
            );
        }
        let mut reply = crate::combat::Consideration {
            target_id: 5,
            faction: 9,
            color: ConColor::Blue,
            hit_points: None,
        };
        game(&mut world, WorldEvent::Consideration(reply));
        assert_eq!(world.consider_color(5), Some(ConColor::Blue));

        reply.color = ConColor::Other(77);
        game(&mut world, WorldEvent::Consideration(reply));
        assert_eq!(world.consider_color(5), None);
        assert_eq!(world.considered(5), Some(ConColor::Other(77)));
    }
}

fn coins(platinum: u32, gold: u32, silver: u32, copper: u32) -> Coins {
    Coins {
        platinum,
        gold,
        silver,
        copper,
    }
}

#[test]
fn a_corpse_fills_while_open_and_closes_when_the_server_says() {
    use crate::loot::{LootResponse, LootUpdate};
    let mut world = admitted();
    let loot = |update| WorldEvent::Loot(update);
    // News about a corpse the player did not open is no one's.
    assert!(game(&mut world, loot(LootUpdate::Closed)).ignored());
    world.open_loot(9);
    let mut item = chest();
    item.slot = crate::inventory::InventorySlot(22);
    game(
        &mut world,
        loot(LootUpdate::Item {
            place: 0,
            item: Box::new(item),
        }),
    );
    game(&mut world, loot(LootUpdate::Listed { corpse_id: 8 }));
    assert!(!world.loot().unwrap().listed, "another corpse's listing");
    game(&mut world, loot(LootUpdate::Listed { corpse_id: 9 }));
    assert!(world.loot().unwrap().listed);
    let taken = |accepted| loot(LootUpdate::Taken { place: 0, accepted });
    game(&mut world, taken(false));
    assert!(world.loot().unwrap().items.contains_key(&0));
    game(&mut world, taken(true));
    assert!(world.loot().unwrap().items.is_empty());
    game(&mut world, loot(LootUpdate::Closed));
    assert!(world.loot().is_none());
    // A refusal closes it too.
    world.open_loot(9);
    game(
        &mut world,
        loot(LootUpdate::Opened {
            response: LootResponse::TooFar,
            coins: Coins::default(),
        }),
    );
    assert!(world.loot().is_none());
    // And the zone's end.
    world.open_loot(9);
    game(&mut world, entered(2));
    assert!(world.loot().is_none());
}

#[test]
fn loot_grant_is_separate_from_request_items_and_listing() {
    use crate::loot::{LootResponse, LootUpdate};
    let mut world = admitted();
    world.open_loot(9);
    assert!(!world.loot().unwrap().granted);
    game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Item {
            place: 0,
            item: Box::new(chest()),
        }),
    );
    game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Listed { corpse_id: 9 }),
    );
    assert!(world.loot().unwrap().listed);
    assert!(!world.loot().unwrap().granted);
    game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Opened {
            response: LootResponse::Normal,
            coins: Coins::default(),
        }),
    );
    assert!(world.loot().unwrap().granted);
    world.close_loot();
    world.open_loot(10);
    let loot = world.loot().unwrap();
    assert_eq!(loot.corpse_id, 10);
    assert!(!loot.granted);
    assert!(!loot.listed);
    assert!(loot.items.is_empty());
}

#[test]
fn loot_grant_opens_before_an_empty_or_delayed_listing_and_keeps_denial_feedback() {
    use crate::loot::{LootResponse, LootUpdate};
    let mut world = admitted();
    world.open_loot(9);
    let revision = world.inventory().revision();
    let changes = game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Opened {
            response: LootResponse::Normal,
            coins: Coins::default(),
        }),
    );
    assert!(changes.trade);
    let loot = world.loot().unwrap();
    assert!(loot.granted);
    assert!(!loot.listed);
    assert!(loot.items.is_empty());
    assert_eq!(world.inventory().revision(), revision);
    for response in [
        LootResponse::SomeoneElse,
        LootResponse::NotAtThisTime,
        LootResponse::Hostiles,
        LootResponse::TooFar,
        LootResponse::Other(255),
    ] {
        world.open_loot(9);
        let changes = game(
            &mut world,
            WorldEvent::Loot(LootUpdate::Opened {
                response,
                coins: Coins::default(),
            }),
        );
        assert!(world.loot().is_none());
        assert_eq!(changes.notices, [Notice::LootRefused(response)]);
    }
}

#[test]
fn loot_receipt_then_refusal_never_reports_delivery() {
    use crate::loot::LootUpdate;
    let mut world = admitted();
    game(&mut world, inventory(Vec::new()));
    world.open_loot(9);
    game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Item {
            place: 0,
            item: Box::new(chest()),
        }),
    );
    game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Listed { corpse_id: 9 }),
    );
    let changes = game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Acknowledged { place: 0 }),
    );
    assert!(matches!(
        changes.replies[..],
        [Reply::LootReceived { place: 0 }]
    ));
    assert!(world.loot().unwrap().items.is_empty());
    assert!(world.inventory().items().is_empty());
    let changes = game(&mut world, WorldEvent::Loot(LootUpdate::Closed));
    assert_eq!(changes.replies, [] as [Reply; 0]);
    assert!(world.loot().is_none());
    assert!(world.inventory().items().is_empty());
}

#[test]
fn loot_items_arrive_only_through_inventory_even_after_close() {
    use crate::{
        inventory::{InventorySlot, InventoryUpdate},
        loot::LootUpdate,
    };
    let mut world = admitted();
    game(&mut world, inventory(Vec::new()));
    world.open_loot(9);
    let mut item = chest();
    item.slot = InventorySlot::CURSOR;
    game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Item {
            place: 0,
            item: Box::new(item.clone()),
        }),
    );
    let receipt = game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Acknowledged { place: 0 }),
    );
    assert!(matches!(
        receipt.replies[..],
        [Reply::LootReceived { place: 0 }]
    ));
    assert!(world.inventory().items().is_empty());
    game(&mut world, WorldEvent::Loot(LootUpdate::Closed));
    let delivery = game(
        &mut world,
        WorldEvent::Inventory(InventoryUpdate::Cursor(vec![item])),
    );
    assert_eq!(
        world.inventory().items()[&InventorySlot::CURSOR].details.id,
        chest().details.id
    );
    assert_eq!(delivery.replies, [] as [Reply; 0]);
    assert!(world.loot().is_none());
}

#[test]
fn automatic_loot_continuation_follows_the_generation_policy() {
    let mut world = admitted();
    world.carry_as(crate::GameDialect::EqMac);
    assert_eq!(world.loot_continuation(), LootContinuation::Manual);
    assert!(!world.loot_continuation().automatic());
    world.carry_as(crate::GameDialect::Titanium);
    assert_eq!(world.loot_continuation(), LootContinuation::TakenReply);
    assert!(world.loot_continuation().automatic());
}

#[test]
fn the_purse_is_what_the_session_says_whatever_loot_and_purchases_suggest() {
    use crate::{
        loot::{LootResponse, LootUpdate},
        merchant::MerchantUpdate,
    };
    let mut world = admitted();
    game(&mut world, WorldEvent::Coins(coins(1, 0, 0, 0)));
    world.open_loot(9);
    game(&mut world, shop_opened(8));
    // The session adds loot coins and takes a price, and says so; the
    // client does no sums of its own.
    game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Opened {
            response: LootResponse::Normal,
            coins: coins(0, 0, 1, 5),
        }),
    );
    game(
        &mut world,
        WorldEvent::Merchant(MerchantUpdate::Bought {
            slot: 2,
            quantity: 1,
            price: 20,
        }),
    );
    assert_eq!(world.coins(), Some(&coins(1, 0, 0, 0)));
    let changes = game(&mut world, WorldEvent::Coins(coins(0, 9, 9, 5)));
    assert!(changes.trade);
    assert_eq!(world.coins(), Some(&coins(0, 9, 9, 5)));
}

/// The server opening this merchant's window at a neutral rate.
fn shop_opened(merchant_id: u16) -> WorldEvent {
    WorldEvent::Merchant(crate::merchant::MerchantUpdate::Opened {
        merchant_id,
        accepted: true,
        rate: 1.0,
    })
}

#[test]
fn a_merchant_opens_only_on_the_servers_answer() {
    use crate::merchant::MerchantUpdate;
    let mut world = admitted();
    // Asked and unanswered, as EQEmu leaves a merchant out of range, nothing
    // is open: the stock that would follow an answer is no merchant's.
    assert!(world.merchant().is_none());
    assert!(
        game(
            &mut world,
            WorldEvent::Merchant(MerchantUpdate::Removed { slot: 3 })
        )
        .ignored()
    );
    // The answer opens the window at the server's rate.
    let changes = game(
        &mut world,
        WorldEvent::Merchant(MerchantUpdate::Opened {
            merchant_id: 8,
            accepted: true,
            rate: 1.25,
        }),
    );
    assert!(changes.trade && !changes.ignored());
    let merchant = world.merchant().unwrap();
    assert_eq!((merchant.merchant_id, merchant.rate), (8, 1.25));
    assert!(merchant.stock.is_empty());
}

#[test]
fn a_merchant_lists_stock_until_closed_or_refusing() {
    use crate::merchant::{MerchantItem, MerchantUpdate};
    let mut world = admitted();
    let merchant = |update| WorldEvent::Merchant(update);
    assert!(game(&mut world, merchant(MerchantUpdate::Closed)).ignored());
    game(&mut world, shop_opened(8));
    game(
        &mut world,
        merchant(MerchantUpdate::Item(Box::new(MerchantItem {
            slot: 3,
            price: 10,
            quantity: 0,
            item: chest(),
        }))),
    );
    assert!(world.merchant().unwrap().stock.contains_key(&3));
    game(&mut world, merchant(MerchantUpdate::Removed { slot: 3 }));
    assert!(world.merchant().unwrap().stock.is_empty());
    game(
        &mut world,
        merchant(MerchantUpdate::Opened {
            merchant_id: 8,
            accepted: false,
            rate: 1.0,
        }),
    );
    assert!(world.merchant().is_none());
    game(&mut world, shop_opened(8));
    world.close_shop();
    assert!(world.merchant().is_none());
    game(&mut world, shop_opened(8));
    assert!(game(&mut world, merchant(MerchantUpdate::Closed)).trade);
    assert!(world.merchant().is_none());
}

#[test]
fn a_merchant_offers_what_eqemu_paid_for_each_sale() {
    use crate::world::trade::Merchant;
    // The rate a merchant opens with: 1 / (0.95 x its modifier), in f32.
    let rate = |modifier: f32| 1.0 / (0.95 * modifier);
    // What a neutral Qeynos Hills merchant paid on EQEmu: a dagger, a stack
    // of eleven bandages, a stack of seven, and a potion with charges,
    // which counts as one.
    let merchant = Merchant {
        merchant_id: 8,
        name: String::new(),
        stock: std::collections::BTreeMap::new(),
        rate: rate(1.0),
    };
    assert!((merchant.rate - 1.052_631_6).abs() < f32::EPSILON);
    let item = |price, stack_count| {
        let mut item = chest();
        item.details.price = Some(price);
        item.stack_count = stack_count;
        item
    };
    // A half copper goes to the merchant: 28.5 pays 28 and 522.5 pays 522.
    assert_eq!(merchant.offer(&item(30, None)), Some(28));
    assert_eq!(merchant.offer(&item(50, Some(11))), Some(522));
    assert_eq!(merchant.offer(&item(50, Some(7))), Some(332));
    assert_eq!(merchant.offer(&item(3500, None)), Some(3325));
    // Each product is cut on its own: a merchant whose modifier is 0.96
    // pays 26 for a 30c item, where one factor of 0.912 would give 27.
    let wary = Merchant {
        rate: rate(0.96),
        ..merchant.clone()
    };
    assert_eq!(wary.offer(&item(30, None)), Some(26));
    // Without the item's price or a usable rate, there is no offer.
    let mut unpriced = item(30, None);
    unpriced.details.price = None;
    assert_eq!(merchant.offer(&unpriced), None);
    let broken = Merchant {
        rate: 0.0,
        ..merchant
    };
    assert_eq!(broken.offer(&item(30, None)), None);
}

#[test]
fn another_players_trade_shows_their_side_and_both_clicks_until_anything_goes_in() {
    use crate::{exchange::ExchangeUpdate, inventory::InventorySlot};
    let mut world = admitted();
    let exchange = |update| WorldEvent::Exchange(update);
    let clicks = |world: &ClientWorld| {
        let open = world.exchange().unwrap();
        (open.given, open.partner_accepted)
    };
    let coins = |given, offered| WorldEvent::CoinsElsewhere {
        cursor: Coins::default(),
        bank: Coins::default(),
        given,
        offered,
    };
    let gold = |gold| Coins {
        gold,
        ..Coins::default()
    };
    // The session took another player's request: the window is open, and
    // nothing of the player's goes in by itself.
    let changes = game(&mut world, exchange(ExchangeUpdate::Taken { from: 9 }));
    assert!(changes.trade);
    let open = world.exchange().unwrap();
    assert_eq!(
        (open.with, open.trade_slots(), open.asker),
        (9, 8, Asker::Partner)
    );
    // Their items show by trade slot, and undo both clicks.
    game(&mut world, exchange(ExchangeUpdate::Accepted { by: 9 }));
    world.give();
    assert_eq!(clicks(&world), (true, true));
    game(
        &mut world,
        exchange(ExchangeUpdate::Offered {
            index: 2,
            item: Box::new(chest()),
        }),
    );
    assert_eq!(world.exchange().unwrap().theirs[&2].details.name, "Chest");
    assert_eq!(clicks(&world), (false, false));
    // So do the player's own coins and items going in, and theirs.
    for event in [
        coins(gold(1), Coins::default()),
        exchange(ExchangeUpdate::Coins {
            coin: crate::money::Coin::Gold,
            amount: 2,
        }),
        inventory(vec![crate::inventory::InventoryItem {
            slot: InventorySlot(3000),
            ..chest()
        }]),
    ] {
        game(&mut world, exchange(ExchangeUpdate::Accepted { by: 9 }));
        world.give();
        game(&mut world, event);
        assert_eq!(clicks(&world), (false, false));
    }
    // Their coins are what the session counts, while the window is open.
    game(&mut world, coins(gold(1), gold(2)));
    assert_eq!(world.offered_coins(), Some(gold(2)));
    // Anyone else's click is not theirs, and nothing else changes them.
    game(&mut world, exchange(ExchangeUpdate::Accepted { by: 1 }));
    game(&mut world, coins(gold(1), gold(2)));
    assert_eq!(clicks(&world), (false, false));
    game(&mut world, exchange(ExchangeUpdate::Accepted { by: 9 }));
    game(&mut world, coins(gold(1), gold(2)));
    assert_eq!(clicks(&world), (false, true));
    // A record this client cannot read leaves the slot taken but unread;
    // a readable one replaces it, and taking it out empties the slot. Each
    // undoes both clicks, as the server's own reset does.
    let settle = |world: &mut ClientWorld, update| {
        game(world, exchange(ExchangeUpdate::Accepted { by: 9 }));
        world.give();
        game(world, exchange(update));
        assert_eq!(clicks(world), (false, false));
    };
    settle(&mut world, ExchangeUpdate::Unread { index: 2, kind: 7 });
    let open = world.exchange().unwrap();
    assert!(!open.theirs.contains_key(&2) && open.unread.contains(&2));
    settle(
        &mut world,
        ExchangeUpdate::Offered {
            index: 2,
            item: Box::new(chest()),
        },
    );
    let open = world.exchange().unwrap();
    assert!(open.theirs.contains_key(&2) && open.unread.is_empty());
    settle(&mut world, ExchangeUpdate::Unread { index: 2, kind: 7 });
    settle(&mut world, ExchangeUpdate::Withdrawn { index: 2 });
    let open = world.exchange().unwrap();
    assert!(open.theirs.is_empty() && open.unread.is_empty());
    settle(&mut world, ExchangeUpdate::AcceptsReset);
    // The other player closing the window ends it.
    game(&mut world, exchange(ExchangeUpdate::Cancelled { by: 1 }));
    assert!(world.exchange().is_none() && world.offered_coins().is_none());
}

#[test]
fn abilities_are_the_skills_the_player_has_and_wait_on_the_sessions_timers() {
    use crate::abilities::Ability;
    use std::time::Duration;
    let mut world = admitted();
    // Without skills, only binding wounds and fishing, which anyone can try.
    assert_eq!(world.abilities(), [Ability::BindWound, Ability::Fishing]);
    let mut skills = vec![0; 100];
    skills[30] = 12;
    skills[29] = 3;
    let mut warrior = player(9);
    warrior.skills = Some(skills);
    warrior.race = 10;
    world.apply(
        &WorldUpdate::Game(WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 1,
            zone: "qeytoqrg".into(),
            player: Box::new(warrior),
            far_clip: None,
            server: crate::server_rules::Server::EqEmu,
            zone_id: 0,
        }),
        Instant::now(),
        &NoSpells,
    );
    // An Ogre slams without the bash skill.
    assert_eq!(
        world.abilities(),
        [
            Ability::Kick,
            Ability::Bash,
            Ability::Hide,
            Ability::BindWound,
            Ability::Fishing
        ]
    );
    let now = Instant::now();
    let used = |session_id| {
        WorldEvent::AbilityAnswer(Admitted {
            session_id,
            event: AbilityAnswer::Used {
                ability: Ability::Kick, // Titanium's Kick (eq-network's `Ability::reuse`).
                ready_in: Duration::from_secs(8),
                string_id: None,
            },
        })
    };
    assert!(game(&mut world, used(2)).ignored(), "another admission's");
    world.apply(&WorldUpdate::Game(used(1)), now, &NoSpells);
    // Strikes share the timer; other abilities keep their own.
    assert_eq!(
        world.ability_wait(Ability::Bash, now + Duration::from_secs(1)),
        Some(Duration::from_secs(7))
    );
    assert_eq!(world.ability_wait(Ability::Hide, now), None);
    assert_eq!(
        world.ability_wait(Ability::Kick, now + Duration::from_secs(8)),
        None
    );
    // Sense Heading says where the player faces: 128 is west.
    let mut facing = world.player().unwrap().position;
    facing.heading = 128.0;
    game(
        &mut world,
        WorldEvent::Position {
            spawn_id: 9,
            position: facing,
            velocity: [0.0; 3],
            forward: 0.0,
            turn: 0.0,
        },
    );
    let changes = game(
        &mut world,
        WorldEvent::AbilityAnswer(Admitted {
            session_id: 1,
            event: AbilityAnswer::Used {
                ability: Ability::SenseHeading,
                ready_in: Duration::ZERO,
                string_id: None,
            },
        }),
    );
    assert_eq!(changes.notices, [Notice::Heading(6)]);
    let changes = game(
        &mut world,
        WorldEvent::AbilityAnswer(Admitted {
            session_id: 1,
            event: AbilityAnswer::Refused {
                reason: "Out of reach in this test".into(),
                string_id: None,
                arguments: Vec::new(),
            },
        }),
    );
    assert_eq!(
        changes.notices,
        [Notice::AbilityRefused {
            reason: "Out of reach in this test".into(),
            string_id: None,
            arguments: Vec::new(),
        }]
    );
}

/// Titanium's Feign Death press turns auto attack off (read R19 a); the
/// Mac-era client's is unread and does not, and no other press does.
#[test]
fn titaniums_feign_death_press_ends_auto_attack() {
    use crate::abilities::Ability;
    use std::time::Duration;
    let mut world = admitted();
    let used = |world: &mut ClientWorld, ability| {
        game(
            world,
            WorldEvent::AbilityAnswer(Admitted {
                session_id: 1,
                event: AbilityAnswer::Used {
                    ability,
                    ready_in: Duration::ZERO,
                    string_id: None,
                },
            }),
        )
        .attack_ended
    };
    assert!(used(&mut world, Ability::FeignDeath));
    assert!(!used(&mut world, Ability::SenseHeading));
    world.carry_as(crate::GameDialect::EqMac);
    assert!(!used(&mut world, Ability::FeignDeath));
}
#[test]
fn eqmac_profile_skills_reach_admission_and_follow_wire_updates() {
    use crate::abilities::{Ability, eqmac};
    use eq_network_game::message::{self, Message};
    use eq_network_game::world::Capability;
    // Synthetic 8460-byte profile: Example, human monk, level 25. The 100
    // words at 2988 default to 255, except skills 0=0x1234, 25=254,
    // 29=65535, 30=57, 32=0, 40=0, 42=12, 52=253 and 99=0xabcd.
    // Adjacent words at 2986/3188 are 0xface/0xbeef. All other fields are
    // zero. Encoded with zlib and the documented EQMac word cipher; never
    // derived from a live profile, identity or capture.
    let wire = [
        0x6e, 0xe5, 0xd5, 0x59, 0xd0, 0x05, 0x94, 0x7d, 0xea, 0x59, 0x8b, 0x3d, 0x88, 0x86, 0x85,
        0x4a, 0x4b, 0xa4, 0xad, 0xe7, 0x2a, 0x07, 0x35, 0x17, 0xb0, 0x04, 0x3e, 0x94, 0xb0, 0x5f,
        0xbf, 0x53, 0x90, 0xce, 0x83, 0xbf, 0xce, 0x4a, 0x6d, 0xac, 0x90, 0xb9, 0xa8, 0xc2, 0xe9,
        0xcb, 0xb0, 0x65, 0x0c, 0xcd, 0x0c, 0x82, 0xd3, 0xba, 0x21, 0xf7, 0x8f, 0xba, 0xb6, 0xee,
        0x91, 0x18, 0xce, 0xbd, 0x26, 0xa1, 0x8e, 0x7c, 0x48, 0x80, 0x21, 0x05, 0xcb, 0xf8, 0xec,
        0x19, 0x3a, 0xcf, 0x1d, 0x84, 0x28, 0x0c, 0x15, 0x62, 0x4e, 0xca, 0xde, 0x5e, 0x40, 0x65,
        0xba, 0xb7, 0xab, 0xe5, 0x8a, 0x47, 0xbc, 0x6b, 0x07, 0x1e, 0x88, 0x67, 0x04,
    ];
    let mut profile = eq_network_game::quarm::profile(&wire, "Example").unwrap();
    profile.spawn_id = 9; // The separate spawn announcement supplies this.
    let entry = |session_id, profile| WorldEvent::Entered {
        capabilities: vec![Capability::Abilities],
        choices: vec![],
        session_id,
        zone: "SyntheticZone".into(),
        player: Box::new(profile),
        far_clip: None,
        server: crate::server_rules::Server::Takp,
        zone_id: 0,
    };
    let mut world = ClientWorld::default();
    let before = world.skills_revision();
    game(&mut world, entry(1, profile.clone()));
    connection(&mut world, true, false);
    game(
        &mut world,
        WorldEvent::AbilitiesOffered(eqmac::SUPPORTED.to_vec()),
    );
    assert!(world.skills_revision() > before);
    assert_eq!(world.player().unwrap().skills, profile.skills);
    let skills = world.player().unwrap().skills.as_ref().unwrap();
    assert_eq!(skills.len(), 100);
    assert_eq!((skills[0], skills[30], skills[99]), (0x1234, 57, 0xabcd));
    assert_eq!(
        world.abilities(),
        [
            Ability::Kick,
            Ability::Sneak,
            Ability::Mend,
            Ability::SenseHeading
        ]
    );
    assert!(
        world
            .abilities()
            .iter()
            .all(|ability| world.ability_offered(*ability))
    );
    // A normal skill change reaches the same state and invalidates the UI.
    let before = world.skills_revision();
    for message in message::quarm(0x8941, &[25, 0, 0, 0, 1, 0, 0, 0]) {
        let Message::Event(event) = message else {
            panic!("skill event expected")
        };
        game(&mut world, event);
    }
    assert!(world.skills_revision() > before);
    assert!(world.abilities().contains(&Ability::FeignDeath));
    // Re-admission replaces the old table rather than carrying stale ranks.
    game(&mut world, entry(2, profile.clone()));
    assert!(!world.abilities().contains(&Ability::FeignDeath));
    // A genuinely absent table still cannot fabricate learned abilities.
    profile.skills = None;
    game(&mut world, entry(3, profile));
    assert_eq!(world.abilities(), Vec::<Ability>::new());
}

#[test]
fn eqmac_ability_reset_releases_mend_and_shared_strikes_without_claiming_success() {
    use crate::abilities::{Ability, eqmac::SkillReset};
    use std::time::Duration;
    let mut world = admitted();
    world.carry_as(crate::GameDialect::EqMac);
    let now = Instant::now();
    for ability in [Ability::Mend, Ability::Kick, Ability::Hide] {
        world.apply(
            &WorldUpdate::Game(WorldEvent::AbilityAnswer(Admitted {
                session_id: 1,
                event: AbilityAnswer::Used {
                    ability,
                    ready_in: Duration::from_secs(360),
                    string_id: None,
                },
            })),
            now,
            &NoSpells,
        );
    }
    // The raw record alone supplies no established units or readiness.
    game(
        &mut world,
        WorldEvent::SkillReset(SkillReset {
            skill: 32,
            padding: 0,
            timer: 1,
        }),
    );
    game(&mut world, WorldEvent::SkillReady(65535));
    assert!(world.ability_wait(Ability::Mend, now).is_some());
    let before = world.player().unwrap().clone();
    let changes = game(&mut world, WorldEvent::SkillReady(32));
    assert_eq!(changes.notices, Vec::<Notice>::new());
    assert_eq!(world.ability_wait(Ability::Mend, now), None);
    assert!(world.ability_wait(Ability::Kick, now).is_some());
    game(&mut world, WorldEvent::SkillReady(10));
    for ability in [Ability::Kick, Ability::Bash, Ability::FlyingKick] {
        assert_eq!(world.ability_wait(ability, now), None);
    }
    assert!(world.ability_wait(Ability::Hide, now).is_some());
    assert_eq!(world.player().unwrap(), &before);
    // A late reset in a cleared admission cannot manufacture an ability use.
    world.reset(Reset::Entered);
    game(&mut world, WorldEvent::SkillReady(32));
    assert_eq!(world.ability_wait(Ability::Mend, now), None);
}

#[test]
fn eqmac_ability_list_uses_profile_sentinels_and_class_without_changing_titanium() {
    use crate::abilities::Ability;
    let mut world = admitted();
    world.carry_as(crate::GameDialect::EqMac);
    let player = world.player.as_mut().unwrap();
    player.class = Some(7);
    let mut skills = vec![255; 100];
    skills[32] = 0; // Mend is practiced from zero.
    skills[25] = 100;
    skills[30] = 100;
    skills[42] = 254; // Sneak still requires training.
    player.skills = Some(skills);
    assert_eq!(
        world.abilities(),
        [Ability::Kick, Ability::Mend, Ability::FeignDeath]
    );
    game(
        &mut world,
        WorldEvent::Skill {
            skill_id: 42,
            value: 1,
        },
    );
    assert!(world.abilities().contains(&Ability::Sneak));
    world.player.as_mut().unwrap().class = Some(1);
    assert!(!world.abilities().contains(&Ability::Mend));
    assert!(!world.abilities().contains(&Ability::FeignDeath));
    world.carry_as(crate::GameDialect::Titanium);
    assert!(world.abilities().contains(&Ability::Fishing));
    assert!(world.abilities().contains(&Ability::BindWound));
}

#[test]
fn bandaging_outcomes_keep_bind_wounds_full_button_recovery() {
    use crate::{
        abilities::Ability,
        bind_wound::{BindWoundEnd, BindWoundUpdate},
    };
    use std::time::Duration;
    let mut world = admitted();
    let now = Instant::now();
    let reuse = Duration::from_secs(11);
    world.apply(
        &WorldUpdate::Game(WorldEvent::AbilityAnswer(Admitted {
            session_id: 1,
            event: AbilityAnswer::Used {
                ability: Ability::BindWound,
                ready_in: reuse,
                string_id: None,
            },
        })),
        now,
        &NoSpells,
    );
    assert_eq!(world.ability_wait(Ability::BindWound, now), Some(reuse));
    let started = BindWoundUpdate::Started { target: None };
    let changes = game(&mut world, WorldEvent::BindWound(started.clone()));
    assert_eq!(changes.notices, [Notice::BindWound(started)]);
    // The server's unlock as it starts says nothing.
    let changes = game(&mut world, WorldEvent::BindWound(BindWoundUpdate::Unlocked));
    assert_eq!(changes.notices, []);
    for result in [
        BindWoundUpdate::Ended(BindWoundEnd::Complete),
        BindWoundUpdate::Released,
        BindWoundUpdate::Unconfirmed {
            stock_uncertain: true,
        },
    ] {
        let changes = game(&mut world, WorldEvent::BindWound(result.clone()));
        assert_eq!(changes.notices, [Notice::BindWound(result)]);
        assert_eq!(
            world.ability_wait(Ability::BindWound, now + Duration::from_millis(10_999)),
            Some(Duration::from_millis(1))
        );
    }
    assert_eq!(world.ability_wait(Ability::BindWound, now + reuse), None);
}

#[test]
fn the_player_hears_what_they_could_not_eat_or_drink() {
    use crate::food::{Nourishment, Shortage};
    let mut world = admitted();
    let fed = Nourishment {
        fatigue: None,
        food: 2500,
        water: 6000,
    };
    game(&mut world, WorldEvent::Nourishment(fed));
    assert_eq!(world.nourishment(), Some(fed));
    assert_eq!(
        game(
            &mut world,
            WorldEvent::NothingToEat {
                food: Some(Shortage::OnlyModified),
                water: None
            }
        )
        .notices,
        [Notice::NothingToEat {
            food: Some(Shortage::OnlyModified),
            water: None
        }]
    );
    let refused = |session_id| {
        WorldEvent::FoodAnswer(Admitted {
            session_id,
            event: FoodAnswer::Refused {
                reason: "You cannot eat or drink that".into(),
                string_id: None,
            },
        })
    };
    assert!(
        game(&mut world, refused(2)).ignored(),
        "another admission's"
    );
    assert_eq!(
        game(&mut world, refused(1)).notices,
        [Notice::ConsumeRefused {
            reason: "You cannot eat or drink that".into(),
            string_id: None,
        }]
    );
}

#[test]
fn the_give_window_opens_on_the_npcs_answer_and_closes_on_the_servers_word() {
    use crate::exchange::ExchangeUpdate;
    let mut world = admitted();
    let exchange = |update| WorldEvent::Exchange(update);
    // News of a window nobody asked for is not the player's.
    assert!(game(&mut world, exchange(ExchangeUpdate::Opened { with: 8 })).ignored());
    world.offer_trade(8);
    assert_eq!(world.exchange().unwrap().trade_slots(), 0);
    // Another character's answer opens nothing.
    assert!(game(&mut world, exchange(ExchangeUpdate::Opened { with: 9 })).ignored());
    let changes = game(&mut world, exchange(ExchangeUpdate::Opened { with: 8 }));
    assert!(changes.trade);
    assert_eq!(world.exchange().unwrap().trade_slots(), 4);
    world.give();
    assert!(world.exchange().unwrap().given);
    game(&mut world, exchange(ExchangeUpdate::Finished));
    assert!(world.exchange().is_none());
    // A refusal for this admission closes the request and says why; one
    // for an earlier admission is not this one's.
    world.offer_trade(8);
    let refused = |session_id| {
        WorldEvent::TradeAnswer(Admitted {
            session_id,
            event: TradeAnswer::Refused {
                reason: "You are too far away to trade".into(),
            },
        })
    };
    assert!(game(&mut world, refused(2)).ignored());
    let changes = game(&mut world, refused(1));
    assert_eq!(
        changes.notices,
        [Notice::GiveRefused("You are too far away to trade".into())]
    );
    assert!(world.exchange().is_none());
    // A busy partner, the player's own closing and death all end it.
    world.offer_trade(8);
    let changes = game(
        &mut world,
        exchange(ExchangeUpdate::Busy {
            by: 8,
            reason: None,
        }),
    );
    assert_eq!(
        changes.notices,
        [Notice::GiveRefused("They are busy".into())]
    );
    assert!(world.exchange().is_none());
    world.offer_trade(8);
    world.close_trade();
    assert!(world.exchange().is_none());
    world.offer_trade(8);
    game(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 9,
            killer_id: 0,
            corpse_id: 0,
            bind_zone_id: 0,
            corpse_name: None,
        }),
    );
    assert!(world.exchange().is_none());
}

#[test]
fn coins_outside_the_purse_are_where_the_session_says() {
    use crate::exchange::ExchangeUpdate;
    use crate::money::CoinPlace;
    let mut world = admitted();
    let coins = |platinum, gold, silver, copper| Coins {
        platinum,
        gold,
        silver,
        copper,
    };
    let elsewhere = |cursor, given| WorldEvent::CoinsElsewhere {
        cursor,
        bank: coins(0, 0, 5, 0),
        given,
        offered: Coins::default(),
    };
    game(&mut world, elsewhere(coins(0, 11, 0, 0), Coins::default()));
    assert_eq!(world.coins_in(CoinPlace::Cursor), Some(coins(0, 11, 0, 0)));
    assert_eq!(world.coins_in(CoinPlace::Bank), Some(coins(0, 0, 5, 0)));
    // A window's coins show only while it is open.
    game(&mut world, elsewhere(Coins::default(), coins(0, 1, 0, 0)));
    assert_eq!(world.coins_in(CoinPlace::Trade), None);
    world.offer_trade(8);
    game(
        &mut world,
        WorldEvent::Exchange(ExchangeUpdate::Opened { with: 8 }),
    );
    assert_eq!(world.coins_in(CoinPlace::Trade), Some(coins(0, 1, 0, 0)));
    // A refused move says why, and moves nothing.
    let changes = game(
        &mut world,
        WorldEvent::CoinAnswer(Admitted {
            session_id: 1,
            event: CoinAnswer::Refused {
                reason: "You do not have that many coins there".into(),
                string_id: None,
            },
        }),
    );
    assert_eq!(
        changes.notices,
        [Notice::CoinsRefused {
            reason: "You do not have that many coins there".into(),
            string_id: None,
        }]
    );
    assert_eq!(world.coins_in(CoinPlace::Trade), Some(coins(0, 1, 0, 0)));
    // Camping forgets the coins.
    world.apply(
        &WorldUpdate::Game(WorldEvent::Camp(CampStatus::Camped)),
        Instant::now(),
        &NoSpells,
    );
    assert_eq!(world.coins_in(CoinPlace::Cursor), Some(Coins::default()));
    assert_eq!(world.coins_in(CoinPlace::Bank), None);
}

#[test]
fn camping_progress_follows_the_session_and_only_death_leaves_it() {
    let mut world = admitted();
    let start = Instant::now();
    let camp = |world: &mut ClientWorld, status, at| {
        world.apply(&WorldUpdate::Game(WorldEvent::Camp(status)), at, &NoSpells)
    };
    camp(&mut world, CampStatus::Preparing, start);
    assert_eq!(
        world.camp(),
        Some(Camp {
            since: start,
            logging_out: false,
            to: CampTo::CharacterSelect,
        })
    );
    // The logout keeps the time camping began.
    camp(
        &mut world,
        CampStatus::LoggingOut,
        start + std::time::Duration::from_secs(30),
    );
    assert_eq!(
        world.camp(),
        Some(Camp {
            since: start,
            logging_out: true,
            to: CampTo::CharacterSelect,
        })
    );
    camp(
        &mut world,
        CampStatus::Abandoned {
            by: crate::CampEnd::Standing,
        },
        start,
    );
    assert_eq!(world.camp(), None);
    camp(&mut world, CampStatus::Preparing, start);
    game(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 9,
            killer_id: 0,
            corpse_id: 10,
            bind_zone_id: 2,
            corpse_name: None,
        }),
    );
    assert!(world.camp().is_some());
    connection(&mut world, false, false);
    assert_eq!(world.camp(), None);
}

#[test]
fn the_countdown_keeps_the_camp_as_it_was() {
    let mut world = admitted();
    let start = Instant::now();
    let camp = |world: &mut ClientWorld, status, at| {
        world.apply(&WorldUpdate::Game(WorldEvent::Camp(status)), at, &NoSpells)
    };
    camp(&mut world, CampStatus::Preparing, start);
    let later = start + std::time::Duration::from_secs(5);
    camp(
        &mut world,
        CampStatus::Countdown { seconds_left: 25 },
        later,
    );
    assert_eq!(
        world.camp(),
        Some(Camp {
            since: start,
            logging_out: false,
            to: CampTo::CharacterSelect,
        })
    );
}

#[test]
fn a_desktop_camp_leaves_the_program_once_camped_and_a_plain_one_does_not() {
    let mut world = admitted();
    let start = Instant::now();
    let camp = |world: &mut ClientWorld, status| {
        world.apply(
            &WorldUpdate::Game(WorldEvent::Camp(status)),
            start,
            &NoSpells,
        )
    };
    world.camp_to(CampTo::Desktop);
    camp(&mut world, CampStatus::Preparing);
    assert_eq!(world.camp().map(|camp| camp.to), Some(CampTo::Desktop));
    // A second ask while it runs doesn't change where it ends.
    world.camp_to(CampTo::CharacterSelect);
    camp(&mut world, CampStatus::Countdown { seconds_left: 5 });
    camp(&mut world, CampStatus::LoggingOut);
    assert_eq!(world.camp().map(|camp| camp.to), Some(CampTo::Desktop));
    let changes = camp(&mut world, CampStatus::Camped);
    assert_eq!(changes.reset, Some(Reset::Camped));
    assert!(world.leaving());
    // Said once.
    assert!(world.take_leaving());
    assert!(!world.leaving());

    // Abandoned, a desktop camp's end is forgotten: the next plain camp
    // ends at the character list.
    let mut world = admitted();
    world.camp_to(CampTo::Desktop);
    camp(&mut world, CampStatus::Preparing);
    camp(
        &mut world,
        CampStatus::Abandoned {
            by: crate::CampEnd::Standing,
        },
    );
    camp(&mut world, CampStatus::Preparing);
    assert_eq!(
        world.camp().map(|camp| camp.to),
        Some(CampTo::CharacterSelect)
    );
    let changes = camp(&mut world, CampStatus::ServerClosedWithoutReply);
    assert_eq!(changes.reset, Some(Reset::Camped));
    assert!(!world.leaving());

    // Refused before it began, likewise.
    let mut world = admitted();
    world.camp_to(CampTo::Desktop);
    camp(
        &mut world,
        CampStatus::Rejected("Enter the world first".into()),
    );
    camp(&mut world, CampStatus::Preparing);
    camp(&mut world, CampStatus::ServerClosedWithoutReply);
    assert!(!world.leaving());
}

#[test]
fn a_local_camp_deadline_keeps_its_destination_and_unconfirmed_evidence() {
    use crate::camp::{CampOutcome, Completion};

    for to in [CampTo::CharacterSelect, CampTo::Desktop] {
        for (status, outcome) in [
            (CampStatus::Camped, CampOutcome::LogoutReply),
            (CampStatus::ClosedWithoutReply, CampOutcome::LocalDeadline),
            (
                CampStatus::ServerClosedWithoutReply,
                CampOutcome::ServerClosedWithoutReply,
            ),
        ] {
            let mut world = admitted();
            let admission_id = world.session_id();
            world.camp_to(to);
            game(&mut world, WorldEvent::Camp(CampStatus::Preparing));
            game(&mut world, WorldEvent::Camp(CampStatus::LoggingOut));
            let changes = game(&mut world, WorldEvent::Camp(status));
            assert_eq!(changes.reset, Some(Reset::Camped));
            assert!(world.player().is_none() && world.session_id().is_none());
            assert_eq!(world.leaving(), to == CampTo::Desktop);
            let expected = Some(Completion {
                admission_id,
                destination: to,
                outcome,
            });
            assert_eq!(world.camp_completion(), expected);
            assert_eq!(world.take_leaving(), to == CampTo::Desktop);
            assert!(!world.take_leaving());
            assert_eq!(
                world.camp_completion(),
                expected,
                "taking the exit does not erase evidence"
            );
            game(&mut world, entered(8));
            assert!(
                world.camp_completion().is_none(),
                "a new admission does not inherit it"
            );
        }
    }
}

#[test]
fn item_definitions_last_for_the_admission() {
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::ItemDetails(Box::new(chest().details)),
    );
    assert_eq!(world.item(1).map(|item| item.name.as_str()), Some("Chest"));
    game(&mut world, entered(2));
    assert!(world.item(1).is_none());
}

#[test]
fn an_unanswered_merchant_trade_is_information_without_a_belongings_change() {
    let mut world = admitted();
    let coins = Coins::from_copper(100);
    game(&mut world, WorldEvent::Coins(coins));
    game(
        &mut world,
        WorldEvent::Merchant(crate::merchant::MerchantUpdate::Opened {
            merchant_id: 9,
            accepted: true,
            rate: 1.0,
        }),
    );
    let items = world.inventory().items().clone();
    let unanswered = |session_id| {
        WorldEvent::MerchantAnswer(Admitted {
            session_id,
            event: MerchantAnswer::Unanswered {
                reason: "The outcome is unknown".into(),
            },
        })
    };
    let changes = game(&mut world, unanswered(1));
    assert_eq!(
        changes.notices,
        [Notice::MerchantUnanswered("The outcome is unknown".into())]
    );
    assert_eq!(world.coins(), Some(&coins));
    assert_eq!(world.inventory().items(), &items);
    assert_eq!(
        world.merchant().map(|merchant| merchant.merchant_id),
        Some(9)
    );
    assert!(game(&mut world, unanswered(2)).ignored());
    game(&mut world, entered(2));
    assert!(game(&mut world, unanswered(1)).ignored());
}

#[test]
fn purse_uncertainty_is_admission_scoped_and_only_authority_restores_it() {
    let mut world = admitted();
    let coins = Coins::from_copper(100);
    let bank = Coins::from_copper(250);
    let cursor = Coins::from_copper(10);
    game(&mut world, WorldEvent::Coins(coins));
    game(
        &mut world,
        WorldEvent::CoinsElsewhere {
            cursor,
            bank,
            given: Coins::default(),
            offered: Coins::default(),
        },
    );
    assert!(
        game(
            &mut world,
            WorldEvent::CoinAnswer(Admitted {
                session_id: 2,
                event: CoinAnswer::PurseUncertain
            })
        )
        .ignored()
    );
    assert_eq!(world.coins(), Some(&coins));
    let changes = game(
        &mut world,
        WorldEvent::CoinAnswer(Admitted {
            session_id: 1,
            event: CoinAnswer::PurseUncertain,
        }),
    );
    assert!(changes.trade);
    assert_eq!(world.coins(), None);
    assert_eq!(world.wallet.bank, Some(bank));
    assert_eq!(world.wallet.cursor, cursor);
    game(&mut world, shop_opened(9));
    game(
        &mut world,
        WorldEvent::Merchant(crate::merchant::MerchantUpdate::Closed),
    );
    game(&mut world, shop_opened(9));
    assert_eq!(world.coins(), None);
    game(&mut world, WorldEvent::Coins(coins));
    assert_eq!(world.coins(), Some(&coins));
    game(&mut world, entered(2));
    game(&mut world, WorldEvent::Coins(coins));
    assert!(
        game(
            &mut world,
            WorldEvent::CoinAnswer(Admitted {
                session_id: 1,
                event: CoinAnswer::PurseUncertain
            })
        )
        .ignored()
    );
    assert_eq!(world.coins(), Some(&coins));
}

#[test]
fn news_for_the_player_comes_with_notices_and_others_news_without() {
    use crate::combat::{ConColor, Consideration, DamageOutcome};
    let mut world = admitted();
    let notices = |world: &mut ClientWorld, event| game(world, event).notices;
    // A consideration names the spawn as the server does.
    let considered = Consideration {
        target_id: 5,
        faction: 5,
        color: ConColor::Blue,
        hit_points: None,
    };
    assert_eq!(
        notices(&mut world, WorldEvent::Consideration(considered)),
        [Notice::Consideration {
            consideration: considered,
            name: Some("a_rat".into()),
            color: Some(ConColor::Blue),
        }]
    );
    // The attacker's spawn has not arrived, so it cannot be named.
    let mut damage = crate::combat::Damage {
        target_id: 5,
        source_id: 6,
        kind: 1,
        spell_id: None,
        outcome: DamageOutcome::Miss,
        push: None,
    };
    assert!(game(&mut world, WorldEvent::Damage(damage)).ignored());
    damage.source_id = 9;
    assert_eq!(
        notices(&mut world, WorldEvent::Damage(damage)),
        [Notice::Damage {
            generation: world.generation(),
            damage,
            own_id: 9,
            own_pet: false,
            reflexive: None,
            source: None,
            target: Some("a_rat".into()),
        }]
    );
    // A refusal for an earlier admission says nothing.
    let refused = |session_id| {
        WorldEvent::MerchantAnswer(Admitted {
            session_id,
            event: MerchantAnswer::Refused {
                reason: "Too far away".into(),
            },
        })
    };
    assert_eq!(notices(&mut world, refused(2)), []);
    assert_eq!(
        notices(&mut world, refused(1)),
        [Notice::TradeRefused("Too far away".into())]
    );
    assert_eq!(
        notices(&mut world, WorldEvent::Camp(CampStatus::Preparing)),
        [Notice::Camp(CampStatus::Preparing)]
    );
    let message = world.apply(
        &WorldUpdate::ServerMessage {
            string_id: 12293,
            arguments: vec!["x".into()],
            message_type: Some(289),
        },
        Instant::now(),
        &NoSpells,
    );
    assert_eq!(
        message.notices,
        [Notice::ServerString {
            id: 12293,
            arguments: vec!["x".into()],
            message_type: Some(289),
        }]
    );
    assert_eq!(message.notices[0].message_type(), Some(289));
}

#[test]
fn loot_and_shop_replies_say_what_the_player_got_or_was_refused() {
    use crate::{
        loot::{LootResponse, LootUpdate},
        merchant::MerchantUpdate,
    };
    let mut world = admitted();
    world.open_loot(9);
    let opened = |response, coins| WorldEvent::Loot(LootUpdate::Opened { response, coins });
    assert_eq!(
        game(&mut world, opened(LootResponse::Normal, coins(0, 1, 0, 2))).notices,
        [Notice::LootCoins(coins(0, 1, 0, 2))]
    );
    assert_eq!(
        game(&mut world, opened(LootResponse::Normal, Coins::default())).notices,
        []
    );
    assert_eq!(
        game(
            &mut world,
            WorldEvent::Loot(LootUpdate::Taken {
                place: 0,
                accepted: false
            })
        )
        .notices,
        [Notice::ItemRefused]
    );
    assert_eq!(
        game(&mut world, opened(LootResponse::TooFar, Coins::default())).notices,
        [Notice::LootRefused(LootResponse::TooFar)]
    );
    // Closed, the corpse's news says nothing more.
    assert_eq!(
        game(&mut world, opened(LootResponse::TooFar, Coins::default())).notices,
        []
    );
    // A merchant's refusal answers the player's request, so it is said.
    assert_eq!(
        game(
            &mut world,
            WorldEvent::Merchant(MerchantUpdate::Opened {
                merchant_id: 8,
                accepted: false,
                rate: 1.0,
            })
        )
        .notices,
        [Notice::ShopRefused]
    );
}

#[test]
fn the_session_grants_motion_until_any_reset() {
    let diagonal = crate::DiagonalRates {
        run: Some(5.0),
        walk: None,
    };
    let grant = |session_id| {
        WorldEvent::MotionAnswer(Admitted {
            session_id,
            event: MotionAnswer::State {
                swim: None,
                diagonal,
                units_per_second: Some(20.0),
                backward_units_per_second: None,
                walk_units_per_second: None,
                strafe_units_per_second: None,
                strafe_walk_units_per_second: None,
                swim_backward_units_per_second: None,
                falls: true,
                jump_factor: 1.0,
            },
        })
    };
    let mut world = admitted();
    assert!(game(&mut world, grant(2)).ignored());
    assert!(game(&mut world, grant(1)).motion);
    assert_eq!(world.motion().map(|grant| grant.falls), Some(true));
    assert_eq!(world.motion().map(|grant| grant.diagonal), Some(diagonal));
    connection(&mut world, false, false);
    assert!(world.motion().is_none());
}

#[test]
fn moves_and_replies_reach_the_front_end_for_the_current_admission() {
    let mut world = admitted();
    let created = Instant::now();
    let sent = game(
        &mut world,
        WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::Sent {
                created,
                position: WorldPosition::default(),
                refused: Some("Too fast".into()),
            },
        }),
    );
    assert_eq!(
        sent.moved.map(|moved| moved.refused),
        Some(Some("Too fast".into()))
    );
    let used = |session_id| {
        WorldEvent::InventoryAnswer(Admitted {
            session_id,
            event: InventoryAnswer::ItemUse {
                request_id: 3,
                error: None,
                string_id: None,
            },
        })
    };
    assert_eq!(game(&mut world, used(2)).replies, []);
    assert_eq!(
        game(&mut world, used(1)).replies,
        [Reply::ItemUse {
            session_id: 1,
            request_id: 3,
            error: None,
            present_error: true,
        }]
    );
    // A refusal in the program's words is said once, by its notice.
    let lying = game(
        &mut world,
        WorldEvent::InventoryAnswer(Admitted {
            session_id: 1,
            event: InventoryAnswer::ItemUse {
                request_id: 4,
                error: Some("You can't cast lying down".into()),
                string_id: Some(0x3099),
            },
        }),
    );
    assert_eq!(
        lying.notices,
        [Notice::ItemUseRefused {
            reason: "You can't cast lying down".into(),
            string_id: Some(0x3099),
        }]
    );
    assert_eq!(
        lying.replies,
        [Reply::ItemUse {
            session_id: 1,
            request_id: 4,
            error: Some("You can't cast lying down".into()),
            present_error: false,
        }]
    );
    // The connection's word names death when the player is dead.
    let changes = connection(&mut world, true, false);
    assert_eq!(
        changes.notices,
        [Notice::Connection {
            link: Link::Connected,
            dead: false
        }]
    );
}

#[test]
fn the_admission_says_what_the_player_can_do_until_they_camp() {
    use crate::Capability;
    let mut world = ClientWorld::default();
    let mut entry = entered(1);
    if let WorldEvent::Entered { capabilities, .. } = &mut entry {
        *capabilities = vec![Capability::Moving, Capability::Talking];
    }
    game(&mut world, entry);
    assert!(world.can(Capability::Talking));
    assert!(!world.can(Capability::Falling));
    game(&mut world, WorldEvent::Camp(CampStatus::Camped));
    assert_eq!(world.capabilities(), []);
}

#[test]
fn gems_read_the_admitted_players_memorized_spells() {
    let mut world = ClientWorld::default();
    assert_eq!(world.gems(), [None; 8]);
    let mut caster = player(9);
    caster.memorized_spells[2] = Some(73);
    game(
        &mut world,
        WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 1,
            zone: "qeytoqrg".into(),
            player: Box::new(caster),
            far_clip: None,
            server: crate::server_rules::Server::EqEmu,
            zone_id: 0,
        },
    );
    assert_eq!(world.gem(2), Some(73));
    assert_eq!(world.gem(0), None);
    assert_eq!(world.gem(8), None);
}

#[test]
fn the_zone_who_lists_the_zone_players_as_they_are_listed() {
    use crate::listing::{Anonymity, ListingChange};
    use crate::who::WhoFilter;
    let mut world = admitted();
    let other = |spawn_id, name: &str, class, level| SpawnState {
        body_type: None,
        class: Some(class),
        name: name.into(),
        kind: SpawnKind::Player,
        level,
        ..spawn(spawn_id)
    };
    game(
        &mut world,
        WorldEvent::Spawns(vec![
            other(6, "Zed", 12, 50),
            other(7, "Ann", 2, 20),
            SpawnState {
                body_type: None,
                kind: SpawnKind::PlayerCorpse,
                ..other(8, "Gone", 1, 5)
            },
        ]),
    );
    game(
        &mut world,
        WorldEvent::GuildNames(vec![(3, "Seekers".into())]),
    );
    for (spawn_id, change) in [
        (6, ListingChange::Guild(Some(3))),
        (6, ListingChange::Level(51)),
        (7, ListingChange::Anonymity(Anonymity::Anonymous)),
        (9, ListingChange::Away(true)),
    ] {
        game(&mut world, WorldEvent::Listing { spawn_id, change });
    }
    let names = |filter: &WhoFilter| -> Vec<String> {
        world
            .zone_who(filter)
            .into_iter()
            .map(|player| player.name)
            .collect()
    };
    // The player and the zone's other players, by name; not corpses or NPCs.
    assert_eq!(names(&WhoFilter::default()), ["Ann", "Example", "Zed"]);
    let everyone = world.zone_who(&WhoFilter::default());
    assert_eq!(everyone[2].guild.as_deref(), Some("Seekers"));
    assert_eq!(everyone[2].level, 51);
    assert!(everyone[1].listing.away);
    // An anonymous player hides from class, race and level filters.
    let clerics = WhoFilter {
        class: Some(2),
        ..WhoFilter::default()
    };
    assert_eq!(names(&clerics), Vec::<String>::new());
    let levels = WhoFilter {
        levels: Some((50, 60)),
        ..WhoFilter::default()
    };
    assert_eq!(names(&levels), ["Zed"]);
    // A name, guild or zone start matches any player.
    for (text, expected) in [
        ("se", vec!["Zed"]),
        ("an", vec!["Ann"]),
        ("QEY", vec!["Ann", "Example", "Zed"]),
    ] {
        let filter = WhoFilter {
            text: text.into(),
            ..WhoFilter::default()
        };
        assert_eq!(names(&filter), expected, "{text}");
    }
    // A guild takes its members alone, anonymous ones too, whatever its name.
    assert_eq!(world.who_guild(), crate::who::GuildWord::Guildless);
    for (spawn_id, change) in [
        (6, ListingChange::Anonymity(Anonymity::Anonymous)),
        (9, ListingChange::Guild(Some(3))),
    ] {
        game(&mut world, WorldEvent::Listing { spawn_id, change });
    }
    assert_eq!(world.who_guild(), crate::who::GuildWord::Own(3, "Seekers"));
    let request = crate::who::parse("GUILD", world.who_guild()).unwrap();
    let listed: Vec<_> = world
        .zone_who(&request.filter)
        .into_iter()
        .map(|player| player.name)
        .collect();
    assert_eq!(listed, ["Example", "Zed"]);
}

#[test]
fn the_clock_runs_on_from_the_time_the_server_gave() {
    use crate::clock::{Fog, GameTime, ZoneSky};
    let mut world = admitted();
    let now = Instant::now();
    assert_eq!(world.game_time(now), None);
    let noon = GameTime {
        hour: 12,
        minute: 0,
        day: 1,
        month: 1,
        year: 3100,
    };
    world.apply(
        &WorldUpdate::Game(WorldEvent::TimeOfDay(noon)),
        now,
        &NoSpells,
    );
    let later = world
        .game_time(now + std::time::Duration::from_secs(180))
        .unwrap();
    assert_eq!((later.hour, later.minute), (13, 0));
    let sky = ZoneSky {
        sky: 1,
        time_type: 2,
        fog: [Fog {
            color: [10, 20, 30],
            near: 10.0,
            far: 500.0,
        }; 4],
    };
    game(&mut world, WorldEvent::Sky(sky));
    assert_eq!(world.sky(), Some(sky));
}

#[test]
fn a_refused_character_creation_tells_the_player_and_a_created_one_does_not() {
    use crate::creation::CreationOutcome;
    let mut world = ClientWorld::default();
    let answer = |world: &mut ClientWorld, outcome| {
        game(
            world,
            WorldEvent::CharacterCreation {
                name: "Testcleric".into(),
                outcome,
            },
        )
    };
    let refused = answer(&mut world, CreationOutcome::NameRefused);
    assert_eq!(
        refused.notices,
        [Notice::CreationRefused {
            name: "Testcleric".into(),
            outcome: CreationOutcome::NameRefused,
        }]
    );
    assert_eq!(world.creation().map(|last| last.count), Some(1));
    assert_eq!(answer(&mut world, CreationOutcome::Created).notices, []);
    let last = world.creation().unwrap();
    assert_eq!(
        (last.count, last.name.as_str(), last.outcome),
        (2, "Testcleric", CreationOutcome::Created)
    );
}

#[test]
fn a_zone_header_sent_again_changes_the_sky_fog_and_far_clip() {
    use crate::clock::{Fog, ZoneSky};
    use crate::zones::ZoneDescription;
    let mut world = ClientWorld::default();
    let header = |sky: u8, far: f32, max_clip: f32| {
        let sky = ZoneSky {
            sky,
            time_type: 0,
            fog: [Fog {
                color: [200, 200, 220],
                near: 10.0,
                far,
            }; 4],
        };
        let description = ZoneDescription {
            long_name: "Example".into(),
            zone_type: 0,
            gravity: 0.4,
            safe_point: [0.0; 3],
            max_z: 0.0,
            underworld: -1000.0,
            min_clip: 50.0,
            max_clip,
            experience_multiplier: 1.0,
            weather: Default::default(),
            music: None,
            sky_lock: None,
            graveyard_minutes: None,
            classic_model_scale_flag: Some(1),
        };
        (sky, description)
    };
    // At entry the session gives the far clip with the admission, then the
    // header's sky and description; the clip is there from the first frame.
    let mut admission = entered(1);
    if let WorldEvent::Entered { far_clip, .. } = &mut admission {
        *far_clip = Some(1400.0);
    }
    game(&mut world, admission);
    assert_eq!(world.far_clip(), Some(1400.0));
    assert_eq!((world.zone_gravity(), world.min_clip()), (None, None));
    let (sky, description) = header(1, 800.0, 1400.0);
    game(&mut world, WorldEvent::Sky(sky));
    game(&mut world, WorldEvent::ZoneDescription(description));
    assert_eq!((world.sky(), world.far_clip()), (Some(sky), Some(1400.0)));
    assert_eq!(world.zone_gravity(), Some(0.4));
    assert_eq!(
        world.zone_heights(),
        Some(crate::ZoneHeights {
            top: 0.0,
            underworld: -1000.0
        })
    );
    assert_eq!(world.classic_model_scale_flag(), Some(1));
    assert_eq!(world.min_clip(), Some(50.0));
    // A game master's change sends the header again mid-zone: every field it
    // carries takes effect, the clip as well as the sky and fog.
    let (sky, description) = header(0, 500.0, 600.0);
    game(&mut world, WorldEvent::Sky(sky));
    game(&mut world, WorldEvent::ZoneDescription(description));
    assert_eq!((world.sky(), world.far_clip()), (Some(sky), Some(600.0)));
    // A header with no clip leaves the one the world has.
    let (_, description) = header(0, 500.0, 0.0);
    game(&mut world, WorldEvent::ZoneDescription(description));
    assert_eq!(world.far_clip(), Some(600.0));
}

#[test]
fn the_player_has_the_pet_they_own_and_its_buffs() {
    use crate::pets::{PetBuff, PetBuffs};
    let mut world = admitted();
    assert!(world.pet().is_none());
    // A pet the player summoned, and one a charm hands over.
    game(
        &mut world,
        WorldEvent::Spawns(vec![SpawnState {
            body_type: None,
            pet_owner: Some(9),
            hp_percent: Some(100),
            ..spawn(6)
        }]),
    );
    assert_eq!(world.pet().map(|pet| pet.state.spawn_id), Some(6));
    // Its health is its spawn record's until the server reports a change.
    assert_eq!(world.health(6), Some(100));
    let buffs = PetBuffs {
        pet: 6,
        slots: vec![
            Some(PetBuff {
                spell_id: 312,
                ticks: 10,
            }),
            None,
        ],
    };
    game(&mut world, WorldEvent::PetBuffs(buffs.clone()));
    assert_eq!(world.pet_buffs(), Some(&buffs));
    game(
        &mut world,
        WorldEvent::PetOwner {
            spawn_id: 6,
            owner: None,
        },
    );
    assert!(world.pet().is_none());
    assert_eq!(world.pet_buffs(), None);
    game(
        &mut world,
        WorldEvent::PetOwner {
            spawn_id: 5,
            owner: Some(9),
        },
    );
    assert_eq!(world.pet().map(|pet| pet.state.spawn_id), Some(5));
}

#[test]
fn pet_buffs_and_command_identity_follow_ownership_and_incarnation() {
    use crate::{
        control::Charm,
        pets::{PetBuffs, PetIdentity},
    };
    let mut world = admitted();
    let charm = |owner_id, charmed| {
        WorldEvent::Charm(Charm {
            owner_id,
            pet_id: 5,
            charmed,
        })
    };
    let identity = |revision| PetIdentity {
        spawn_id: 5,
        revision,
    };
    let projection = |session_id, revision| {
        WorldEvent::PetAnswer(Admitted {
            session_id,
            event: PetAnswer::Own {
                pet: Some(identity(revision)),
            },
        })
    };
    let buffs = WorldEvent::PetBuffs(PetBuffs {
        pet: 5,
        slots: vec![None],
    });
    let pet = || SpawnState {
        body_type: None,
        pet_owner: Some(9),
        ..spawn(5)
    };

    game(&mut world, buffs.clone());
    game(&mut world, charm(Some(9), true));
    assert_eq!(world.pet().map(|pet| pet.state.spawn_id), Some(5));
    assert!(world.pet_buffs().is_some());
    game(&mut world, projection(1, 1));
    game(&mut world, charm(None, false));
    game(&mut world, charm(Some(20), false));
    assert_eq!(world.pet_intent(), Some(identity(1)));
    assert!(world.pet_buffs().is_some());

    game(&mut world, charm(Some(9), false));
    assert!(world.pet().is_none());
    game(&mut world, buffs.clone());
    game(&mut world, charm(Some(9), true));
    game(&mut world, projection(1, 2));
    assert_eq!(world.pet_intent(), Some(identity(2)));
    assert!(world.pet_buffs().is_none());

    game(&mut world, buffs.clone());
    game(&mut world, WorldEvent::Spawns(vec![pet()]));
    assert!(world.pet_intent().is_none());
    assert!(world.pet_buffs().is_none());
    game(&mut world, projection(1, 3));
    game(&mut world, buffs);
    game(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 5,
            killer_id: 0,
            corpse_id: 5,
            bind_zone_id: 0,
            corpse_name: None,
        }),
    );
    assert_eq!(world.spawn(5).unwrap().state.kind, SpawnKind::NpcCorpse);
    assert!(world.pet().is_none());
    assert!(world.pet_buffs().is_none());

    game(&mut world, entered(2));
    connection(&mut world, true, false);
    game(&mut world, WorldEvent::Spawns(vec![pet()]));
    assert!(game(&mut world, projection(1, 3)).ignored());
    assert!(world.pet_intent().is_none());
    game(&mut world, projection(2, 1));
    assert_eq!(world.pet_intent(), Some(identity(1)));
    game(
        &mut world,
        WorldEvent::ZoningAnswer(Admitted {
            session_id: 2,
            event: ZoningAnswer::DeathBind,
        }),
    );
    assert!(world.pet().is_none());
    assert!(world.pet_intent().is_none());
}

#[test]
fn last_names_change_by_the_name_spawned_with() {
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::Spawns(vec![
            SpawnState {
                body_type: None,
                name: "Examplar".into(),
                kind: SpawnKind::Player,
                ..spawn(6)
            },
            spawn(7),
        ]),
    );
    for (name, last_name) in [("Examplar", "Exemplum"), ("Example", "Sample")] {
        game(
            &mut world,
            WorldEvent::LastName {
                name: name.into(),
                last_name: last_name.into(),
            },
        );
    }
    let last_name = |id| world.spawn(id).unwrap().state.name_parts.last_name.clone();
    assert_eq!(last_name(6), "Exemplum");
    assert_eq!(last_name(7), "");
    assert_eq!(world.player().unwrap().name_parts.last_name, "Sample");
    // A last name taken away leaves none.
    game(
        &mut world,
        WorldEvent::LastName {
            name: "Examplar".into(),
            last_name: String::new(),
        },
    );
    assert_eq!(world.spawn(6).unwrap().state.name_parts.last_name, "");
}

fn trainee_with_skills_and_languages() -> ClientWorld {
    let mut world = ClientWorld::default();
    let mut trainee = player(9);
    trainee.skills = Some(vec![0; 100]);
    trainee.languages = Some(vec![0; 28]);
    trainee.practice_points = Some(5);
    game(
        &mut world,
        WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 1,
            zone: "qeynos".into(),
            player: Box::new(trainee),
            far_clip: None,
            server: crate::server_rules::Server::EqEmu,
            zone_id: 0,
        },
    );
    connection(&mut world, true, false);
    world
}

#[test]
fn titanium_practice_press_is_local_and_skill_news_never_spends_twice() {
    use crate::training::{PracticePoints, TrainingSubject, TrainingUpdate};
    let mut world = trainee_with_skills_and_languages();
    game(&mut world, WorldEvent::PracticePoints(3));
    game(
        &mut world,
        WorldEvent::Skill {
            skill_id: 30,
            value: 12,
        },
    );
    let press = game(
        &mut world,
        WorldEvent::Training(TrainingUpdate::Practiced {
            subject: TrainingSubject::Skill(30),
            from: 12,
            cost: 0,
        }),
    );
    assert_eq!(press.notices, Vec::<Notice>::new());
    assert_eq!(world.player().unwrap().skills.as_ref().unwrap()[30], 13);
    game(&mut world, WorldEvent::PracticePoints(2));
    let received = game(
        &mut world,
        WorldEvent::Skill {
            skill_id: 30,
            value: 13,
        },
    );
    assert_eq!(
        received.notices,
        [Notice::SkillUp {
            skill: 30,
            value: 13
        }]
    );
    assert_eq!(world.training_points(), PracticePoints::Balance(2));
    let corrected = game(
        &mut world,
        WorldEvent::Skill {
            skill_id: 30,
            value: 10,
        },
    );
    assert_eq!(
        corrected.notices,
        [Notice::SkillUp {
            skill: 30,
            value: 10
        }]
    );
    assert_eq!(world.player().unwrap().skills.as_ref().unwrap()[30], 10);
    assert_eq!(world.training_points(), PracticePoints::Balance(2));
    game(&mut world, WorldEvent::Training(TrainingUpdate::Ended));
    assert_eq!(world.training_points(), PracticePoints::Balance(2));
    game(&mut world, WorldEvent::PracticePoints(7));
    assert_eq!(world.training_points(), PracticePoints::Balance(7));
    let first = game(
        &mut world,
        WorldEvent::Training(TrainingUpdate::Practiced {
            subject: TrainingSubject::Skill(0),
            from: 0,
            cost: 0,
        }),
    );
    assert!(matches!(
        first.notices.as_slice(),
        [Notice::SkillPracticed { skill: 0, .. }]
    ));
    assert_eq!(world.player().unwrap().skills.as_ref().unwrap()[0], 0);
}

#[test]
fn training_opens_raises_skills_with_a_line_and_closes() {
    use crate::training::{TrainingOffer, TrainingUpdate};
    let mut world = trainee_with_skills_and_languages();
    let mut caps = vec![0; 100];
    caps[30] = 200;
    game(
        &mut world,
        WorldEvent::Training(TrainingUpdate::Offered(TrainingOffer {
            trainer: 42,
            caps,
            language_caps: Vec::new(),
            price_scale: None,
        })),
    );
    assert_eq!(world.training().map(|offer| offer.trainer), Some(42));
    let changes = game(
        &mut world,
        WorldEvent::Training(TrainingUpdate::Trained {
            skill: 30,
            value: 1,
            cost: 0,
        }),
    );
    assert_eq!(
        changes.notices,
        [Notice::SkillUp {
            skill: 30,
            value: 1
        }]
    );
    game(&mut world, WorldEvent::PracticePoints(4));
    assert_eq!(
        world.player().and_then(|player| player.practice_points),
        Some(4)
    );
    game(&mut world, WorldEvent::Disciplines(vec![4585, 0]));
    assert_eq!(
        world.player().and_then(|player| player.disciplines.clone()),
        Some(vec![4585, 0])
    );
    // A value that does not rise says nothing.
    let changes = game(
        &mut world,
        WorldEvent::Skill {
            skill_id: 30,
            value: 1,
        },
    );
    assert_eq!(changes.notices.len(), 0);
    game(&mut world, WorldEvent::Training(TrainingUpdate::Ended));
    assert!(world.training().is_none());
    let changes = game(
        &mut world,
        WorldEvent::TrainingAnswer(Admitted {
            session_id: 1,
            event: TrainingAnswer::Refused {
                reason: "No practice points".into(),
                string_id: Some(0x327d),
                arguments: Vec::new(),
            },
        }),
    );
    assert_eq!(
        changes.notices,
        [Notice::TrainingRefused {
            reason: "No practice points".into(),
            string_id: Some(0x327d),
            arguments: Vec::new(),
            common_alternate: None,
        }]
    );
}

#[test]
fn a_mac_language_practice_says_the_programs_line_naming_the_guildmaster_as_shown() {
    use crate::training::{TrainingOffer, TrainingUpdate};
    let mut world = trainee_with_skills_and_languages();
    world.carry_as(crate::GameDialect::EqMac);
    let mut guildmaster = spawn(42);
    guildmaster.name = "Guildmaster_Synthetic000".into();
    game(&mut world, WorldEvent::Spawns(vec![guildmaster]));
    game(
        &mut world,
        WorldEvent::Training(TrainingUpdate::Offered(TrainingOffer {
            trainer: 42,
            caps: vec![0; 100],
            language_caps: vec![201; 26],
            price_scale: None,
        })),
    );
    for (value, first) in [(1, true), (2, false)] {
        let changes = game(
            &mut world,
            WorldEvent::Training(TrainingUpdate::Trained {
                skill: 105,
                value,
                cost: 0,
            }),
        );
        assert_eq!(
            changes.notices,
            [Notice::LanguagePracticed {
                trainer: "Guildmaster Synthetic".into(),
                language: 5,
                first,
                common_alternate: None,
            }]
        );
    }
    // The coin refusal names the guildmaster the same way.
    let changes = game(
        &mut world,
        WorldEvent::TrainingAnswer(Admitted {
            session_id: 1,
            event: TrainingAnswer::Refused {
                reason: "own words".into(),
                string_id: Some(0x2f21),
                arguments: vec!["Guildmaster_Synthetic000".into()],
            },
        }),
    );
    assert_eq!(
        changes.notices,
        [Notice::TrainingRefused {
            reason: "own words".into(),
            string_id: Some(0x2f21),
            arguments: vec!["Guildmaster Synthetic".into()],
            common_alternate: None,
        }]
    );
    // A skill practice says only its skill-up.
    let changes = game(
        &mut world,
        WorldEvent::Training(TrainingUpdate::Trained {
            skill: 30,
            value: 1,
            cost: 0,
        }),
    );
    assert_eq!(
        changes.notices,
        [Notice::SkillUp {
            skill: 30,
            value: 1
        }]
    );
}

#[test]
fn language_training_updates_its_bank_and_retains_unknown_points() {
    use crate::training::{TrainingOffer, TrainingUpdate};
    let mut world = trainee_with_skills_and_languages();
    game(
        &mut world,
        WorldEvent::Training(TrainingUpdate::Offered(TrainingOffer {
            trainer: 42,
            caps: vec![0; 100],
            language_caps: vec![100; 26],
            price_scale: None,
        })),
    );
    let revision = world.skills_revision();
    let changes = game(
        &mut world,
        WorldEvent::Training(TrainingUpdate::Trained {
            skill: 105,
            value: 1,
            cost: 0,
        }),
    );
    let player = world.player().unwrap();
    assert_eq!(player.languages.as_ref().unwrap()[5], 1);
    assert_eq!(player.skills.as_ref().unwrap()[5], 0);
    assert_eq!(
        changes.notices,
        Vec::<Notice>::new(),
        "a language must not produce an ordinary skill notice"
    );
    assert!(world.skills_revision() > revision);
    game(&mut world, WorldEvent::PracticePoints(4));
    assert_eq!(
        world.training_points(),
        crate::training::PracticePoints::Balance(4)
    );
    game(
        &mut world,
        WorldEvent::Training(TrainingUpdate::PointsUncertain),
    );
    assert_eq!(
        world.training_points(),
        crate::training::PracticePoints::Unknown
    );
    // A late proficiency update cannot establish a point balance.
    game(
        &mut world,
        WorldEvent::Skill {
            skill_id: 105,
            value: 2,
        },
    );
    assert_eq!(
        world.training_points(),
        crate::training::PracticePoints::Unknown
    );
    assert_eq!(world.player().unwrap().languages.as_ref().unwrap()[5], 2);
}

#[test]
fn resurrection_consent_is_scoped_to_the_offer_and_admission() {
    let mut world = admitted();
    let event = |session_id, sequence| {
        let mut body = vec![0; 228];
        body[24..31].copy_from_slice(b"Example");
        body[92..98].copy_from_slice(b"Tester");
        body[160..177].copy_from_slice(b"Example's corpse0");
        WorldEvent::Resurrection(ConsentOffer {
            id: ConsentId {
                session_id,
                kind: ConsentKind::Resurrection,
                sequence,
            },
            offer: crate::resurrection::titanium_offer(&body).unwrap(),
            expires_at: Instant::now() + std::time::Duration::from_secs(300),
        })
    };
    game(&mut world, event(1, 1));
    let first = world.resurrection().unwrap().id;
    game(&mut world, event(1, 2));
    let second = world.resurrection().unwrap().id;
    world.dismiss_consent(first);
    game(
        &mut world,
        WorldEvent::ConsentClosed {
            id: first,
            closure: ConsentClosure::AnswerSent { accept: true },
        },
    );
    assert_eq!(world.resurrection().unwrap().id, second);
    assert_eq!(
        world.last_consent_close(),
        Some((first, ConsentClosure::AnswerSent { accept: true }))
    );
    assert!(world.in_world());

    game(
        &mut world,
        WorldEvent::ZoningAnswer(Admitted {
            session_id: 1,
            event: ZoningAnswer::DeathBind,
        }),
    );
    assert!(world.resurrection().is_none());
    assert!(game(&mut world, event(1, 3)).ignored());
    game(&mut world, entered(2));
    connection(&mut world, true, false);
    assert!(game(&mut world, event(1, 4)).ignored());
    game(&mut world, event(2, 1));
    let next = world.resurrection().unwrap().id;
    let late = game(
        &mut world,
        WorldEvent::ConsentClosed {
            id: first,
            closure: ConsentClosure::Expired,
        },
    );
    assert!(late.ignored());
    assert_eq!(world.resurrection().unwrap().id, next);
}

#[test]
fn a_text_is_read_until_put_away_or_the_player_enters_a_zone() {
    let mut world = admitted();
    let book = || {
        WorldEvent::BookText(crate::books::BookText {
            kind: 1,
            text: "Chapter one".into(),
        })
    };
    game(&mut world, book());
    assert_eq!(world.reading().map(|text| text.kind), Some(1));
    world.close_reading();
    assert!(world.reading().is_none());
    game(&mut world, book());
    game(&mut world, entered(2));
    assert!(world.reading().is_none());
    // A request this session would not send says why; another session's
    // refusal is not this player's news.
    let reason = "That is not something you can read.";
    let changes = game(
        &mut world,
        WorldEvent::ReadAnswer(Admitted {
            session_id: 2,
            event: ReadAnswer::Refused {
                reason: reason.into(),
            },
        }),
    );
    assert_eq!(changes.notices, [Notice::ReadRefused(reason.into())]);
    let changes = game(
        &mut world,
        WorldEvent::ReadAnswer(Admitted {
            session_id: 1,
            event: ReadAnswer::Refused {
                reason: reason.into(),
            },
        }),
    );
    assert_eq!(changes.notices.len(), 0);
}

#[test]
fn reading_text_cannot_reopen_after_disconnect_or_become_a_note_for_unknown_titanium_kind() {
    let mut world = admitted();
    let text = |kind| {
        WorldEvent::BookText(crate::books::BookText {
            kind,
            text: "Synthetic server text".into(),
        })
    };
    game(&mut world, text(1));
    let before = world.reading().cloned();
    for kind in [2, 255] {
        assert!(game(&mut world, text(kind)).ignored());
        assert_eq!(world.reading(), before.as_ref());
    }
    connection(&mut world, false, false);
    assert!(world.reading().is_none());
    assert!(game(&mut world, text(0)).ignored());
    assert!(world.reading().is_none());
    game(&mut world, entered(2));
    assert!(game(&mut world, text(1)).ignored());
    connection(&mut world, true, false);
    game(&mut world, text(0));
    assert_eq!(world.reading().map(|text| text.kind), Some(0));
}

#[test]
fn death_and_zone_transfer_clear_reading_and_ignore_late_text_while_suspended() {
    for reset in [
        WorldEvent::Death(crate::Death {
            spawn_id: 9,
            killer_id: 5,
            corpse_id: 0,
            bind_zone_id: 0,
            corpse_name: None,
        }),
        WorldEvent::ZoneTransfer(crate::ZoneOffer {
            zone_id: 2,
            instance_id: 0,
            position: WorldPosition::default(),
            reason: 0,
            to_bind: false,
            solicited: true,
        }),
    ] {
        let mut world = admitted();
        let text = WorldEvent::BookText(crate::books::BookText {
            kind: 0,
            text: "Synthetic text".into(),
        });
        game(&mut world, text.clone());
        assert!(world.reading().is_some());
        game(&mut world, reset);
        assert!(world.reading().is_none());
        assert!(game(&mut world, text).ignored());
        assert!(world.reading().is_none());
    }
}

#[test]
fn a_combine_is_under_way_until_the_server_answers() {
    use crate::{inventory::InventorySlot, tradeskills::CombineUpdate};
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::Combine(CombineUpdate::Started(InventorySlot(25))),
    );
    assert_eq!(world.combining(), Some(InventorySlot(25)));
    game(&mut world, WorldEvent::Combine(CombineUpdate::Answered));
    assert_eq!(world.combining(), None);
    // Zoning forgets a combine the old zone never answered.
    game(
        &mut world,
        WorldEvent::Combine(CombineUpdate::Started(InventorySlot(25))),
    );
    game(&mut world, entered(2));
    assert_eq!(world.combining(), None);
    let reason = "Your cursor must be empty to combine.";
    let changes = game(
        &mut world,
        WorldEvent::CombineAnswer(Admitted {
            session_id: 2,
            event: CombineAnswer::Refused {
                reason: reason.into(),
                string_id: Some(crate::tradeskills::HANDS_FULL),
            },
        }),
    );
    assert_eq!(
        changes.notices,
        [Notice::CombineRefused {
            reason: reason.into(),
            string_id: Some(crate::tradeskills::HANDS_FULL),
        }]
    );
}

#[test]
fn a_combine_reset_never_supplies_consumption_or_a_product() {
    use crate::{
        inventory::{InventorySlot, InventoryUpdate},
        tradeskills::CombineUpdate,
    };
    let mut world = admitted();
    let mut kit = chest();
    kit.slot = InventorySlot(23);
    kit.bag_slots = 10;
    kit.rules.bag_type = 16;
    let mut component = chest();
    component.slot = InventorySlot(261);
    game(
        &mut world,
        WorldEvent::Inventory(InventoryUpdate::Snapshot(vec![kit, component])),
    );
    let before = world.inventory().items().clone();
    game(
        &mut world,
        WorldEvent::Combine(CombineUpdate::Started(InventorySlot(23))),
    );
    game(&mut world, WorldEvent::Combine(CombineUpdate::Answered));
    assert!(world.combining().is_none());
    assert_eq!(world.inventory().items(), &before);
    assert!(
        !world
            .inventory()
            .items()
            .contains_key(&InventorySlot::CURSOR)
    );
    game(
        &mut world,
        WorldEvent::Inventory(InventoryUpdate::Consume {
            slot: InventorySlot(261),
            charge: false,
        }),
    );
    assert!(!world.inventory().items().contains_key(&InventorySlot(261)));
    let mut product = chest();
    product.slot = InventorySlot::CURSOR;
    game(
        &mut world,
        WorldEvent::Inventory(InventoryUpdate::Cursor(vec![product])),
    );
    assert!(
        world
            .inventory()
            .items()
            .contains_key(&InventorySlot::CURSOR)
    );
}

#[test]
fn a_world_container_opens_only_when_asked_and_closes_with_the_player() {
    use crate::ground::{ContainerView, ObjectUpdate};
    let mut world = admitted();
    let view = |open| ContainerView {
        player_id: 9,
        drop_id: 40,
        open,
        object_type: 15,
        icon: 0,
        name: String::new(),
    };
    // A container the player did not ask for never shows.
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(view(true))),
    );
    assert!(world.container().is_none());
    world.ask_container(40);
    let changes = game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(view(false))),
    );
    assert_eq!(changes.notices, [Notice::ContainerInUse]);
    assert!(world.container().is_none());
    world.ask_container(40);
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(view(true))),
    );
    assert_eq!(world.container().map(|view| view.drop_id), Some(40));
    world.close_container();
    assert!(world.container().is_none());
    // The session closes one the player walked away from; another's closing
    // leaves it open.
    world.ask_container(40);
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(view(true))),
    );
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Closed { drop_id: 41 }),
    );
    assert!(world.container().is_some());
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Closed { drop_id: 40 }),
    );
    assert!(world.container().is_none());
    // Zoning forgets an open container.
    world.ask_container(40);
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(view(true))),
    );
    game(&mut world, entered(2));
    assert!(world.container().is_none());
}

#[test]
fn only_the_current_matching_station_refusal_clears_its_request() {
    let mut world = admitted();
    world.ask_container(40);
    for (session_id, drop_id, error) in [
        (0, 40, Some("stale refusal")),
        (1, 41, Some("unrelated pickup refusal")),
        (1, 40, None),
    ] {
        game(
            &mut world,
            WorldEvent::ObjectAnswer(Admitted {
                session_id,
                event: ObjectAnswer::Action {
                    drop_id,
                    error: error.map(str::to_owned),
                },
            }),
        );
        assert_eq!(world.pending_container_open(), Some(40));
    }
    let changes = game(
        &mut world,
        WorldEvent::ObjectAnswer(Admitted {
            session_id: 1,
            event: ObjectAnswer::Action {
                drop_id: 40,
                error: Some("only an ordinary forge is available".into()),
            },
        }),
    );
    assert!(world.pending_container_open().is_none());
    assert!(world.container().is_none());
    assert!(matches!(
        changes.notices.as_slice(),
        [Notice::GroundRefused(_)]
    ));
}

#[test]
fn abilities_the_server_does_not_offer_are_told_apart() {
    use crate::abilities::Ability;
    let mut world = admitted();
    // Before the session says, every ability counts as offered.
    assert!(world.ability_offered(Ability::Fishing));
    game(
        &mut world,
        WorldEvent::AbilitiesOffered(vec![Ability::Kick, Ability::Bash]),
    );
    assert!(world.ability_offered(Ability::Kick));
    assert!(!world.ability_offered(Ability::Fishing));
    // The player still has fishing; it shows greyed rather than missing.
    assert!(world.abilities().contains(&Ability::Fishing));
}

#[test]
fn a_group_follows_the_servers_word_and_says_what_happened() {
    use crate::group::GroupUpdate;
    let mut world = admitted();
    let news = |world: &mut ClientWorld, update| game(world, WorldEvent::Group(update)).notices;
    let said = |notice| [Notice::Group(notice)];
    let friend = || Party::Named("Friend".into());
    // An invitation waits until the player answers it.
    assert_eq!(
        news(
            &mut world,
            GroupUpdate::Invited {
                inviter: "Leader".into(),
                player: "Example".into(),
                kind: crate::group::InvitationKind::Initial,
                id: crate::group::InvitationId::new(1),
            }
        ),
        said(GroupNotice::Invited("Leader".into()))
    );
    assert_eq!(world.group_invitation(), Some("Leader"));
    assert_eq!(
        news(
            &mut world,
            GroupUpdate::Following {
                inviter: "Leader".into()
            }
        ),
        said(GroupNotice::Following("Leader".into()))
    );
    assert_eq!(world.group_invitation(), None);
    // The list that follows joining says the player joined; the leader is
    // among the others.
    let list = || GroupUpdate::Members {
        leader: "Leader".into(),
        members: vec!["Leader".into(), "Friend".into()],
    };
    assert_eq!(
        news(&mut world, list()),
        said(GroupNotice::Joined(Party::Player))
    );
    let group = world.group().cloned().unwrap();
    assert_eq!(
        (group.leader.as_deref(), group.members.len()),
        (Some("Leader"), 2)
    );
    assert!(!world.leads_group());
    // Another list, as after zoning, says nothing.
    assert_eq!(news(&mut world, list()), []);
    // Others leave, and the player is made the leader.
    assert_eq!(
        news(
            &mut world,
            GroupUpdate::Left {
                member: "Friend".into()
            }
        ),
        said(GroupNotice::Left(friend()))
    );
    assert_eq!(
        news(
            &mut world,
            GroupUpdate::Leader {
                name: "Example".into()
            }
        ),
        said(GroupNotice::Leader(Party::Player))
    );
    assert!(world.leads_group());
    assert_eq!(
        world.group().map(|group| group.members.clone()),
        Some(vec!["Leader".to_owned()])
    );
    // The player leaving ends their group.
    assert_eq!(
        news(
            &mut world,
            GroupUpdate::Left {
                member: "Example".into()
            }
        ),
        said(GroupNotice::Left(Party::Player))
    );
    assert!(world.group().is_none());
}

#[test]
fn only_a_change_of_leader_says_so() {
    use crate::group::GroupUpdate;
    let mut world = admitted();
    let news = |world: &mut ClientWorld, update| game(world, WorldEvent::Group(update)).notices;
    let leader = |name: &str| GroupUpdate::Leader { name: name.into() };
    // Outside a group, a leader is nothing to the player.
    assert_eq!(news(&mut world, leader("Leader")), []);
    assert!(world.group().is_none());
    // A list naming no leader, as TAKP's profile gives after a zone
    // change: the leader named next is learned quietly.
    assert_eq!(
        news(
            &mut world,
            GroupUpdate::Members {
                leader: String::new(),
                members: vec!["Leader".into(), "Friend".into()],
            }
        ),
        []
    );
    assert_eq!(news(&mut world, leader("Leader")), []);
    assert_eq!(
        world.group().and_then(|group| group.leader.as_deref()),
        Some("Leader")
    );
    // The same leader again says nothing; a new one says so.
    assert_eq!(news(&mut world, leader("leader")), []);
    assert_eq!(
        news(&mut world, leader("Friend")),
        [Notice::Group(GroupNotice::Leader(Party::Named(
            "Friend".into()
        )))]
    );
}

#[test]
fn a_group_the_player_formed_is_theirs_to_lead_until_it_ends() {
    use crate::group::GroupUpdate;
    let mut world = admitted();
    let news = |world: &mut ClientWorld, update| game(world, WorldEvent::Group(update)).notices;
    let said = |notice| [Notice::Group(notice)];
    let friend = || Party::Named("Friend".into());
    // Forming one makes the player its leader; others join it.
    assert_eq!(
        news(
            &mut world,
            GroupUpdate::Formed {
                leader: "Example".into()
            }
        ),
        said(GroupNotice::Formed)
    );
    assert_eq!(
        news(
            &mut world,
            GroupUpdate::Joined {
                member: "Friend".into()
            }
        ),
        said(GroupNotice::Joined(friend()))
    );
    // The invitee's acceptance, which follows their join, says nothing.
    assert_eq!(
        news(
            &mut world,
            GroupUpdate::Accepted {
                member: "Friend".into()
            }
        ),
        []
    );
    assert!(world.leads_group());
    assert_eq!(
        news(&mut world, GroupUpdate::Disbanded),
        said(GroupNotice::Disbanded)
    );
    assert!(world.group().is_none());
    // A new admission forgets the group, which the server lists again.
    news(
        &mut world,
        GroupUpdate::Formed {
            leader: "Example".into(),
        },
    );
    game(&mut world, entered(2));
    assert!(world.group().is_none());
}

#[test]
fn a_group_request_refused_is_said_for_its_admission_alone() {
    let mut world = admitted();
    let refused = |session_id| {
        WorldEvent::GroupAnswer(Admitted {
            session_id,
            event: GroupAnswer::Refused {
                reason: "No".into(),
                string_id: Some(12267),
            },
        })
    };
    assert_eq!(
        game(&mut world, refused(1)).notices,
        [Notice::GroupRefused {
            reason: "No".into(),
            string_id: Some(12267),
        }]
    );
    assert!(game(&mut world, refused(9)).ignored());
}

#[test]
fn the_players_own_listing_changes_and_says_which() {
    use crate::listing::{Anonymity, ListingChange};
    let mut world = admitted();
    let set = |world: &mut ClientWorld, session_id, change| {
        game(
            world,
            WorldEvent::ListingAnswer(Admitted {
                session_id,
                event: ListingAnswer::Set { change },
            }),
        )
    };
    assert_eq!(
        set(&mut world, 1, ListingChange::Away(true)).notices,
        [Notice::Listing(ListingNotice::Away(true))]
    );
    assert!(world.player().unwrap().listing.away);
    for (anonymity, said) in [
        (Anonymity::Anonymous, ListingNotice::Anonymous(true)),
        (Anonymity::Open, ListingNotice::Anonymous(false)),
        (Anonymity::Roleplaying, ListingNotice::Roleplaying(true)),
        (Anonymity::Open, ListingNotice::Roleplaying(false)),
        // `/roleplay` from anonymous keeps the anonymous bit and says the
        // roleplaying line both ways; `/anonymous` from roleplaying writes
        // 1 and says the anonymous line.
        (Anonymity::Anonymous, ListingNotice::Anonymous(true)),
        (
            Anonymity::AnonymousRoleplaying,
            ListingNotice::Roleplaying(true),
        ),
        (Anonymity::Anonymous, ListingNotice::Roleplaying(false)),
        (
            Anonymity::AnonymousRoleplaying,
            ListingNotice::Roleplaying(true),
        ),
        (Anonymity::Open, ListingNotice::Anonymous(false)),
        (Anonymity::Roleplaying, ListingNotice::Roleplaying(true)),
        (Anonymity::Anonymous, ListingNotice::Anonymous(true)),
    ] {
        assert_eq!(
            set(&mut world, 1, ListingChange::Anonymity(anonymity)).notices,
            [Notice::Listing(said)]
        );
        assert_eq!(world.player().unwrap().listing.anonymity, anonymity);
    }
    // A change made for an earlier admission says nothing.
    assert!(set(&mut world, 9, ListingChange::Away(false)).ignored());
    assert!(world.player().unwrap().listing.away);
}

#[test]
fn anonymous_and_roleplay_requests_wait_for_an_own_listing_update() {
    use crate::listing::{Anonymity, ListingChange};
    let mut world = admitted();
    let own = world.player().unwrap().spawn_id;
    for value in [
        Anonymity::Anonymous,
        Anonymity::Open,
        Anonymity::Roleplaying,
        Anonymity::Open,
    ] {
        let before = world.player().unwrap().listing;
        let change = ListingChange::Anonymity(value);
        let request = |session_id| {
            WorldEvent::ListingAnswer(Admitted {
                session_id,
                event: ListingAnswer::Requested { change },
            })
        };
        assert_eq!(
            game(&mut world, request(1)).notices,
            [Notice::ListingRequested(change)]
        );
        assert!(game(&mut world, request(9)).ignored());
        game(
            &mut world,
            WorldEvent::Listing {
                spawn_id: own + 1,
                change,
            },
        );
        assert_eq!(world.player().unwrap().listing, before);
        let received = game(
            &mut world,
            WorldEvent::Listing {
                spawn_id: own,
                change,
            },
        );
        assert_eq!(received.notices, []);
        assert_eq!(world.player().unwrap().listing.anonymity, value);
    }
}

#[test]
fn a_listing_request_keeps_the_received_state_until_an_update_arrives() {
    use crate::listing::ListingChange;
    let mut world = admitted();
    let player = world.player().unwrap().spawn_id;
    let change = ListingChange::Away(true);
    let initial = world.player().unwrap().listing;
    let requested = |session_id| {
        WorldEvent::ListingAnswer(Admitted {
            session_id,
            event: ListingAnswer::Requested { change },
        })
    };
    assert_eq!(
        game(&mut world, requested(1)).notices,
        [Notice::ListingRequested(change)]
    );
    assert_eq!(world.player().unwrap().listing, initial);
    assert!(game(&mut world, requested(9)).ignored());
    game(
        &mut world,
        WorldEvent::Listing {
            spawn_id: player,
            change,
        },
    );
    assert!(world.player().unwrap().listing.away);
}

#[test]
fn a_roll_is_said_and_an_assist_answer_is_taken_once() {
    use crate::socials::{Assisted, Roll};
    let mut world = admitted();
    let roll = Roll {
        name: "Friend".into(),
        low: 1,
        high: 6,
        result: 4,
    };
    assert_eq!(
        game(&mut world, WorldEvent::Roll(roll.clone())).notices,
        [Notice::Roll(roll)]
    );
    game(
        &mut world,
        WorldEvent::Assisted(Assisted { target: Some(5) }),
    );
    assert_eq!(world.take_assisted(), Some(5));
    assert_eq!(world.take_assisted(), None);
    // An answer naming no one leaves the target as it was.
    game(&mut world, WorldEvent::Assisted(Assisted { target: None }));
    assert_eq!(world.take_assisted(), None);
}

#[test]
fn a_raid_formed_joined_and_left_says_what_happened() {
    use crate::raid::{RaidMember, RaidUpdate};
    let raid_news = |world: &mut ClientWorld, update| game(world, WorldEvent::Raid(update)).notices;
    let said = |notice| vec![Notice::Raid(notice)];
    let record = |name: &str| RaidMember {
        name: name.into(),
        group: None,
        class: 1,
        level: 1,
        group_leader: false,
    };
    let member = |name: &str| RaidUpdate::Added(record(name));
    // A member the server lists as the player joins or enters a zone, as
    // the session tells them apart.
    let listed = |name: &str| RaidUpdate::Listed(record(name));
    let created = |leader: &str| RaidUpdate::Created {
        leader: leader.into(),
    };
    // The player forms a raid with the one they invited.
    let mut leader = admitted();
    raid_news(
        &mut leader,
        RaidUpdate::Inviting {
            player: "Friend".into(),
        },
    );
    assert_eq!(
        raid_news(&mut leader, created("Example")),
        said(RaidNotice::Formed)
    );
    assert_eq!(raid_news(&mut leader, member("Example")), []);
    assert_eq!(
        raid_news(&mut leader, member("Friend")),
        said(RaidNotice::Joined(Party::Named("Friend".into())))
    );
    assert!(leader.leads_raid());
    assert_eq!(leader.raid().map(|raid| raid.members.len()), Some(2));
    // The one invited joins: the list that follows says nothing.
    let mut joiner = admitted();
    raid_news(
        &mut joiner,
        RaidUpdate::Invited {
            inviter: "Leader".into(),
        },
    );
    assert_eq!(joiner.raid_invitation(), Some("Leader"));
    raid_news(
        &mut joiner,
        RaidUpdate::Accepting {
            inviter: "Leader".into(),
        },
    );
    assert_eq!(
        raid_news(&mut joiner, created("Leader")),
        said(RaidNotice::Joined(Party::Player))
    );
    assert_eq!(raid_news(&mut joiner, listed("Leader")), []);
    assert_eq!(raid_news(&mut joiner, listed("Example")), []);
    assert_eq!(
        raid_news(
            &mut joiner,
            RaidUpdate::Leader {
                name: "Leader".into()
            }
        ),
        []
    );
    // Later joins and leaves say so.
    assert_eq!(
        raid_news(&mut joiner, member("Third")),
        said(RaidNotice::Joined(Party::Named("Third".into())))
    );
    assert_eq!(
        raid_news(
            &mut joiner,
            RaidUpdate::Removed {
                member: "Third".into()
            }
        ),
        said(RaidNotice::Left(Party::Named("Third".into())))
    );
    // Leaving: removed, then the raid's end, which says nothing more.
    assert_eq!(
        raid_news(
            &mut joiner,
            RaidUpdate::Removed {
                member: "Example".into()
            }
        ),
        said(RaidNotice::Left(Party::Player))
    );
    assert_eq!(raid_news(&mut joiner, RaidUpdate::Disbanded), []);
    assert!(joiner.raid().is_none());
    // A group the player is not in, ended as they leave a raid, says
    // nothing.
    assert_eq!(
        game(
            &mut joiner,
            WorldEvent::Group(crate::group::GroupUpdate::Disbanded)
        )
        .notices,
        []
    );
    // Entering a zone lists the raid again without a word.
    raid_news(&mut leader, RaidUpdate::Leaving);
    game(&mut leader, entered(2));
    assert!(leader.raid().is_none());
    assert_eq!(raid_news(&mut leader, created("Example")), []);
    assert_eq!(raid_news(&mut leader, listed("Friend")), []);
}

#[test]
fn raid_invitation_reset_clears_pending_even_without_a_roster() {
    use crate::raid::RaidUpdate;
    for reset in [
        RaidUpdate::Disbanded,
        RaidUpdate::Removed {
            member: "eXaMpLe".into(),
        },
    ] {
        let mut world = admitted();
        game(
            &mut world,
            WorldEvent::Raid(RaidUpdate::Invited {
                inviter: "Old".into(),
            }),
        );
        assert_eq!(world.raid_invitation(), Some("Old"));
        let news = game(&mut world, WorldEvent::Raid(reset.clone()));
        assert_eq!(world.raid_invitation(), None);
        assert!(world.raid().is_none());
        if matches!(reset, RaidUpdate::Disbanded) {
            assert!(
                news.notices.is_empty(),
                "no invented raid-disband notice without a roster"
            );
        }
        game(
            &mut world,
            WorldEvent::Raid(RaidUpdate::Invited {
                inviter: "Fresh".into(),
            }),
        );
        assert_eq!(world.raid_invitation(), Some("Fresh"));
    }
}

#[test]
fn raid_invitation_other_removal_and_admission_controls() {
    use crate::raid::RaidUpdate;
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::Raid(RaidUpdate::Invited {
            inviter: "Leader".into(),
        }),
    );
    game(
        &mut world,
        WorldEvent::Raid(RaidUpdate::Removed {
            member: "Other".into(),
        }),
    );
    assert_eq!(world.raid_invitation(), Some("Leader"));
    game(&mut world, entered(2));
    assert_eq!(world.raid_invitation(), None);
}

#[test]
fn raid_invitation_real_reset_drops_old_join_or_form_wording() {
    use crate::raid::RaidUpdate;
    for request in [
        RaidUpdate::Inviting {
            player: "Friend".into(),
        },
        RaidUpdate::Accepting {
            inviter: "Old".into(),
        },
    ] {
        for reset in [
            RaidUpdate::Disbanded,
            RaidUpdate::Removed {
                member: "Example".into(),
            },
        ] {
            let mut world = admitted();
            game(&mut world, WorldEvent::Raid(request.clone()));
            game(&mut world, WorldEvent::Raid(reset));
            let news = game(
                &mut world,
                WorldEvent::Raid(RaidUpdate::Created {
                    leader: "Example".into(),
                }),
            );
            assert!(
                news.notices.is_empty(),
                "old request cannot describe this received roster"
            );
            assert!(world.leads_raid());
        }
    }
}

#[test]
fn entering_a_zone_lists_the_player_in_their_raid_group_and_ranks_everyone() {
    use crate::raid::{RaidMember, RaidUpdate};
    let member = |name: &str, group, level, group_leader| RaidMember {
        name: name.into(),
        group,
        class: 3,
        level,
        group_leader,
    };
    let mut world = admitted();
    assert_eq!(
        game(
            &mut world,
            WorldEvent::Raid(RaidUpdate::Created {
                leader: "Leader".into()
            })
        )
        .notices,
        []
    );
    assert_eq!(world.raid().and_then(Raid::level_average), None);
    // As EQEmu lists the raid at a zone-in: the player's own entry, with
    // their raid group, then everyone else, then the raid's leader.
    for update in [
        RaidUpdate::Listed(member("Example", Some(2), 10, false)),
        RaidUpdate::Listed(member("Leader", Some(0), 20, true)),
        RaidUpdate::Listed(member("Other", Some(2), 12, true)),
        RaidUpdate::Listed(member("Loner", None, 31, false)),
        RaidUpdate::Leader {
            name: "Leader".into(),
        },
    ] {
        assert_eq!(game(&mut world, WorldEvent::Raid(update)).notices, []);
    }
    let raid = world.raid().expect("listed in a raid");
    let names = |members: Vec<&RaidMember>| {
        members
            .into_iter()
            .map(|member| member.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(raid.grouped()), ["Leader", "Example", "Other"]);
    assert_eq!(names(raid.ungrouped().collect()), ["Loner"]);
    assert_eq!(raid.members[0], member("Example", Some(2), 10, false));
    // 73 levels over four members.
    assert_eq!(raid.level_average(), Some(18));
    let ranks: Vec<RaidRank> = raid.members.iter().map(|known| raid.rank(known)).collect();
    assert_eq!(
        ranks,
        [
            RaidRank::Member,
            RaidRank::Leader,
            RaidRank::GroupLeader,
            RaidRank::Member
        ]
    );
    assert!(!world.leads_raid());
}

#[test]
fn a_raid_locked_moved_or_led_again_says_only_what_changed() {
    use crate::raid::{RaidMember, RaidUpdate};
    let raid_news = |world: &mut ClientWorld, update| game(world, WorldEvent::Raid(update)).notices;
    let member = |name: &str, group| RaidMember {
        name: name.into(),
        group,
        class: 1,
        level: 10,
        group_leader: false,
    };
    let locked = |locked, by: &str| RaidUpdate::Locked {
        locked,
        by: by.into(),
    };
    let mut world = admitted();
    for update in [
        RaidUpdate::Created {
            leader: "Leader".into(),
        },
        RaidUpdate::Added(member("Leader", None)),
        RaidUpdate::Added(member("Example", None)),
        RaidUpdate::Leader {
            name: "Leader".into(),
        },
    ] {
        raid_news(&mut world, update);
    }
    // A member joining or entering a zone while the raid is locked is told
    // so under their own name, which says nothing.
    assert_eq!(raid_news(&mut world, locked(true, "Example")), []);
    assert!(world.raid().is_some_and(|raid| raid.locked));
    assert_eq!(
        raid_news(&mut world, locked(false, "Leader")),
        [Notice::Raid(RaidNotice::Locked(false))]
    );
    assert_eq!(raid_news(&mut world, locked(false, "Leader")), []);
    assert_eq!(
        raid_news(&mut world, locked(true, "Leader")),
        [Notice::Raid(RaidNotice::Locked(true))]
    );
    // A move updates the member's place, and the leader named again after
    // it says nothing.
    assert_eq!(
        raid_news(&mut world, RaidUpdate::Moved(member("Leader", Some(0)))),
        []
    );
    assert_eq!(
        raid_news(
            &mut world,
            RaidUpdate::Leader {
                name: "Leader".into()
            }
        ),
        []
    );
    assert_eq!(
        world.raid().map(|raid| raid.members[0].group),
        Some(Some(0))
    );
    // The player moved is listed again, and the raid stays locked.
    raid_news(
        &mut world,
        RaidUpdate::Created {
            leader: "Leader".into(),
        },
    );
    assert!(world.raid().is_some_and(|raid| raid.locked));
    assert_eq!(raid_news(&mut world, locked(true, "Example")), []);
    // A new leader still says so.
    raid_news(
        &mut world,
        RaidUpdate::Leader {
            name: "Leader".into(),
        },
    );
    assert_eq!(
        raid_news(
            &mut world,
            RaidUpdate::Leader {
                name: "Example".into()
            }
        ),
        [Notice::Raid(RaidNotice::Leader(Party::Player))]
    );
    // Leading it, the player hears their own name as they enter a zone while
    // it is locked, which says nothing, and again as the server answers
    // their request, which does.
    assert_eq!(raid_news(&mut world, locked(false, "Example")), []);
    assert_eq!(
        raid_news(&mut world, RaidUpdate::Locking { locked: true }),
        []
    );
    assert_eq!(
        raid_news(&mut world, locked(true, "Example")),
        [Notice::Raid(RaidNotice::Locked(true))]
    );
}

#[test]
fn a_raid_member_moved_but_not_listed_yet_joins_the_list_without_a_word() {
    use crate::raid::{RaidMember, RaidUpdate};
    let raid_news = |world: &mut ClientWorld, update| game(world, WorldEvent::Raid(update)).notices;
    let member = |name: &str, group| RaidMember {
        name: name.into(),
        group,
        class: 1,
        level: 10,
        group_leader: false,
    };
    let mut world = admitted();
    // A member moved that the roster does not hold, which no EQEmu order
    // sends, joins it as the session's roster does.
    raid_news(
        &mut world,
        RaidUpdate::Created {
            leader: "Example".into(),
        },
    );
    raid_news(
        &mut world,
        RaidUpdate::Leader {
            name: "Example".into(),
        },
    );
    assert_eq!(
        raid_news(&mut world, RaidUpdate::Moved(member("Example", Some(1)))),
        []
    );
    assert_eq!(
        world.raid().map(|raid| raid.members.clone()),
        Some(vec![member("Example", Some(1))])
    );
    raid_news(&mut world, RaidUpdate::Added(member("Leader", None)));
    assert_eq!(world.raid().map(|raid| raid.members.len()), Some(2));
}

#[test]
fn a_raid_listed_after_its_leader_says_nothing_and_a_later_member_joins() {
    use crate::raid::{RaidMember, RaidUpdate};
    let raid_news = |world: &mut ClientWorld, update| game(world, WorldEvent::Raid(update)).notices;
    let member = |name: &str| RaidMember {
        name: name.into(),
        group: Some(0),
        class: 1,
        level: 10,
        group_leader: false,
    };
    let mut world = admitted();
    // As EQEmu lists the raid to a member moved in another zone, or to the
    // last of a group whose leader left it: the leader named first.
    for update in [
        RaidUpdate::Created {
            leader: "Leader".into(),
        },
        RaidUpdate::Leader {
            name: "Leader".into(),
        },
        RaidUpdate::Listed(member("Leader")),
        RaidUpdate::Listed(member("Other")),
        RaidUpdate::Listed(member("Example")),
    ] {
        assert_eq!(raid_news(&mut world, update), []);
    }
    assert_eq!(world.raid().map(|raid| raid.members.len()), Some(3));
    assert_eq!(
        raid_news(&mut world, RaidUpdate::Added(member("Late"))),
        [Notice::Raid(RaidNotice::Joined(Party::Named(
            "Late".into()
        )))]
    );
}

fn worlds(selection_id: u64) -> WorldEvent {
    use crate::servers::{ServerChoice, ServerStatus};
    WorldEvent::ServerSelection {
        selection_id,
        servers: vec![ServerChoice {
            name: "Example".into(),
            status: ServerStatus::Up,
            players: Some(7),
            preferred: false,
        }],
    }
}

#[test]
fn the_login_servers_list_lasts_until_the_chosen_world_lists_characters() {
    use crate::servers::ServerRefusal;
    let mut world = ClientWorld::default();
    assert!(game(&mut world, worlds(4)).servers);
    let list = world.servers().unwrap();
    assert_eq!((list.selection_id, list.servers.len()), (4, 1));
    // A refusal for another list changes nothing; one for this list stays
    // with it while the player chooses again.
    let refused = |selection_id| WorldEvent::ServerRefused {
        selection_id,
        refusal: ServerRefusal::Message(326),
    };
    world.ask_server(0);
    assert!(game(&mut world, refused(3)).ignored());
    assert_eq!(world.servers().unwrap().asked, Some(0));
    assert!(game(&mut world, refused(4)).servers);
    let list = world.servers().unwrap();
    assert_eq!(
        (list.asked, &list.refused),
        (None, &Some(ServerRefusal::Message(326)))
    );
    // Asking again clears the old refusal while the login server answers.
    world.ask_server(0);
    assert_eq!(world.servers().unwrap().refused, None);
    let changes = game(
        &mut world,
        WorldEvent::CharacterSelection {
            connection_id: 1,
            deletion: None,
            creation: Some(crate::creation::Rules::Titanium),
            selection_id: 9,
            characters: Vec::new(),
        },
    );
    assert!(changes.characters);
    assert!(world.servers().is_none());
    assert_eq!(
        world.characters().unwrap().creation,
        Some(crate::creation::Rules::Titanium)
    );
}

#[test]
fn a_session_that_ends_forgets_the_list_and_a_new_one_keeps_only_the_players_choices() {
    use crate::Capability;
    let mut world = ClientWorld::default();
    world.choose(vec![Capability::Falling]);
    game(&mut world, worlds(1));
    connection(&mut world, false, true);
    assert!(world.ended());
    assert!(world.servers().is_none());
    game(&mut world, worlds(2));
    game(
        &mut world,
        WorldEvent::Expansions(crate::rules::Expansions(7)),
    );
    assert_eq!(world.expansions(), Some(crate::rules::Expansions(7)));
    world.restart();
    assert_eq!(world.expansions(), None);
    assert!(!world.ended() && world.servers().is_none());
    // What the player turned on still counts once an admission leaves it to
    // them.
    let mut entry = entered(1);
    if let WorldEvent::Entered { choices, .. } = &mut entry {
        *choices = vec![Capability::Falling];
    }
    game(&mut world, entry);
    assert!(world.can(Capability::Falling));
}

#[test]
fn a_cast_under_way_is_read_until_it_lands() {
    let mut world = admitted();
    let now = Instant::now();
    let began = WorldEvent::Spell(SpellUpdate::Began {
        caster_id: 5,
        spell_id: 42,
        duration_ms: 3000,
    });
    world.apply(&WorldUpdate::Game(began), now, &NoSpells);
    assert_eq!(world.casting_of(5), Some(42));
    assert_eq!(world.casting_of(9), None);
    let mut landing = effect(9, 0);
    landing.caster_id = 5;
    world.apply(
        &WorldUpdate::Game(WorldEvent::SpellEffect(landing)),
        now,
        &NoSpells,
    );
    assert_eq!(world.casting_of(5), None);
}

#[test]
fn a_landing_is_the_action_with_the_servers_landing_flag() {
    let mut world = admitted();
    let land = |world: &mut ClientWorld, target_id, spell_id, flag| {
        let mut landing = effect(target_id, flag);
        landing.spell_id = spell_id;
        landing.caster_level = 24;
        world.apply(
            &WorldUpdate::Game(WorldEvent::SpellEffect(landing)),
            Instant::now(),
            &NoSpells,
        )
    };
    // The cast's own completion action is no landing; the flagged one is,
    // on the player and on a spawn in view, with the caster's level.
    land(&mut world, 9, 42, 0);
    assert_eq!(world.landing_on(9), None);
    land(&mut world, 9, 42, 4);
    let first = world.landing_on(9).unwrap();
    assert_eq!(
        (first.spell_id, first.caster_id, first.caster_level),
        (42, 9, 24)
    );
    game(&mut world, swing(5, 5));
    land(&mut world, 5, 42, 4);
    assert_eq!(
        world.landing_on(5).map(|landing| landing.spell_id),
        Some(42)
    );
    // Each landing is a new one.
    land(&mut world, 9, 42, 4);
    assert_ne!(world.landing_on(9).unwrap().count, first.count);
    // Not on a spawn out of view, and gone with the spawn and the zone.
    land(&mut world, 77, 42, 4);
    assert_eq!(world.landing_on(77), None);
    game(&mut world, WorldEvent::Despawn(5));
    assert_eq!(world.landing_on(5), None);
    game(&mut world, entered(2));
    assert_eq!(world.landing_on(9), None);
    // A server type with no landing flag named records none.
    change_rules(&mut world, |rules| rules.spell_landing_flag.value = None);
    land(&mut world, 9, 42, 4);
    assert_eq!(world.landing_on(9), None);
}

#[test]
fn a_spawn_seen_dying_keeps_when_it_fell_and_one_arriving_dead_has_none() {
    use std::time::Duration;
    let mut world = admitted();
    let start = Instant::now();
    let death = |spawn_id| {
        WorldUpdate::Game(WorldEvent::Death(Death {
            spawn_id,
            killer_id: 9,
            corpse_id: spawn_id,
            bind_zone_id: 0,
            corpse_name: None,
        }))
    };
    assert_eq!(world.died_at(5), None);
    world.apply(&death(5), start, &NoSpells);
    assert_eq!(world.died_at(5), Some(start));
    // A repeated death leaves when it fell alone.
    world.apply(&death(5), start + Duration::from_secs(2), &NoSpells);
    assert_eq!(world.died_at(5), Some(start));
    // A corpse arriving in its place, or one arriving anywhere, was not
    // seen dying.
    let mut corpse = spawn(5);
    corpse.kind = SpawnKind::NpcCorpse;
    let mut other = spawn(6);
    other.kind = SpawnKind::PlayerCorpse;
    game(&mut world, WorldEvent::Spawns(vec![corpse, other]));
    assert_eq!((world.died_at(5), world.died_at(6)), (None, None));
    // One leaving forgets it, and the zone forgets them all.
    game(&mut world, WorldEvent::Spawns(vec![spawn(7), spawn(8)]));
    world.apply(&death(7), start, &NoSpells);
    world.apply(&death(8), start, &NoSpells);
    game(&mut world, WorldEvent::Despawn(7));
    assert_eq!((world.died_at(7), world.died_at(8)), (None, Some(start)));
    game(&mut world, entered(2));
    assert_eq!(world.died_at(8), None);
}

#[test]
fn the_zone_keeps_how_spawns_show_their_names_and_where_corpses_lie() {
    use crate::outfit::Features;
    use eq_network_game::appearance::AppearanceChange;
    let mut world = admitted();
    for spawn_id in [5, 9] {
        game(
            &mut world,
            WorldEvent::Appearance {
                spawn_id,
                change: AppearanceChange::Pvp(true),
            },
        );
    }
    game(
        &mut world,
        WorldEvent::Appearance {
            spawn_id: 5,
            change: AppearanceChange::Size(9.0),
        },
    );
    let features = Features {
        face: 3,
        ..Features::default()
    };
    for spawn_id in [Some(5), None] {
        game(
            &mut world,
            WorldEvent::FaceChanged {
                spawn_id,
                features,
                eye_colors: None,
            },
        );
    }
    game(
        &mut world,
        WorldEvent::Renamed {
            spawn_id: Some(5),
            old_name: "Example".into(),
            new_name: "Renamed".into(),
        },
    );
    game(
        &mut world,
        WorldEvent::CorpseMoved {
            spawn_id: 5,
            position: [1.0, 2.0, 3.0],
        },
    );
    let state = &world.spawn(5).unwrap().state;
    assert!(state.appearance.pvp);
    assert!((state.size - 9.0).abs() < f32::EPSILON);
    assert_eq!(state.appearance.features(), features);
    assert_eq!(state.name, "Renamed");
    let position = state.position;
    assert_eq!([position.x, position.y, position.z], [1.0, 2.0, 3.0]);
    assert!(world.player().unwrap().appearance.pvp);
}

#[test]
fn a_changed_helm_flag_waits_for_the_spawns_next_head() {
    use crate::outfit::{Features, TextureSlot, WearChange};
    use eq_network_game::appearance::{AppearanceChange, Illusion};
    let mut world = ClientWorld::default();
    game(&mut world, entered(1));
    let mut hidden = spawn(5);
    hidden.appearance.show_helm = false;
    hidden.appearance.materials[TextureSlot::Head.index()] = 3;
    game(&mut world, WorldEvent::Spawns(vec![hidden]));
    let flag = |world: &mut ClientWorld, show| {
        let change = AppearanceChange::ShowHelm(show);
        game(
            world,
            WorldEvent::Appearance {
                spawn_id: 5,
                change,
            },
        );
        world.spawn(5).unwrap().helm
    };
    let wear = |world: &mut ClientWorld, slot| {
        let change = WearChange {
            spawn_id: 5,
            slot,
            material: 3,
            tint: None,
        };
        game(world, WorldEvent::WearChange(change));
        world.spawn(5).unwrap().helm
    };
    assert!(!world.spawn(5).unwrap().helm);
    // The flag alone builds no head, and neither does other gear.
    assert!(!flag(&mut world, true));
    assert!(!wear(&mut world, TextureSlot::Chest));
    // A head wear change does, though it names the helm already worn.
    assert!(wear(&mut world, TextureSlot::Head));
    assert!(flag(&mut world, false));
    assert!(!wear(&mut world, TextureSlot::Head));
    // So does a new model.
    assert!(!flag(&mut world, true));
    let change = AppearanceChange::Illusion(Illusion {
        race: 2,
        gender: 0,
        texture: None,
        helm_texture: None,
        size: 6.0,
        features: Features::default(),
    });
    game(
        &mut world,
        WorldEvent::Appearance {
            spawn_id: 5,
            change,
        },
    );
    assert!(world.spawn(5).unwrap().helm);
}

#[test]
fn a_face_told_of_later_is_the_spawns_and_leaves_its_hair() {
    use crate::outfit::Features;
    use eq_network_game::appearance::AppearanceChange;
    let mut world = ClientWorld::default();
    game(&mut world, entered(1));
    let mut other = spawn(5);
    other.appearance.set_features(Features {
        face: 1,
        hair_style: 2,
        ..Features::default()
    });
    game(&mut world, WorldEvent::Spawns(vec![other]));
    let before = world.spawn(5).unwrap().state.appearance;
    game(
        &mut world,
        WorldEvent::Appearance {
            spawn_id: 5,
            change: AppearanceChange::Face(4),
        },
    );
    let after = world.spawn(5).unwrap().state.appearance;
    assert_eq!(after.face, 4);
    assert_eq!(crate::outfit::Appearance { face: 1, ..after }, before);
}

#[test]
fn what_other_players_ask_of_the_player_changes_nothing_yet() {
    use eq_network_game::popups::Popup;
    use eq_network_game::socials::{VoiceKind, VoiceMacro};
    let mut world = admitted();
    let spawns = world.spawns().len();
    let events = [
        WorldEvent::Popup(Popup {
            title: "Title".into(),
            text: "Text".into(),
            buttons: 0,
            duration: None,
            popup_id: 1,
            negative_id: 0,
            timeout_id: 0,
        }),
        WorldEvent::VoiceMacro(VoiceMacro {
            from: "Example".into(),
            kind: VoiceKind::Group,
            voice: 1,
            number: 2,
        }),
        WorldEvent::InspectRequest {
            target_id: 7,
            inspector_id: 5,
        },
    ];
    for event in events {
        // Nothing changes; the news only counts in the session's gap file.
        let unshown = crate::gaps::variant_name(&event);
        assert!(unshown.is_some());
        assert_eq!(
            game(&mut world, event),
            Changes {
                unshown,
                ..Changes::default()
            }
        );
    }
    assert_eq!(world.spawns().len(), spawns);
    assert!(world.player().is_some());
}

#[test]
fn duel_news_tells_the_player_of_their_own_duels() {
    use eq_network_game::socials::{DuelRefusal, DuelUpdate};
    let mut world = admitted();
    let duel = |world: &mut ClientWorld, update| game(world, WorldEvent::Duel(update)).notices;
    // With no question to answer, a challenge is told; one the server
    // passes back naming the player is not.
    assert_eq!(
        duel(&mut world, DuelUpdate::Challenge { from: 5 }),
        [Notice::Duel(DuelNotice::Challenged("a rat".into()))]
    );
    assert_eq!(
        duel(&mut world, DuelUpdate::Challenge { from: 9 }),
        Vec::<Notice>::new()
    );
    // The Titanium program has no case for an incoming acceptance (read
    // R49-6); its session tells the duel's start, and the program's own
    // refusal, as DuelNews.
    let titanium = duel(
        &mut world,
        DuelUpdate::Accepted {
            challenger: 9,
            accepter: 5,
        },
    );
    assert_eq!(titanium, Vec::<Notice>::new());
    assert_eq!(
        duel(
            &mut world,
            DuelUpdate::AutoDeclined {
                by: 5,
                reason: None
            }
        ),
        Vec::<Notice>::new()
    );
    // Elsewhere a duel begins with the player in it, either side; others
    // say nothing.
    world.carry_as(crate::GameDialect::EqMac);
    for (challenger, accepter) in [(9, 5), (5, 9)] {
        assert_eq!(
            duel(
                &mut world,
                DuelUpdate::Accepted {
                    challenger,
                    accepter
                }
            ),
            [Notice::Duel(DuelNotice::Begun("a rat".into()))]
        );
    }
    assert_eq!(
        duel(
            &mut world,
            DuelUpdate::Accepted {
                challenger: 5,
                accepter: 44
            }
        ),
        Vec::<Notice>::new()
    );
    // A challenger not in the spawn list is someone.
    assert_eq!(
        duel(
            &mut world,
            DuelUpdate::Refused {
                from: 44,
                reason: DuelRefusal::Considering
            }
        ),
        [Notice::Duel(DuelNotice::Refused {
            from: "Someone".into(),
            reason: DuelRefusal::Considering
        })]
    );
}

#[test]
fn the_titanium_sessions_duel_news_is_told_with_the_names_it_takes() {
    use eq_network_game::socials::{DuelAutoDecline, DuelNews};
    let mut world = admitted();
    let told = |world: &mut ClientWorld, news| game(world, WorldEvent::DuelNews(news)).notices;
    let cases = [
        (
            DuelNews::Challenged { by: 5 },
            DuelNotice::Challenged("a rat".into()),
        ),
        (
            DuelNews::Begun { with: 5 },
            DuelNotice::Begun("a rat".into()),
        ),
        (
            DuelNews::Challenging { target: 5 },
            DuelNotice::Challenging("a rat".into()),
        ),
        (
            DuelNews::Accepting { challenger: 44 },
            DuelNotice::Accepting("Someone".into()),
        ),
        (DuelNews::NoPlayerTarget, DuelNotice::NoPlayerTarget),
        (DuelNews::NotYourself, DuelNotice::NotYourself),
        (
            DuelNews::AlreadyDueling { at_opponent: true },
            DuelNotice::AlreadyDueling { at_opponent: true },
        ),
        (DuelNews::ConsideringAnother, DuelNotice::ConsideringAnother),
        (
            DuelNews::Won { over: 5 },
            DuelNotice::Won {
                own: "Example".into(),
                over: "a rat".into(),
            },
        ),
        (
            DuelNews::Ended { opponent: 5 },
            DuelNotice::Ended("a rat".into()),
        ),
        (
            DuelNews::TurnedDown {
                by: 5,
                reason: Some(DuelAutoDecline::Dueling),
            },
            DuelNotice::TurnedDown {
                by: "a rat".into(),
                reason: Some(DuelAutoDecline::Dueling),
            },
        ),
        (
            DuelNews::Lapsed { target: 5 },
            DuelNotice::Lapsed("a rat".into()),
        ),
        (
            DuelNews::Forfeited { opponent: 5 },
            DuelNotice::Forfeited {
                own: "Example".into(),
                opponent: "a rat".into(),
            },
        ),
    ];
    for (news, notice) in cases {
        assert_eq!(told(&mut world, news), [Notice::Duel(notice)]);
    }
    // Out of the world, nothing is told.
    let mut outside = ClientWorld::default();
    assert!(game(&mut outside, WorldEvent::DuelNews(DuelNews::NotYourself)).ignored());
}

#[test]
fn the_mac_eras_decline_news_says_the_programs_lines() {
    use eq_network_game::socials::DuelNews;
    let mut world = admitted();
    let line = |string_id, arguments: &[&str], said: &str| Notice::ProgramLine {
        string_id,
        arguments: arguments
            .iter()
            .map(|&argument| argument.to_owned())
            .collect(),
        lines: Vec::new(),
        said: said.to_owned(),
    };
    let cases = [
        (
            DuelNews::Declining { challenger: 5 },
            line(0x33be, &["a rat"], "You decline a rat's challenge."),
        ),
        (
            DuelNews::NothingToDecline,
            line(0x33bf, &[], "You have no challenge to decline."),
        ),
        (
            DuelNews::DecliningWhileDueling,
            line(0x33bd, &[], "You can't decline while dueling."),
        ),
    ];
    for (news, notice) in cases {
        assert_eq!(
            game(&mut world, WorldEvent::DuelNews(news)).notices,
            [notice]
        );
    }
}

#[test]
fn an_inspection_of_the_player_says_who_looked_only_for_this_admission() {
    let mut world = admitted();
    let looked = |session_id| {
        WorldEvent::InspectionAnswer(Admitted {
            session_id,
            event: InspectionAnswer::InspectedBy {
                inspector_id: 5,
                name: "Looker".into(),
                string_id: 0x57c,
            },
        })
    };
    assert_eq!(
        game(&mut world, looked(1)).notices,
        [Notice::ProgramLine {
            string_id: 0x57c,
            arguments: vec!["Looker".into()],
            lines: Vec::new(),
            said: "Looker inspects you.".into(),
        }]
    );
    assert!(game(&mut world, looked(2)).ignored());
}

#[test]
fn a_duel_question_follows_its_admission_and_closes_once() {
    use crate::confirmations::{ConsentClosure, ConsentId, ConsentKind};
    use eq_network_game::socials::{DuelQuestion, DuelUpdate};
    let mut world = admitted();
    let id = |session_id, sequence| ConsentId {
        session_id,
        kind: ConsentKind::Duel,
        sequence,
    };
    // Another admission's question is not this one's.
    assert!(
        game(
            &mut world,
            WorldEvent::DuelOffer(DuelQuestion {
                id: id(2, 1),
                challenger: 5
            })
        )
        .ignored()
    );
    assert!(world.duel().is_none());
    game(
        &mut world,
        WorldEvent::DuelOffer(DuelQuestion {
            id: id(1, 1),
            challenger: 5,
        }),
    );
    assert_eq!(world.duel().map(|question| question.challenger), Some(5));
    // Where the session asks, the challenge's own news says nothing more.
    world.capabilities = vec![crate::Capability::Dueling];
    assert_eq!(
        game(
            &mut world,
            WorldEvent::Duel(DuelUpdate::Challenge { from: 5 })
        )
        .notices,
        Vec::<Notice>::new()
    );
    // An older question's closing leaves it; its own closes it.
    game(
        &mut world,
        WorldEvent::ConsentClosed {
            id: id(1, 0),
            closure: ConsentClosure::Interrupted,
        },
    );
    assert!(world.duel().is_some());
    game(
        &mut world,
        WorldEvent::ConsentClosed {
            id: id(1, 1),
            closure: ConsentClosure::Interrupted,
        },
    );
    assert!(world.duel().is_none());
    // A refused answer is told.
    let refused = game(
        &mut world,
        WorldEvent::OfferAnswer(Admitted {
            session_id: 1,
            event: OfferAnswer::DuelRefused {
                offer_id: id(1, 1),
                reason: "gone".into(),
            },
        }),
    );
    assert_eq!(
        refused.notices,
        [Notice::Duel(DuelNotice::AnswerRefused("gone".into()))]
    );
}

#[test]
fn a_yell_stats_and_coins_are_told_as_they_come() {
    use crate::{Coins, stats::StatIncrease};
    use eq_network_game::rewards::Reward;
    let mut world = admitted();
    assert_eq!(
        game(&mut world, WorldEvent::YellForHelp { spawn_id: 5 }).notices,
        [Notice::YellForHelp {
            name: "a rat".into(),
            bearing: Some(crate::world::YellBearing::Ahead)
        }]
    );
    // Someone the player cannot name says nothing.
    assert_eq!(
        game(&mut world, WorldEvent::YellForHelp { spawn_id: 44 }).notices,
        Vec::<Notice>::new()
    );
    // Another spawn's increase is told with a line that names no one; the
    // player's own says nothing (read R49-6f).
    let increase = |spawn_id, amount| {
        WorldEvent::StatsChanged(StatIncrease {
            spawn_id,
            stat: 1,
            amount,
        })
    };
    assert_eq!(
        game(&mut world, increase(5, -2)).notices,
        [Notice::OthersStatChanged { lowered: true }]
    );
    assert_eq!(
        game(&mut world, increase(5, 3)).notices,
        [Notice::OthersStatChanged { lowered: false }]
    );
    let own = game(&mut world, increase(9, 3));
    assert_eq!(own.notices, []);
    assert!(!own.ignored());
    let coins = Coins {
        platinum: 1,
        gold: 0,
        silver: 3,
        copper: 0,
    };
    let reward = |coins| {
        WorldEvent::Reward(Reward {
            giver_id: Some(5),
            coins,
            experience: 0,
            items: vec![],
        })
    };
    // On Titanium each coin is said with the giver's name, and the sound
    // always plays (read R49-6g).
    let given = game(&mut world, reward(coins));
    assert_eq!(
        given.notices,
        [Notice::QuestReward {
            coins,
            giver: "a rat".into()
        }]
    );
    assert_eq!(given.sounds, [crate::effects::Cue::Number(0x8d)]);
    // A reward of items or experience alone has its own server lines.
    let nothing = game(&mut world, reward(Coins::default()));
    assert_eq!(nothing.notices, Vec::<Notice>::new());
    assert_eq!(nothing.sounds, [crate::effects::Cue::Number(0x8d)]);
    // So does EQEmu's fixed sound record, a reward of nothing to the program.
    assert_eq!(
        game(&mut world, WorldEvent::Ding).sounds,
        [crate::effects::Cue::Number(0x8d)]
    );
    // Elsewhere the coins alone are told, with no sound, and a yell has no
    // bearing.
    world.carry_as(crate::GameDialect::EqMac);
    let mac = game(&mut world, reward(coins));
    assert_eq!(mac.notices, [Notice::Reward(coins)]);
    assert_eq!(mac.sounds, []);
    assert_eq!(game(&mut world, WorldEvent::Ding).sounds, []);
    assert_eq!(
        game(&mut world, WorldEvent::YellForHelp { spawn_id: 5 }).notices,
        [Notice::YellForHelp {
            name: "a rat".into(),
            bearing: None
        }]
    );
}

#[test]
fn a_yellers_band_is_the_angle_from_the_players_heading_folded() {
    use crate::world::YellBearing;
    let at = |x, y, heading| WorldPosition {
        x,
        y,
        z: 0.0,
        heading,
    };
    // Facing heading 0, which steps along +Y.
    let own = at(0.0, 0.0, 0.0);
    let cases = [
        (at(0.0, 10.0, 0.0), YellBearing::Ahead),
        (at(10.0, 10.0, 0.0), YellBearing::AheadAside),
        (at(-10.0, 10.0, 0.0), YellBearing::AheadAside),
        (at(10.0, 0.0, 0.0), YellBearing::Aside),
        (at(-10.0, 0.0, 0.0), YellBearing::Aside),
        (at(10.0, -10.0, 0.0), YellBearing::BehindAside),
        (at(0.0, -10.0, 0.0), YellBearing::Behind),
    ];
    for (yeller, band) in cases {
        assert_eq!(YellBearing::between(own, yeller), band, "{yeller:?}");
    }
    // Turned to face the yeller, they are ahead, wherever they stand.
    assert_eq!(
        YellBearing::between(at(0.0, 0.0, 256.0), at(0.0, -10.0, 0.0)),
        YellBearing::Ahead
    );
    assert_eq!(
        YellBearing::between(at(0.0, 0.0, 128.0), at(10.0, 0.0, 0.0)),
        YellBearing::Ahead
    );
    assert_eq!(YellBearing::Ahead.string_id(), 0x326b);
    assert_eq!(YellBearing::Behind.string_id(), 0x326c);
}

#[test]
fn a_level_lost_is_said_and_one_gained_plays_its_sound_on_titanium() {
    let mut world = admitted();
    let level = |world: &mut ClientWorld, current| {
        game(
            world,
            WorldEvent::Level {
                current,
                previous: 0,
                experience: 0,
            },
        )
    };
    let gained = level(&mut world, 5);
    assert_eq!(gained.notices, []);
    assert_eq!(gained.sounds, [crate::effects::Cue::Number(0x8b)]);
    assert_eq!(
        level(&mut world, 4).notices,
        [Notice::LevelLost { lost: 1, level: 4 }]
    );
    assert_eq!(
        level(&mut world, 1).notices,
        [Notice::LevelLost { lost: 3, level: 1 }]
    );
    let same = level(&mut world, 1);
    assert_eq!((same.notices, same.sounds), (vec![], vec![]));
    world.carry_as(crate::GameDialect::EqMac);
    let mac = level(&mut world, 2);
    assert_eq!((mac.notices, mac.sounds), (vec![], vec![]));
}

#[test]
fn dialogs_follow_the_current_receipt_and_disappear_on_disconnect() {
    use crate::popups::{Popup, PopupOffer};
    let mut world = admitted();
    let admission = world.session_id().unwrap();
    let now = Instant::now();
    let offer = |session_id, serial| {
        WorldEvent::PopupOpened(PopupOffer {
            session_id,
            serial,
            expires_at: Some(now + std::time::Duration::from_secs(5)),
            popup: Popup {
                title: "Synthetic".into(),
                text: "Test".into(),
                buttons: 1,
                duration: None,
                popup_id: 10,
                negative_id: 0,
                timeout_id: 0,
            },
        })
    };
    assert!(game(&mut world, offer(admission + 1, 10)).ignored());
    assert!(world.popup(now).is_none());
    game(&mut world, offer(admission, 1));
    game(&mut world, offer(admission, 2));
    game(
        &mut world,
        WorldEvent::PopupAnswer(Admitted {
            session_id: admission,
            event: PopupAnswer::Closed { serial: 1 },
        }),
    );
    assert_eq!(world.popup(now).unwrap().serial, 2);
    assert!(game(&mut world, offer(admission, 1)).ignored());
    let deadline = now + std::time::Duration::from_secs(5);
    assert_eq!(
        world
            .popup(
                deadline
                    .checked_sub(std::time::Duration::from_nanos(1))
                    .unwrap()
            )
            .unwrap()
            .serial,
        2
    );
    assert_eq!(world.popup(deadline).unwrap().serial, 2);
    assert!(
        world
            .popup(deadline + std::time::Duration::from_nanos(1))
            .is_none()
    );
    connection(&mut world, false, true);
    assert!(world.popup(now).is_none());
}

#[test]
fn inspecting_player_equipment_leaves_inventory_untouched() {
    use crate::inspection::{Equipment, Inspection, PlayerInspection};
    let mut world = admitted();
    let session_id = world.session_id().unwrap();
    let own = world.player().unwrap().spawn_id;
    let mut other = spawn(27);
    other.kind = SpawnKind::Player;
    other.name = "Other".into();
    game(&mut world, WorldEvent::Spawns(vec![other.clone()]));
    let before = world.inventory().revision();
    let view = PlayerInspection {
        session_id,
        name: "Other".into(),
        report: Inspection {
            recipient_id: own,
            player_id: 27,
            equipment: vec![Equipment {
                name: "Synthetic".into(),
                icon: Some(510),
            }],
            text: "Only display data".into(),
        },
    };
    game(&mut world, WorldEvent::PlayerInspection(view.clone()));
    assert_eq!(world.player_inspection(), Some(&view));
    assert_eq!(world.inventory().revision(), before);
    game(&mut world, WorldEvent::Spawns(vec![other]));
    assert!(world.player_inspection().is_none());
    world.restart();
    assert!(game(&mut world, WorldEvent::PlayerInspection(view)).ignored());
    assert!(world.player_inspection().is_none());
}

#[test]
fn marquees_only_project_from_the_admitted_stream() {
    use std::time::Duration;
    let banner = crate::Marquee {
        message_type: 15,
        priority: 510,
        fade_in: Duration::from_millis(100),
        fade_out: Duration::from_millis(500),
        duration: Duration::from_secs(3),
        text: "Synthetic banner".into(),
    };
    let event = WorldEvent::Marquee(banner.clone());
    assert!(game(&mut ClientWorld::default(), event.clone()).ignored());
    let mut world = admitted();
    let changes = game(&mut world, event.clone());
    assert_eq!(changes.marquee, Some(banner));
    assert_eq!(changes.notices, []);
    connection(&mut world, false, false);
    assert!(game(&mut world, event).ignored());
}

#[test]
fn a_spawn_that_dies_moving_lies_where_it_was_carried_and_moves_no_more() {
    let mut world = admitted();
    let reported = Instant::now();
    let at = |world: &mut ClientWorld, event, now| {
        world.apply(&WorldUpdate::Game(event), now, &NoSpells);
    };
    at(
        &mut world,
        WorldEvent::Position {
            spawn_id: 5,
            position: WorldPosition {
                heading: 128.0,
                ..WorldPosition::default()
            },
            velocity: [4.0, 0.0, 0.0],
            forward: 0.5,
            turn: 0.0,
        },
        reported,
    );
    // Drawn late, it is carried from when its report came, as the
    // generation's program carries it.
    let dialect = world.generation();
    let walker = world.spawn(5).unwrap();
    let carried = walker.carried(dialect, reported + std::time::Duration::from_secs(1));
    let expected = |seconds| {
        crate::entities::carried(
            dialect,
            &walker.state,
            std::time::Duration::from_secs(seconds),
        )
        .x
    };
    assert!(carried.x > 5.0 && (carried.x - expected(1)).abs() < 0.001);
    let at_death = expected(2);
    let died = reported + std::time::Duration::from_secs(2);
    at(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 5,
            killer_id: 9,
            corpse_id: 5,
            bind_zone_id: 0,
            corpse_name: None,
        }),
        died,
    );
    let corpse = world.spawn(5).unwrap();
    assert_eq!(corpse.state.kind, SpawnKind::NpcCorpse);
    assert!((corpse.state.position.x - at_death).abs() < 0.001);
    assert_eq!(
        (corpse.state.velocity, corpse.state.forward),
        ([0.0; 3], 0.0)
    );
    let later = corpse.carried(dialect, died + std::time::Duration::from_secs(10));
    assert!((later.x - at_death).abs() < 0.001);
    // A position for the corpse places it, and still it does not move on.
    let dragged = WorldPosition {
        x: 20.0,
        ..WorldPosition::default()
    };
    at(
        &mut world,
        WorldEvent::Position {
            spawn_id: 5,
            position: dragged,
            velocity: [4.0, 0.0, 0.0],
            forward: 0.5,
            turn: 0.0,
        },
        died,
    );
    let corpse = world.spawn(5).unwrap();
    assert_eq!(
        corpse.carried(dialect, died + std::time::Duration::from_secs(3)),
        dragged
    );
    // One arriving as a corpse is as still.
    let mut arriving = spawn(6);
    arriving.kind = SpawnKind::NpcCorpse;
    arriving.velocity = [4.0, 0.0, 0.0];
    arriving.forward = 0.5;
    game(&mut world, WorldEvent::Spawns(vec![arriving]));
    let still = &world.spawn(6).unwrap().state;
    assert_eq!((still.velocity, still.forward), ([0.0; 3], 0.0));
}

/// A guild member of level 5 with nothing else set.
fn guild_member(name: &str) -> eq_network_game::guild::GuildMember {
    eq_network_game::guild::GuildMember {
        name: name.into(),
        level: 5,
        class: 1,
        rank: eq_network_game::listing::GuildRank::Member,
        banker: false,
        alt: false,
        last_on: 0,
        tribute: eq_network_game::guild::GuildTribute {
            on: false,
            total: 0,
            last: 0,
        },
        note: String::new(),
        zone_id: None,
    }
}

#[test]
fn guild_news_keeps_the_roster() {
    use eq_network_game::guild::GuildUpdate;
    use eq_network_game::listing::GuildRank;
    let mut world = admitted();
    let spawns = world.spawns().len();
    assert_eq!(world.guild_members(), None);
    let quiet = [
        GuildUpdate::Members(vec![guild_member("Example")]),
        GuildUpdate::MemberLocation {
            guild_id: 1,
            name: "Example".into(),
            zone_id: Some(29),
            last_on: 7,
        },
        GuildUpdate::MemberAdded {
            guild_id: 1,
            name: "Second".into(),
            level: 10,
            class: 1,
            rank: GuildRank::Member,
            zone_id: None,
            last_on: 0,
        },
        GuildUpdate::MemberLevel {
            guild_id: 1,
            name: "Example".into(),
            level: 11,
        },
        GuildUpdate::MemberNote {
            guild_id: 1,
            name: "Example".into(),
            note: "Note".into(),
        },
        GuildUpdate::MemberRank {
            guild_id: Some(1),
            name: "Example".into(),
            rank: GuildRank::Officer,
            banker: true,
            alt: true,
        },
        GuildUpdate::MemberRenamed {
            guild_id: 1,
            old_name: "Second".into(),
            new_name: "Renamed".into(),
        },
        GuildUpdate::Renamed {
            guild_id: 1,
            name: "Guild".into(),
        },
    ];
    for event in quiet {
        assert_eq!(
            game(&mut world, WorldEvent::Guild(event)),
            Changes::default()
        );
    }
    let members = world.guild_members().unwrap();
    assert_eq!(members.len(), 2);
    let example = &members[0];
    assert_eq!(
        (
            example.zone_id,
            example.last_on,
            example.level,
            example.note.as_str()
        ),
        (Some(29), 7, 11, "Note")
    );
    assert_eq!(
        (example.rank, example.banker, example.alt),
        (GuildRank::Officer, true, true)
    );
    assert_eq!(members[1].name, "Renamed");
    game(
        &mut world,
        WorldEvent::Guild(GuildUpdate::MemberRemoved {
            guild_id: 1,
            name: "Renamed".into(),
        }),
    );
    assert_eq!(world.guild_members().map(<[_]>::len), Some(1));
    game(
        &mut world,
        WorldEvent::Guild(GuildUpdate::Disbanded { guild_id: 1 }),
    );
    assert_eq!(world.guild_members(), None);
    assert_eq!(world.spawns().len(), spawns);
    assert!(world.player().is_some());
}

#[test]
fn guild_invitations_queue_and_auto_split_follows_the_session() {
    use eq_network_game::guild::GuildUpdate;
    use eq_network_game::listing::GuildRank;
    let mut world = admitted();
    for inviter in ["Example", "Second"] {
        game(
            &mut world,
            WorldEvent::Guild(GuildUpdate::Invite {
                inviter: inviter.into(),
                guild_id: 1,
                rank: GuildRank::Member,
            }),
        );
    }
    let taken = |world: &mut ClientWorld| world.take_guild_invitation().map(|it| it.inviter);
    assert_eq!(taken(&mut world).as_deref(), Some("Example"));
    assert_eq!(taken(&mut world).as_deref(), Some("Second"));
    assert_eq!(taken(&mut world), None);
    // Automatic splitting: the profile's, then the player's change of it.
    game(&mut world, WorldEvent::AutoSplit(false));
    assert_eq!(world.auto_split(), Some(false));
    let set = game(
        &mut world,
        WorldEvent::CoinAnswer(Admitted {
            session_id: 1,
            event: CoinAnswer::AutoSplitSet { on: true },
        }),
    );
    assert_eq!(
        (world.auto_split(), set.notices),
        (Some(true), vec![Notice::AutoSplit(true)])
    );
}

#[test]
fn titles_and_suffixes_change_the_spawn_and_the_players_own() {
    use eq_network_game::names::TitleChange;
    let mut world = admitted();
    for (spawn_id, change) in [
        (5, TitleChange::Title("Baron".into())),
        (5, TitleChange::Suffix("the Bold".into())),
        (5, TitleChange::Unspecified),
        (9, TitleChange::Title("Lady".into())),
        (12, TitleChange::Title("Nobody".into())),
    ] {
        game(&mut world, WorldEvent::TitleChanged { spawn_id, change });
    }
    let parts = &world.spawn(5).unwrap().state.name_parts;
    assert_eq!(
        (parts.title.as_str(), parts.suffix.as_str()),
        ("Baron", "the Bold")
    );
    assert_eq!(world.player().unwrap().name_parts.title, "Lady");
}

#[test]
fn new_titles_and_unshown_game_master_events_are_still_counted() {
    use eq_network_game::gm::GmNotice;
    let mut world = admitted();
    let spawns = world.spawns().len();
    let events = [
        WorldEvent::NewTitles,
        WorldEvent::Gm(GmNotice::BecameNpc { max_level: 50 }),
        WorldEvent::Gm(GmNotice::Petition(None)),
    ];
    for event in events {
        // Nothing changes; the news only counts in the session's gap file.
        let unshown = crate::gaps::variant_name(&event);
        assert!(unshown.is_some());
        assert_eq!(
            game(&mut world, event),
            Changes {
                unshown,
                ..Changes::default()
            }
        );
    }
    assert_eq!(world.spawns().len(), spawns);
    assert!(world.player().is_some());
}

#[test]
fn list_revisions_track_their_own_inputs_and_survive_restart() {
    use crate::training::{TrainingOffer, TrainingUpdate};
    let mut world = admitted();
    world.player.as_mut().unwrap().skills = Some(vec![0; 100]);
    let revisions = |world: &ClientWorld| {
        (
            world.skills_revision(),
            world.training_revision(),
            world.merchant_revision(),
        )
    };
    let before = revisions(&world);
    game(&mut world, WorldEvent::Coins(Coins::default()));
    game(&mut world, WorldEvent::PracticePoints(3));
    world.select_target(Some(42));
    world.tick(Instant::now(), &NoSpells);
    assert_eq!(revisions(&world), before);

    game(
        &mut world,
        WorldEvent::Skill {
            skill_id: 30,
            value: 1,
        },
    );
    let after_skill = revisions(&world);
    assert!(after_skill.0 > before.0);
    assert_eq!((after_skill.1, after_skill.2), (before.1, before.2));
    game(
        &mut world,
        WorldEvent::Skill {
            skill_id: 30,
            value: 1,
        },
    );
    assert_eq!(revisions(&world), after_skill);

    let offer = WorldEvent::Training(TrainingUpdate::Offered(TrainingOffer {
        trainer: 42,
        caps: vec![200; 100],
        language_caps: Vec::new(),
        price_scale: None,
    }));
    game(&mut world, offer.clone());
    let after_offer = revisions(&world);
    assert!(after_offer.1 > after_skill.1);
    assert_eq!(
        (after_offer.0, after_offer.2),
        (after_skill.0, after_skill.2)
    );
    game(&mut world, offer);
    assert_eq!(revisions(&world), after_offer);
    game(&mut world, WorldEvent::Training(TrainingUpdate::Ended));
    assert!(world.training_revision() > after_offer.1);

    let before_restart = revisions(&world);
    world.restart();
    let restarted = revisions(&world);
    assert!(
        restarted.0 > before_restart.0
            && restarted.1 > before_restart.1
            && restarted.2 > before_restart.2
    );
    game(&mut world, entered(2));
    assert!(world.skills_revision() > restarted.0);
}

#[test]
fn skills_list_revision_follows_language_and_level_events_without_unrelated_resets() {
    let mut world = admitted();
    world.player.as_mut().unwrap().languages = Some(vec![0; 32]);
    let unrelated = (world.training_revision(), world.merchant_revision());
    let before = world.skills_revision();
    let changes = game(
        &mut world,
        WorldEvent::Skill {
            skill_id: 100,
            value: 50,
        },
    );
    assert_eq!(world.player().unwrap().languages.as_ref().unwrap()[0], 50);
    assert!(world.skills_revision() > before);
    assert_eq!(changes.notices, Vec::new());
    let language = world.skills_revision();
    for (skill_id, value) in [(100, 50), (100, 256), (132, 20)] {
        game(&mut world, WorldEvent::Skill { skill_id, value });
        assert_eq!(world.skills_revision(), language);
    }
    let current = world.player().unwrap().level.saturating_add(1);
    game(
        &mut world,
        WorldEvent::Level {
            current,
            previous: current - 1,
            experience: 1,
        },
    );
    assert!(world.skills_revision() > language);
    let level = world.skills_revision();
    game(
        &mut world,
        WorldEvent::Level {
            current,
            previous: current,
            experience: 2,
        },
    );
    assert_eq!(world.skills_revision(), level);
    assert_eq!(
        (world.training_revision(), world.merchant_revision()),
        unrelated
    );
    connection(&mut world, false, false);
    let disconnected = world.skills_revision();
    game(
        &mut world,
        WorldEvent::Skill {
            skill_id: 101,
            value: 50,
        },
    );
    game(
        &mut world,
        WorldEvent::Level {
            current: current + 1,
            previous: current,
            experience: 3,
        },
    );
    assert_eq!(world.skills_revision(), disconnected);
}

#[test]
fn merchant_revisions_include_stock_removal_and_local_closure() {
    use crate::merchant::{MerchantItem, MerchantUpdate};
    let mut world = admitted();
    let before = world.merchant_revision();
    game(&mut world, shop_opened(8));
    let opened = world.merchant_revision();
    assert!(opened > before);
    game(
        &mut world,
        WorldEvent::Merchant(MerchantUpdate::Item(Box::new(MerchantItem {
            slot: 3,
            price: 10,
            quantity: 0,
            item: chest(),
        }))),
    );
    let stocked = world.merchant_revision();
    assert!(stocked > opened);
    game(&mut world, WorldEvent::Coins(Coins::default()));
    assert_eq!(world.merchant_revision(), stocked);
    game(
        &mut world,
        WorldEvent::Merchant(MerchantUpdate::Removed { slot: 3 }),
    );
    let removed = world.merchant_revision();
    assert!(removed > stocked);
    world.close_shop();
    let closed = world.merchant_revision();
    assert!(closed > removed);
    world.close_shop();
    assert_eq!(world.merchant_revision(), closed);
    game(&mut world, WorldEvent::Camp(CampStatus::Camped));
    assert!(world.merchant_revision() > closed);
}

#[test]
fn movement_weight_requires_cursor_receipt_but_never_a_bank_balance() {
    let mut world = admitted();
    game(&mut world, inventory(vec![]));
    game(&mut world, WorldEvent::Coins(Coins::default()));
    assert_eq!(
        world.movement_weight(),
        Err(crate::SpeedInputUnavailable::Coins)
    );
    // Until then a landing takes this client's own reading.
    assert!((world.fall_weight().unwrap() - world.carried_weight()).abs() < f32::EPSILON);
    game(
        &mut world,
        WorldEvent::CoinsElsewhere {
            cursor: coins(0, 0, 0, 8),
            bank: coins(1000, 1000, 1000, 1000),
            given: Coins::default(),
            offered: Coins::default(),
        },
    );
    assert_eq!(world.movement_weight(), Ok(2));
    // A landing takes the programs' sum once it is established.
    assert!(
        (world.fall_weight().unwrap() - 0.2).abs() < 0.001,
        "{:?}",
        world.fall_weight().unwrap()
    );
    // Losing only the irrelevant bank balance must not withdraw a known cursor.
    world.wallet.bank = None;
    assert_eq!(world.movement_weight(), Ok(2));
    game(&mut world, entered(2));
    game(&mut world, inventory(vec![]));
    game(&mut world, WorldEvent::Coins(Coins::default()));
    assert_eq!(
        world.movement_weight(),
        Err(crate::SpeedInputUnavailable::Coins)
    );
}

#[test]
fn an_augmented_item_makes_the_load_and_worn_stats_unknown_as_a_bad_container_does() {
    // eq-network 6.570: augments are read but not summed, so the session's
    // weight is `WeightUnavailable::Augments`, read here exactly as an
    // unreadable container's (6.572), never as a lighter load.
    use crate::inventory::InventorySlot;
    let known = |items: Vec<crate::inventory::InventoryItem>| {
        let mut world = admitted();
        game(&mut world, inventory(items));
        game(&mut world, WorldEvent::Coins(Coins::default()));
        game(
            &mut world,
            WorldEvent::CoinsElsewhere {
                cursor: Coins::default(),
                bank: Coins::default(),
                given: Coins::default(),
                offered: Coins::default(),
            },
        );
        world
    };
    assert!(known(vec![chest()]).movement_weight().is_ok());
    let mut bad_bag = chest();
    bad_bag.slot = InventorySlot(22);
    bad_bag.bag_slots = 4;
    bad_bag.rules.bag_weight_reduction = 101;
    let container = known(vec![bad_bag]).movement_weight();
    assert_eq!(container, Err(crate::SpeedInputUnavailable::Inventory));
    for slot in [17, 22] {
        let mut augmented = chest();
        augmented.slot = InventorySlot(slot);
        augmented.augments[0] = Some(77);
        let world = known(vec![augmented]);
        assert_eq!(world.movement_weight(), container, "{slot}");
        assert_eq!(
            world.worker_inventory().equipment_stats_uncertain(),
            slot == 17,
            "{slot}"
        );
    }
}

#[test]
fn carried_weight_counts_what_the_player_wears_carries_and_holds_and_their_coins() {
    use crate::inventory::InventorySlot;
    let mut world = admitted();
    assert!(world.carried_weight().abs() < f32::EPSILON);
    let at = |slot, weight_tenths, stack_count| {
        let mut item = chest();
        item.slot = InventorySlot(slot);
        item.details.weight_tenths = weight_tenths;
        item.stack_count = stack_count;
        item
    };
    game(
        &mut world,
        inventory(vec![
            // Worn, 1.0.
            chest(),
            // In a pack slot, a stack of five at 0.5.
            at(23, 5, Some(5)),
            // In a carried bag, 2.0, in full.
            at(260, 20, None),
            // On the cursor, 0.3.
            at(30, 3, None),
            // In the bank: not carried.
            at(2000, 500, None),
        ]),
    );
    // 40 coins weigh 1.
    game(&mut world, WorldEvent::Coins(coins(10, 10, 10, 10)));
    assert!(
        (world.carried_weight() - 6.8).abs() < 0.001,
        "{}",
        world.carried_weight()
    );
}

#[test]
fn the_worlds_pvp_ruleset_stays_through_zones_and_characters() {
    let mut world = ClientWorld::default();
    assert_eq!(world.pvp_rule(), 0);
    game(
        &mut world,
        WorldEvent::Rules(eq_network_game::rules::WorldRules {
            pvp: 4,
            ..Default::default()
        }),
    );
    assert_eq!(world.pvp_rule(), 4);
    game(&mut world, entered(1));
    assert_eq!(world.pvp_rule(), 4);
}

fn titanium_language_rules(raw: u32) -> WorldEvent {
    let mut body = [0_u8; 264];
    body[..4].copy_from_slice(&raw.to_le_bytes());
    // The nearby PvP/no-drop flags must not choose the language name.
    body[4] = u8::from(raw == 0);
    body[8] = u8::from(raw == 0);
    WorldEvent::Rules(crate::rules::titanium_rules(&body).unwrap())
}

#[test]
fn skills_language_selector_keeps_received_zero_raw_changes_and_absence_distinct() {
    use crate::rules::{LanguageZeroSelector, WorldRules};
    let mut world = ClientWorld::default();
    assert_eq!(world.language_zero_selector(), None);
    let unrelated = (world.training_revision(), world.merchant_revision());
    for raw in [0_u32, 1, 0x100, 0x8000_0000, u32::MAX, 0] {
        let before = world.skills_revision();
        game(&mut world, titanium_language_rules(raw));
        assert_eq!(
            world.language_zero_selector(),
            Some(LanguageZeroSelector(raw))
        );
        assert_ne!(world.skills_revision(), before);
        assert_eq!(world.pvp_rule(), u32::from(raw == 0));
        assert_eq!(
            (world.training_revision(), world.merchant_revision()),
            unrelated
        );

        let received = world.skills_revision();
        game(&mut world, titanium_language_rules(raw));
        assert_eq!(world.skills_revision(), received);
        // An unrelated rules copy has no selector and cannot erase a
        // received fact or silently substitute its PvP value.
        game(
            &mut world,
            WorldEvent::Rules(WorldRules {
                pvp: 4,
                ..WorldRules::default()
            }),
        );
        assert_eq!(
            world.language_zero_selector(),
            Some(LanguageZeroSelector(raw))
        );
        assert_eq!(world.skills_revision(), received);
    }
}

#[test]
fn skills_language_selector_follows_the_world_rules_lifetime() {
    use crate::rules::LanguageZeroSelector;
    let mut world = ClientWorld::default();
    world.carry_as(crate::GameDialect::Titanium);
    game(&mut world, titanium_language_rules(0x8000_0000));
    let received = Some(LanguageZeroSelector(0x8000_0000));
    game(&mut world, entered(1));
    assert_eq!(world.language_zero_selector(), received);
    connection(&mut world, false, false);
    assert_eq!(world.language_zero_selector(), received);
    game(&mut world, entered(2));
    assert_eq!(world.language_zero_selector(), received);
    game(&mut world, WorldEvent::Camp(CampStatus::Camped));
    assert_eq!(world.language_zero_selector(), received);
    game(&mut world, entered(3));
    assert_eq!(world.language_zero_selector(), received);

    let before_restart = world.skills_revision();
    world.restart();
    assert_eq!(world.language_zero_selector(), None);
    assert_ne!(world.skills_revision(), before_restart);
    game(&mut world, entered(4));
    assert_eq!(world.language_zero_selector(), None);
    // Neither an EQMac world copy nor its zone copy supplies the missing
    // mapping, even when their first words are nonzero.
    for length in [24, 244] {
        let mut body = vec![0; length];
        body[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        game(
            &mut world,
            WorldEvent::Rules(crate::rules::eqmac_rules(&body).unwrap()),
        );
        assert_eq!(world.language_zero_selector(), None);
    }
    game(&mut world, titanium_language_rules(0));
    assert_eq!(
        world.language_zero_selector(),
        Some(LanguageZeroSelector(0))
    );
}

#[test]
fn character_lists_reject_older_scopes_and_accept_a_new_connection_with_reused_list_id() {
    fn offered(connection_id: u64, selection_id: u64) -> WorldEvent {
        WorldEvent::CharacterSelection {
            connection_id,
            selection_id,
            characters: Vec::new(),
            creation: None,
            deletion: Some(crate::deletion::Rules::Titanium),
        }
    }
    let mut world = ClientWorld::default();
    game(&mut world, offered(7, 1));
    game(&mut world, offered(7, 2));
    assert!(game(&mut world, offered(7, 1)).ignored());
    assert!(game(&mut world, offered(7, 2)).ignored());
    assert!(game(&mut world, offered(6, 9)).ignored());
    assert!(!game(&mut world, offered(8, 1)).ignored());
    assert_eq!(
        world.characters().unwrap().scope(),
        crate::deletion::Scope {
            connection_id: 8,
            selection_id: 1
        }
    );
}

#[test]
fn a_deletion_update_is_a_typed_reply_without_optimistically_removing_a_character() {
    let mut world = ClientWorld::default();
    let character = crate::CharacterChoice {
        slot: 0,
        name: "Disposable".into(),
        level: None,
        zone_id: None,
        look: None,
    };
    game(
        &mut world,
        WorldEvent::CharacterSelection {
            connection_id: 7,
            selection_id: 1,
            characters: vec![character.clone()],
            creation: None,
            deletion: Some(crate::deletion::Rules::Titanium),
        },
    );
    let request = crate::deletion::Request::new(
        world.characters().unwrap().scope(),
        1,
        "Disposable",
        "Disposable",
    )
    .unwrap();
    let update = crate::deletion::Update {
        request,
        progress: crate::deletion::Progress::ObservedAbsent {
            scope: crate::deletion::Scope {
                connection_id: 7,
                selection_id: 2,
            },
        },
    };
    let changes = game(&mut world, WorldEvent::CharacterDeletion(update.clone()));
    assert_eq!(changes.replies, [Reply::CharacterDeletion(update)]);
    assert!(!changes.characters);
    assert_eq!(world.characters().unwrap().characters, vec![character]);
}

#[test]
fn group_consent_retains_owned_identity_and_waits_for_authoritative_membership() {
    use crate::group::{GroupUpdate, InvitationId, InvitationKind};
    let mut world = admitted();
    let offer = |inviter: &str, id| GroupUpdate::Invited {
        inviter: inviter.into(),
        player: "Example".into(),
        kind: InvitationKind::Existing,
        id,
    };
    // Raw codec offers cannot become consent before session ownership.
    game(&mut world, WorldEvent::Group(offer("Leader", None)));
    assert_eq!(world.group_invitation(), None);
    game(
        &mut world,
        WorldEvent::Group(offer("Leader", InvitationId::new(1))),
    );
    for inviter in ["Leader", "Other"] {
        game(
            &mut world,
            WorldEvent::Group(offer(inviter, InvitationId::new(2))),
        );
        assert_eq!(world.group_invitation(), Some("Leader"));
        assert_eq!(world.group_invitation_id(), InvitationId::new(1));
    }
    game(
        &mut world,
        WorldEvent::Group(GroupUpdate::Declining {
            inviter: "Leader".into(),
        }),
    );
    game(
        &mut world,
        WorldEvent::Group(offer("Leader", InvitationId::new(3))),
    );
    assert_eq!(world.group_invitation_id(), InvitationId::new(3));
    game(
        &mut world,
        WorldEvent::Group(GroupUpdate::Following {
            inviter: "Leader".into(),
        }),
    );
    assert!(world.group().is_none(), "submission is not membership");
    assert_eq!(world.group_invitation(), None);
    game(
        &mut world,
        WorldEvent::Group(offer("Other", InvitationId::new(4))),
    );
    assert_eq!(
        world.group_invitation(),
        None,
        "an unanswered join cannot replace consent"
    );
    let changed = game(
        &mut world,
        WorldEvent::Group(GroupUpdate::Members {
            leader: "Leader".into(),
            members: vec!["Leader".into(), "Example".into(), "leader".into()],
        }),
    );
    assert_eq!(
        changed.notices,
        [Notice::Group(GroupNotice::Joined(Party::Player))]
    );
    assert_eq!(world.group().unwrap().members, ["Leader"]);
    game(
        &mut world,
        WorldEvent::Group(GroupUpdate::Left {
            member: "Leader".into(),
        }),
    );
    assert_eq!(
        world.group().unwrap().leader,
        None,
        "departed leadership is unknown until reported"
    );
    game(&mut world, WorldEvent::Group(GroupUpdate::Disbanded));
    game(
        &mut world,
        WorldEvent::Group(offer("Leader", InvitationId::new(5))),
    );
    game(&mut world, entered(2));
    assert_eq!(world.group_invitation_id(), None);
    assert!(world.group().is_none());
}

#[test]
fn initial_group_leadership_keeps_members_received_before_formation() {
    use crate::group::GroupUpdate;
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::Group(GroupUpdate::Joined {
            member: "Friend".into(),
        }),
    );
    game(
        &mut world,
        WorldEvent::Group(GroupUpdate::Formed {
            leader: "Other".into(),
        }),
    );
    assert_eq!(world.group().unwrap().members, ["Friend"]);
    assert_eq!(world.group().unwrap().leader.as_deref(), Some("Other"));
    assert!(!world.leads_group());
}

#[test]
fn a_jump_takes_its_cost_off_the_shown_endurance_until_the_next_report() {
    let mut unreported = ClientWorld::default();
    unreported.spend_endurance(20);
    assert_eq!(unreported.vitals().endurance, None, "nothing to take from");
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::Resources {
            mana: 0,
            endurance: 30,
        },
    );
    world.spend_endurance(20);
    assert_eq!(world.vitals().endurance, Some(10));
    world.spend_endurance(20);
    assert_eq!(world.vitals().endurance, Some(0));
    game(
        &mut world,
        WorldEvent::Resources {
            mana: 0,
            endurance: 25,
        },
    );
    assert_eq!(world.vitals().endurance, Some(25));
}

#[test]
fn a_kneel_echo_keeps_only_an_uninterrupted_local_bandage() {
    let mut world = admitted();
    let spawn_id = world.player().unwrap().spawn_id;
    for (posture, expected, changes) in [
        (PostureState::Bandaging, PostureState::Bandaging, 1),
        (PostureState::from(105), PostureState::Bandaging, 1),
        (PostureState::Standing, PostureState::Standing, 2),
        (PostureState::from(105), PostureState::Looting, 3),
    ] {
        game(&mut world, WorldEvent::Posture { spawn_id, posture });
        assert_eq!(world.posture(spawn_id), Some(expected));
        assert_eq!(world.player_posture_changes(), changes);
    }
}

#[test]
fn the_players_posture_changes_are_counted_but_not_a_first_standing() {
    let mut world = admitted();
    let player = world.player().unwrap().spawn_id;
    let posture = |world: &mut ClientWorld, posture| {
        game(
            world,
            WorldEvent::Posture {
                spawn_id: player,
                posture,
            },
        );
        world.player_posture_changes()
    };
    assert_eq!(world.player_posture_changes(), 0);
    // The standing the session reports at zone entry (read R24), and
    // equally a Mac-era player's first stand after a zone-in: the rule
    // doesn't depend on the generation.
    assert_eq!(posture(&mut world, PostureState::Standing), 0);
    assert_eq!(posture(&mut world, PostureState::Standing), 0);
    assert_eq!(posture(&mut world, PostureState::Sitting), 1);
    assert_eq!(posture(&mut world, PostureState::Standing), 2);
    // Another spawn's posture is not the player's.
    game(
        &mut world,
        WorldEvent::Posture {
            spawn_id: 5,
            posture: PostureState::Sitting,
        },
    );
    assert_eq!(world.player_posture_changes(), 2);
    // A first posture other than standing is a change: the session's
    // report of the posture the entry stand replaces.
    let mut world = admitted();
    assert_eq!(posture(&mut world, PostureState::Sitting), 1);
    assert_eq!(posture(&mut world, PostureState::Standing), 2);
}

#[test]
fn a_poison_answer_and_refusal_reach_chat_and_take_nothing_out() {
    use crate::poisons::PoisonAnswer;
    let mut world = admitted();
    let before = world.inventory().clone();
    for applied in [true, false] {
        assert_eq!(
            game(
                &mut world,
                WorldEvent::PoisonAnswered(PoisonAnswer {
                    slot: crate::inventory::InventorySlot(23),
                    applied,
                })
            )
            .notices,
            [Notice::PoisonAnswered { applied }]
        );
    }
    // The server's own inventory record takes the poison out.
    assert_eq!(world.inventory(), &before);
    let refused = |session_id| {
        WorldEvent::PoisoningAnswer(Admitted {
            session_id,
            event: PoisoningAnswer::Refused {
                reason: "That is not a poison".into(),
                string_id: None,
            },
        })
    };
    assert!(
        game(&mut world, refused(2)).ignored(),
        "another admission's"
    );
    assert_eq!(
        game(&mut world, refused(1)).notices,
        [Notice::ApplyPoisonRefused {
            reason: "That is not a poison".into(),
            string_id: None,
        }]
    );
    assert_eq!(
        game(
            &mut world,
            WorldEvent::PoisoningAnswer(Admitted {
                session_id: 1,
                event: PoisoningAnswer::Started {
                    slot: crate::inventory::InventorySlot(23),
                    string_id: 0x305e
                }
            })
        )
        .notices,
        [Notice::PoisonStarted { string_id: 0x305e }]
    );
    let interrupted = |session_id| {
        WorldEvent::PoisoningAnswer(Admitted {
            session_id,
            event: PoisoningAnswer::Interrupted { string_id: 0x30d1 },
        })
    };
    assert!(game(&mut world, interrupted(2)).ignored());
    assert_eq!(
        game(&mut world, interrupted(1)).notices,
        [Notice::PoisonInterrupted { string_id: 0x30d1 }]
    );
}

#[test]
fn news_the_world_does_not_show_is_named_for_the_gap_file() {
    let mut world = admitted();
    // A ding has its own line since read R49-6 (#622).
    assert_eq!(game(&mut world, WorldEvent::Ding).unshown, None);
    assert_eq!(game(&mut world, WorldEvent::Spun).unshown, Some("Spun"));
    // Refusals are shown only in the current admission.
    for session_id in [0, 1] {
        let changes = game(
            &mut world,
            WorldEvent::OfferAnswer(Admitted {
                session_id,
                event: OfferAnswer::SacrificeRefused {
                    offer_id: crate::confirmations::ConsentId {
                        session_id,
                        kind: crate::confirmations::ConsentKind::Sacrifice,
                        sequence: 1,
                    },
                    reason: "not sent".into(),
                },
            }),
        );
        assert_eq!(changes.unshown, None);
        assert_eq!(changes.ignored(), session_id != 1);
        assert_eq!(
            changes.notices,
            if session_id == 1 {
                vec![Notice::SacrificeRefused("not sent".into())]
            } else {
                Vec::new()
            }
        );
    }
}

#[test]
fn chat_channel_lines_take_their_slot_from_the_last_joined_list() {
    use eq_network_game::chat_server::{ChannelEvent, ChannelLink, LinkLoss};
    let mut world = admitted();
    let message = |channel: &str| {
        WorldEvent::Channel(ChannelEvent::Message {
            channel: channel.into(),
            sender: "Other".into(),
            text: "hi".into(),
        })
    };
    let slot_of = |changes: &Changes| match &changes.notices[..] {
        [Notice::Channel(ChannelLine::Message { slot, text, .. })] => {
            assert_eq!(text.text, "hi");
            *slot
        }
        other => panic!("{other:?}"),
    };
    // Before a list names it, the channel has no slot.
    assert_eq!(slot_of(&game(&mut world, message("trade"))), None);
    let listed = game(
        &mut world,
        WorldEvent::Channel(ChannelEvent::Joined {
            channels: vec!["general".into(), "Trade".into()],
        }),
    );
    assert_eq!(listed.notices, []);
    assert_eq!(world.chat_channels(), ["general", "Trade"]);
    assert_eq!(slot_of(&game(&mut world, message("trade"))), Some(2));
    // The link counts as up from its login until it ends, across zones.
    assert!(!world.chat_link_up());
    game(&mut world, WorldEvent::ChannelLink(ChannelLink::Up));
    assert!(world.chat_link_up());
    // A zone change keeps the list.
    game(&mut world, entered(2));
    assert!(world.chat_link_up());
    assert_eq!(slot_of(&game(&mut world, message("general"))), Some(1));
    // A lost link says so once and forgets the list.
    let lost = game(
        &mut world,
        WorldEvent::ChannelLink(ChannelLink::Lost {
            reason: LinkLoss::Dropped,
        }),
    );
    assert_eq!(lost.notices, [Notice::Channel(ChannelLine::Lost)]);
    assert_eq!(world.chat_channels().len(), 0);
    assert!(!world.chat_link_up());
    // A refusal for this admission is told; one for another is not.
    let refused = game(
        &mut world,
        WorldEvent::ChatAnswer(Admitted {
            session_id: 2,
            event: ChatAnswer::ChannelRefused {
                reason: "The chat server link has ended".into(),
            },
        }),
    );
    assert_eq!(
        refused.notices,
        [Notice::ChannelRefused {
            reason: "The chat server link has ended".into()
        }]
    );
    assert!(
        game(
            &mut world,
            WorldEvent::ChatAnswer(Admitted {
                session_id: 1,
                event: ChatAnswer::ChannelRefused {
                    reason: "old".into()
                }
            }),
        )
        .ignored()
    );
}

#[test]
fn chat_channel_names_print_without_control_characters_or_link_markers() {
    use eq_network_game::chat_server::ChannelEvent;
    let mut world = admitted();
    let message = game(
        &mut world,
        WorldEvent::Channel(ChannelEvent::Message {
            channel: "tra\u{12}de".into(),
            sender: "Ot\u{7}her\u{12}0001".into(),
            text: "hi".into(),
        }),
    );
    match &message.notices[..] {
        [
            Notice::Channel(ChannelLine::Message {
                channel, sender, ..
            }),
        ] => {
            assert_eq!(channel, "trade");
            assert_eq!(sender, "Other0001");
        }
        other => panic!("{other:?}"),
    }
    let joined = game(
        &mut world,
        WorldEvent::Channel(ChannelEvent::MemberJoined {
            channel: "trade\r\n".into(),
            name: "\u{12}Some\u{1b}one\u{12}".into(),
        }),
    );
    assert_eq!(
        joined.notices,
        [Notice::Channel(ChannelLine::Member {
            channel: "trade".into(),
            name: "Someone".into(),
            joined: true,
        })]
    );
}

/// Plays on by the world's rules with one of them changed.
fn change_rules(
    world: &mut ClientWorld,
    change: impl FnOnce(&mut crate::server_rules::ServerRules),
) {
    let mut rules = world.rules().unwrap().clone();
    change(&mut rules);
    world.play_by(Box::leak(Box::new(rules)));
}

/// An admission whose session offers one capability.
fn offering(session_id: u64, capability: crate::Capability) -> WorldEvent {
    let WorldEvent::Entered {
        choices,
        zone,
        player,
        far_clip,
        server,
        zone_id,
        ..
    } = entered(session_id)
    else {
        unreachable!("an admission")
    };
    WorldEvent::Entered {
        capabilities: vec![capability],
        choices,
        session_id,
        zone,
        player,
        far_clip,
        server,
        zone_id,
    }
}

#[test]
fn the_latest_title_list_is_kept_where_offered_until_the_zone_changes() {
    use eq_network_game::names::TitleChoice;
    let list = |prefix: &str| {
        WorldEvent::TitleList(vec![TitleChoice {
            id: 7,
            prefix: prefix.into(),
            suffix: String::new(),
        }])
    };
    // Where the session does not offer titles, a list changes nothing.
    let mut world = admitted();
    assert!(game(&mut world, list("Lord")).ignored());
    assert!(world.titles().is_none());

    let mut world = ClientWorld::default();
    game(&mut world, offering(1, crate::Capability::Titling));
    connection(&mut world, true, false);
    assert!(world.titles().is_none());
    let changes = game(&mut world, list("Lord"));
    assert!(!changes.ignored() && changes.notices.is_empty());
    // The latest list replaces the one before.
    game(&mut world, list("Lady"));
    assert_eq!(
        world.titles().map(|titles| titles[0].prefix.as_str()),
        Some("Lady")
    );
    // A new zone forgets it.
    game(&mut world, offering(2, crate::Capability::Titling));
    connection(&mut world, true, false);
    assert!(world.titles().is_none());
}

#[test]
fn the_chat_pace_holding_a_line_is_said_to_this_admission_only() {
    let mut world = admitted();
    let refused = |session_id| {
        WorldEvent::ChatAnswer(Admitted {
            session_id,
            event: ChatAnswer::Refused {
                reason: "You are sending chat too fast. Wait 3 seconds.".into(),
            },
        })
    };
    assert_eq!(
        game(&mut world, refused(1)).notices,
        [Notice::ChatRefused {
            reason: "You are sending chat too fast. Wait 3 seconds.".into()
        }]
    );
    let stale = game(&mut world, refused(9));
    assert!(stale.ignored());
    assert_eq!(stale.notices, []);
}

#[test]
fn an_environmental_record_for_the_player_prints_the_programs_line_not_a_melee_one() {
    use crate::combat::DamageOutcome;
    let record = |kind, source_id, spell_id| crate::combat::Damage {
        target_id: 9,
        source_id,
        kind,
        spell_id,
        outcome: DamageOutcome::Hit(13),
        push: None,
    };
    let mut world = admitted();
    let line = |record| Notice::EnvironmentalDamage {
        reported: None,
        record: Some(record),
    };
    // EQEmu's echo of the player's own record, and a trap's, come from 0.
    assert_eq!(
        game(&mut world, WorldEvent::Damage(record(250, 0, None))).notices,
        [line((0x2f63, 0x149))]
    );
    assert_eq!(
        game(&mut world, WorldEvent::Damage(record(253, 0, Some(0x87)))).notices,
        [line((0x2f5c, 0x10a))]
    );
    // Each drowning record counts, for the breath sampler to empty air.
    assert_eq!(world.drowning_records(), 0);
    assert_eq!(
        game(&mut world, WorldEvent::Damage(record(251, 0, None))).notices,
        [line((0x2f60, 0x10a))]
    );
    assert_eq!(world.drowning_records(), 1);
    // A record the player is the source of, and a melee kind, keep the
    // combat line.
    for damage in [record(250, 9, None), record(1, 5, None)] {
        assert!(matches!(
            game(&mut world, WorldEvent::Damage(damage)).notices[..],
            [Notice::Damage { .. }]
        ));
    }
    // The Mac-era program's lines are unread: its records stay as they were.
    world.carry_as(crate::GameDialect::EqMac);
    assert!(matches!(
        game(&mut world, WorldEvent::Damage(record(251, 0, None))).notices[..],
        [Notice::Damage { .. }]
    ));
    assert_eq!(world.drowning_records(), 1);
}

#[test]
fn the_players_own_report_prints_its_amount_then_its_record_line() {
    use crate::hazards::Hazard;
    let reported = |session_id, hazard, record| {
        WorldEvent::HazardAnswer(Admitted {
            session_id,
            event: HazardAnswer::Reported {
                hazard,
                amount: 13,
                record,
            },
        })
    };
    let mut world = admitted();
    for (hazard, line) in [
        (Hazard::Drowning, (0x2f60, 0x10a)),
        (Hazard::Lava, (0x2f63, 0x149)),
        (Hazard::Falling, (0x2f56, 0x10a)),
        (Hazard::ZoneHeat, (0x165a, 0x149)),
        (Hazard::Freezing, (0x2f6d, 0x149)),
    ] {
        assert_eq!(
            game(&mut world, reported(1, hazard, true)).notices,
            [Notice::EnvironmentalDamage {
                reported: Some(13),
                record: Some(line),
            }],
            "{hazard:?}"
        );
    }
    // The death path sends no record, so only the amount line prints.
    assert_eq!(
        game(&mut world, reported(1, Hazard::Lava, false)).notices,
        [Notice::EnvironmentalDamage {
            reported: Some(13),
            record: None,
        }]
    );
    // An earlier admission's report says nothing.
    let stale = game(&mut world, reported(2, Hazard::Lava, true));
    assert!(stale.ignored() && stale.notices.is_empty());
    // The Mac-era program's lines for its own reports are unread here.
    world.carry_as(crate::GameDialect::EqMac);
    assert_eq!(
        game(&mut world, reported(1, Hazard::Falling, true)).notices,
        []
    );
}

#[test]
fn the_mac_tracking_range_follows_the_zone_type_and_skill() {
    use super::tracking::eqmac_track_range;
    // Zone types 1, 2 and 5: skill × 10 + 500.
    assert!((eqmac_track_range(50, 1) - 1000.0).abs() < f32::EPSILON);
    assert!((eqmac_track_range(50, 5) - 1000.0).abs() < f32::EPSILON);
    // Others: skill / 2 + 500, in whole units.
    assert!((eqmac_track_range(51, 0) - 525.0).abs() < f32::EPSILON);
    // Above 100 the extra term adds to the same formula.
    assert!((eqmac_track_range(150, 2) - 2500.0).abs() < f32::EPSILON);
    assert!((eqmac_track_range(150, 3) - 775.0).abs() < f32::EPSILON);
}

#[test]
fn a_mac_tracking_press_lists_the_group_then_the_spawns_in_range() {
    let mut world = admitted();
    world.carry_as(crate::GameDialect::EqMac);
    let mut skills = vec![0; 100];
    skills[53] = 50;
    world.player.as_mut().unwrap().skills = Some(skills);
    // Zone type 0: the range is 50 / 2 + 500 = 525.
    game(
        &mut world,
        WorldEvent::Sky(crate::clock::ZoneSky {
            sky: 0,
            time_type: 0,
            fog: [crate::clock::Fog {
                color: [0; 3],
                near: 0.0,
                far: 0.0,
            }; 4],
        }),
    );
    let at = |spawn_id, x: f32| {
        let mut spawn = spawn(spawn_id);
        spawn.position.x = x;
        spawn
    };
    let mut friend = at(40, 3000.0);
    friend.kind = SpawnKind::Player;
    friend.name = "Friend".into();
    let mut corpse = at(41, 10.0);
    corpse.kind = SpawnKind::NpcCorpse;
    let mut untracked = at(42, 10.0);
    untracked.race = 0x8f;
    let mut unseen = at(43, 10.0);
    unseen.invisible = true;
    game(
        &mut world,
        WorldEvent::Spawns(vec![
            friend,
            corpse,
            untracked,
            unseen,
            at(44, 525.0),
            at(45, 526.0),
        ]),
    );
    game(
        &mut world,
        WorldEvent::Group(crate::group::GroupUpdate::Members {
            leader: "Example".into(),
            members: vec!["Friend".into()],
        }),
    );
    game(
        &mut world,
        WorldEvent::AbilityAnswer(Admitted {
            session_id: 1,
            event: AbilityAnswer::Used {
                ability: crate::abilities::Ability::Tracking,
                ready_in: std::time::Duration::from_secs(10),
                string_id: None,
            },
        }),
    );
    let window = world.track_window();
    assert!(window.open);
    let listed: Vec<_> = window.entries.iter().map(|entry| entry.spawn_id).collect();
    // The group member at any range first, then the rat (5) at the player's
    // feet and the spawn at the edge; the corpse, the untracked race, the
    // invisible spawn and the one beyond the range are left out.
    assert_eq!(listed, [40, 5, 44]);
    assert!((window.entries[0].distance - 3000.0).abs() < f32::EPSILON);

    // Titanium's press still waits for the server's list.
    world.carry_as(crate::GameDialect::Titanium);
    game(
        &mut world,
        WorldEvent::AbilityAnswer(Admitted {
            session_id: 1,
            event: AbilityAnswer::Used {
                ability: crate::abilities::Ability::Tracking,
                ready_in: std::time::Duration::from_secs(10),
                string_id: None,
            },
        }),
    );
    assert_eq!(world.track_window().entries, []);
}

#[test]
fn a_mac_tracking_press_before_the_zone_type_is_known_takes_the_smaller_range() {
    let mut world = admitted();
    world.carry_as(crate::GameDialect::EqMac);
    let mut skills = vec![0; 100];
    skills[53] = 50;
    world.player.as_mut().unwrap().skills = Some(skills);
    let at = |spawn_id, x: f32| {
        let mut spawn = spawn(spawn_id);
        spawn.position.x = x;
        spawn
    };
    // No zone header yet: 50 / 2 + 500 = 525, not 50 × 10 + 500 = 1000.
    game(
        &mut world,
        WorldEvent::Spawns(vec![at(44, 525.0), at(45, 900.0)]),
    );
    game(
        &mut world,
        WorldEvent::AbilityAnswer(Admitted {
            session_id: 1,
            event: AbilityAnswer::Used {
                ability: crate::abilities::Ability::Tracking,
                ready_in: std::time::Duration::from_secs(10),
                string_id: None,
            },
        }),
    );
    let listed: Vec<_> = world
        .track_window()
        .entries
        .iter()
        .map(|entry| entry.spawn_id)
        .collect();
    assert_eq!(listed, [5, 44]);
}

#[test]
fn a_saved_stun_prints_its_line_by_id_in_colour_ten_for_this_admission_only() {
    // The Titanium program's stun roll saved by a stun resist (hit routine
    // 0x41c905, read R49-50; 6.646): line 0x1679 or 0x2375, colour 10.
    for string_id in [0x1679, 0x2375] {
        let mut world = admitted();
        let saved = |session_id| {
            WorldEvent::ControlAnswer(Admitted {
                session_id,
                event: ControlAnswer::StunSaved { string_id },
            })
        };
        let changes = game(&mut world, saved(1));
        assert!(!changes.ignored());
        assert_eq!(
            changes.notices,
            [Notice::ServerString {
                id: string_id,
                arguments: Vec::new(),
                message_type: Some(10),
            }]
        );
        assert_eq!(changes.notices[0].message_type(), Some(10));
        let stale = game(&mut world, saved(7));
        assert!(stale.ignored());
        assert_eq!(stale.notices, []);
    }
}

#[test]
fn a_local_cast_clear_drops_the_cast_bar_with_no_line() {
    // The program's own hit roll cleared the cast (mode 1 of 0x40f8a0,
    // read R49-50; 6.645 S2): the bar drops and nothing prints.
    let pending = |spell_id| {
        WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Pending {
                spell_id,
                gem: None,
            },
        })
    };
    let begin = |spell_id| {
        WorldEvent::Spell(SpellUpdate::Began {
            caster_id: 9,
            spell_id,
            duration_ms: 3000,
        })
    };
    let cleared = |session_id| {
        WorldEvent::CastAnswer(Admitted {
            session_id,
            event: CastAnswer::Cleared { spell_id: 42 },
        })
    };
    let mut world = admitted();
    game(&mut world, pending(Some(42)));
    game(&mut world, pending(None));
    game(&mut world, begin(42));
    assert!(game(&mut world, cleared(7)).ignored());
    assert_eq!(world.casting().cast.map(|(spell, ..)| spell), Some(42));

    let dropped = game(&mut world, cleared(1));
    assert!(!dropped.ignored());
    assert_eq!(dropped.notices, []);
    assert_eq!(dropped.cast, None);
    assert!(world.casting().cast.is_none());
    assert!(!world.zone.casts.contains_key(&9));
    // Nothing left to clear: the next gem press casts.
    assert!(game(&mut world, cleared(1)).ignored());
    assert_eq!(game(&mut world, begin(43)).cast, Some(CastNews::Began));
}

#[test]
fn a_melody_sees_the_local_song_stop_as_it_sees_a_server_stop() {
    // The hit roll's local stop says line 0x318e (6.645 S2); the server's
    // OP_InterruptCast tail says 0x318f. /melody moves only at a gem
    // refresh, so both leave it, and the gems, the same.
    let stopped = |string_id| {
        let mut world = ClientWorld::default();
        let mut bard = player(9);
        bard.class = Some(8);
        bard.memorized_spells[0] = Some(42);
        bard.memorized_spells[1] = Some(43);
        bard.spell_refresh_ms = Some([5000, 5000, 0, 0, 0, 0, 0, 0]);
        let now = Instant::now();
        world.apply(
            &WorldUpdate::Game(WorldEvent::Entered {
                capabilities: Vec::new(),
                choices: Vec::new(),
                session_id: 1,
                zone: "qeytoqrg".into(),
                player: Box::new(bard),
                far_clip: None,
                server: crate::server_rules::Server::EqEmu,
                zone_id: 0,
            }),
            now,
            &SongFortyTwo,
        );
        connection(&mut world, true, false);
        assert_eq!(world.start_melody(vec![0, 1]), Some(0));
        let changes = world.apply(
            &WorldUpdate::Game(WorldEvent::CastAnswer(Admitted {
                session_id: 1,
                event: CastAnswer::SongStopped {
                    spell_id: 42,
                    string_id,
                },
            })),
            now,
            &SongFortyTwo,
        );
        world.tick(now, &SongFortyTwo);
        assert_eq!(
            changes.notices,
            [Notice::SongStopped {
                spell_id: 42,
                string_id
            }]
        );
        let melody = world.casting().melody.clone();
        let gems = [42, 43].map(|spell| gem_remaining(&world, spell, now));
        let step = world.take_melody_step(Instant::now());
        (melody, gems, step)
    };
    let local = stopped(0x318e);
    assert_eq!(local, stopped(0x318f));
    let (melody, gems, step) = local;
    assert_eq!(melody.gems(), [0, 1]);
    assert!(!melody.due());
    assert_eq!(step, None);
    assert!(gems[0].is_zero());
    assert_eq!(gems[1], std::time::Duration::from_secs(5));
}

#[test]
fn local_pad_completion_cannot_replace_a_correction_or_new_admission() {
    for cancelled in 0..3 {
        let mut world = admitted();
        let entry = world.player().unwrap().position;
        let crossing = crate::LocalPadCrossing {
            session_id: 1,
            spawn_id: 9,
            revision: 1,
            entry,
            landing: WorldPosition { z: 38.0, ..entry },
        };
        game(&mut world, WorldEvent::LocalPadCrossed(crossing));
        let completed = crate::LocalPadCompletion {
            crossing,
            position: WorldPosition {
                z: 41.75,
                ..crossing.landing
            },
        };
        if cancelled == 1 {
            game(
                &mut world,
                WorldEvent::SameZoneRelocated(crate::SameZoneRelocation {
                    session_id: 1,
                    spawn_id: 9,
                    position: entry,
                }),
            );
        } else if cancelled == 2 {
            game(&mut world, entered(2));
        }
        let refused = game(
            &mut world,
            WorldEvent::ZoningAnswer(Admitted {
                session_id: 1,
                event: ZoningAnswer::LocalPadRefused {
                    revision: 2,
                    reason: "stale".into(),
                },
            }),
        );
        assert!(refused.ignored() && refused.replies.is_empty());
        assert_eq!(refused.notices, Vec::<Notice>::new());
        let refused = game(
            &mut world,
            WorldEvent::ZoningAnswer(Admitted {
                session_id: 1,
                event: ZoningAnswer::LocalPadRefused {
                    revision: 1,
                    reason: "refused".into(),
                },
            }),
        );
        assert_eq!(refused.ignored(), cancelled != 0);
        assert!(
            refused.notices.is_empty(),
            "only the host's final stop is announced"
        );
        assert!(
            refused.replies.is_empty(),
            "a completion refusal must not settle a crossing"
        );
        let changes = game(&mut world, WorldEvent::LocalPadCompleted(completed));
        assert_eq!(changes.ignored(), cancelled != 0);
        assert!(changes.placed.is_none());
        if cancelled == 0 {
            assert_eq!(changes.local_pad_completed, Some(completed));
            assert_eq!(world.player().unwrap().position, completed.position);
            assert!(game(&mut world, WorldEvent::LocalPadCompleted(completed)).ignored());
        }
    }
}

#[test]
fn a_duplicate_pad_at_the_same_origin_does_not_restart_its_probe() {
    let mut world = admitted();
    let entry = world.player().unwrap().position;
    let crossing = crate::LocalPadCrossing {
        session_id: 1,
        spawn_id: 9,
        revision: 1,
        entry,
        landing: entry,
    };
    assert!(!game(&mut world, WorldEvent::LocalPadCrossed(crossing)).ignored());
    assert!(game(&mut world, WorldEvent::LocalPadCrossed(crossing)).ignored());
    let next = crate::LocalPadCrossing {
        revision: 2,
        ..crossing
    };
    assert!(!game(&mut world, WorldEvent::LocalPadCrossed(next)).ignored());
    assert!(
        game(
            &mut world,
            WorldEvent::LocalPadCompleted(crate::LocalPadCompletion {
                crossing,
                position: entry
            })
        )
        .ignored()
    );
}

#[test]
fn a_forwarded_movement_counter_never_changes_world_admission_or_position() {
    let mut world = admitted();
    let before = world.player().unwrap().position;
    let admission = world.session_id();
    let now = Instant::now();
    let changes = world.apply(
        &WorldUpdate::MovementPacketSnapshot(crate::MovementPacketSnapshot {
            session_id: 999,
            request_id: 10,
            run_id: 20,
            sent: 500,
            observed: now,
            unix_timestamp_ms: 0,
        }),
        now,
        &NoSpells,
    );
    assert!(changes.reset.is_none());
    assert_eq!(world.session_id(), admission);
    assert_eq!(world.player().unwrap().position, before);
}

#[test]
fn memorization_progress_does_not_confirm_a_pending_cast() {
    let mut world = admitted();
    let session_id = world.session_id().unwrap();
    game(
        &mut world,
        WorldEvent::CastAnswer(Admitted {
            session_id,
            event: CastAnswer::Pending {
                spell_id: Some(42),
                gem: None,
            },
        }),
    );
    let changes = game(
        &mut world,
        WorldEvent::CastAnswer(Admitted {
            session_id,
            event: CastAnswer::Memorization { progress: None },
        }),
    );
    assert!(changes.reset.is_none());
    assert_eq!(world.casting().pending, Some(42));
}

#[test]
fn zone_unavailable_creates_a_selection_dialog_only_for_a_restored_titanium_list() {
    let mut world = ClientWorld::default();
    for (generation, shows) in [
        (crate::GameDialect::Titanium, true),
        (crate::GameDialect::EqMac, false),
        (crate::GameDialect::Rof2, false),
    ] {
        world.carry_as(generation);
        let event = |restored_selection| WorldEvent::ZoneUnavailable {
            zone: Some("example".into()),
            restored_selection,
        };
        assert_eq!(game(&mut world, event(None)).notices.len(), 0);
        let news = game(&mut world, event(Some((12, 5))));
        assert_eq!(
            matches!(
                news.notices.as_slice(),
                [Notice::EntryRefused {
                    selection_id: 12,
                    slot: 5
                }]
            ),
            shows
        );
    }
}

#[test]
fn merchant_entry_stamps_ignore_other_rows_but_never_reuse_a_removed_identity() {
    use crate::merchant::{MerchantItem, MerchantUpdate};
    let mut world = admitted();
    game(&mut world, shop_opened(8));
    let original = MerchantItem {
        slot: 3,
        price: 10,
        quantity: 0,
        item: chest(),
    };
    let listed = |item| WorldEvent::Merchant(MerchantUpdate::Item(Box::new(item)));
    game(&mut world, listed(original.clone()));
    let first = world.merchant_slot_revision(3).unwrap();
    game(&mut world, listed(original.clone()));
    assert_eq!(world.merchant_slot_revision(3), Some(first));
    let mut other = original.clone();
    other.slot = 9;
    game(&mut world, listed(other));
    assert_eq!(world.merchant_slot_revision(3), Some(first));
    let mut changed = original.clone();
    changed.price += 1;
    game(&mut world, listed(changed));
    assert_ne!(world.merchant_slot_revision(3), Some(first));
    game(&mut world, listed(original.clone()));
    assert_ne!(world.merchant_slot_revision(3), Some(first));
    let restored = world.merchant_slot_revision(3).unwrap();
    game(
        &mut world,
        WorldEvent::Merchant(MerchantUpdate::Removed { slot: 3 }),
    );
    assert_eq!(world.merchant_slot_revision(3), None);
    assert!(!world.zone.trade.merchant_slots.contains_key(&3));
    game(&mut world, listed(original.clone()));
    assert_ne!(world.merchant_slot_revision(3), Some(restored));
    let before_open = world.merchant_slot_revision(3).unwrap();
    game(&mut world, shop_opened(8));
    assert!(world.zone.trade.merchant_slots.is_empty());
    game(&mut world, listed(original));
    assert_ne!(world.merchant_slot_revision(3), Some(before_open));
    world.close_shop();
    assert!(world.zone.trade.merchant_slots.is_empty());
    assert_eq!(world.merchant_slot_revision(3), None);
}

#[test]
fn manual_meal_feedback_is_current_admission_titanium_news_without_inventory_changes() {
    use crate::food::Meal;
    for generation in [
        crate::GameDialect::Titanium,
        crate::GameDialect::EqMac,
        crate::GameDialect::Rof2,
    ] {
        for meal in [Meal::Food, Meal::Drink] {
            let mut world = admitted();
            world.carry_as(generation);
            let before = world.inventory().items().clone();
            let event = |session_id| {
                WorldEvent::FoodAnswer(Admitted {
                    session_id,
                    event: FoodAnswer::ManualSubmitted {
                        meal,
                        name: "Original item".into(),
                    },
                })
            };
            let stale = game(&mut world, event(2));
            assert!(stale.ignored());
            assert_eq!(stale.notices, []);
            let news = game(&mut world, event(1));
            let expected = if generation == crate::GameDialect::Titanium {
                vec![Notice::ManualMealSubmitted {
                    meal,
                    name: "Original item".into(),
                }]
            } else {
                Vec::new()
            };
            assert_eq!(news.notices, expected);
            assert_eq!(world.inventory().items(), &before);
            game(&mut world, entered_on(generation, 2));
            let stale = game(&mut world, event(1));
            assert!(stale.ignored());
            assert_eq!(stale.notices, []);
        }
    }
}

#[test]
fn generic_object_clicks_are_solicited_independently_without_reserving_a_station() {
    use crate::ground::{ContainerView, GroundObject, ObjectUpdate};
    let mut world = admitted();
    for drop_id in [71, 72] {
        game(
            &mut world,
            WorldEvent::Objects(ObjectUpdate::Spawn(GroundObject {
                drop_id,
                model: "IT63_ACTORDEF".into(),
                object_type: 0,
                position: WorldPosition::default(),
            })),
        );
        world.ask_container(drop_id);
    }
    assert_eq!(world.pending_container_open(), None);
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(ContainerView {
            player_id: 9,
            drop_id: 71,
            open: true,
            object_type: 17,
            icon: 1,
            name: "Forge".into(),
        })),
    );
    assert_eq!(world.container().map(|view| view.drop_id), Some(71));
}

#[test]
fn generic_object_reply_requires_unique_current_solicitation() {
    use crate::ground::{ContainerView, GroundObject, ObjectUpdate};
    for repeated in [false, true] {
        let mut world = admitted();
        let object = GroundObject {
            drop_id: 71,
            model: "IT63_ACTORDEF".into(),
            object_type: 0,
            position: WorldPosition::default(),
        };
        game(
            &mut world,
            WorldEvent::Objects(ObjectUpdate::Spawn(object.clone())),
        );
        world.ask_container(71);
        if repeated {
            world.ask_container(71);
        } else {
            game(&mut world, WorldEvent::Objects(ObjectUpdate::Spawn(object)));
        }
        game(
            &mut world,
            WorldEvent::Objects(ObjectUpdate::Container(ContainerView {
                player_id: 9,
                drop_id: 71,
                open: true,
                object_type: 17,
                icon: 1,
                name: "Forge".into(),
            })),
        );
        assert!(world.container().is_none());
    }
}

#[test]
fn item_container_solicitation_rule_preserves_non_titanium_and_explicit_stations() {
    use crate::ground::{ContainerView, GroundObject, ObjectUpdate};
    for generation in [
        crate::GameDialect::Titanium,
        crate::GameDialect::EqMac,
        crate::GameDialect::Rof2,
    ] {
        let mut world = admitted();
        world.generation = generation;
        game(
            &mut world,
            WorldEvent::Objects(ObjectUpdate::Spawn(GroundObject {
                drop_id: 71,
                model: "IT63_ACTORDEF".into(),
                object_type: 0,
                position: WorldPosition::default(),
            })),
        );
        world.ask_container(71);
        assert_eq!(world.pending_container_open(), None);
        game(
            &mut world,
            WorldEvent::Objects(ObjectUpdate::Container(ContainerView {
                player_id: 9,
                drop_id: 71,
                open: true,
                object_type: 17,
                icon: 1,
                name: "Forge".into(),
            })),
        );
        assert_eq!(
            world.container().is_some(),
            generation == crate::GameDialect::Titanium
        );
        world.close_container();
        world.ask_container(40);
        assert_eq!(world.pending_container_open(), Some(40));
        game(
            &mut world,
            WorldEvent::Objects(ObjectUpdate::Container(ContainerView {
                player_id: 9,
                drop_id: 40,
                open: true,
                object_type: 17,
                icon: 1,
                name: "Forge".into(),
            })),
        );
        assert_eq!(world.container().map(|view| view.drop_id), Some(40));
    }
}

#[test]
fn generic_barrel_solicitation_rearms_after_clean_close_and_actual_clear() {
    use crate::ground::{ContainerView, GroundObject, ObjectUpdate};
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Spawn(GroundObject {
            drop_id: 71,
            model: "IT63_ACTORDEF".into(),
            object_type: 0,
            position: WorldPosition::default(),
        })),
    );
    let view = || ContainerView {
        player_id: 9,
        drop_id: 71,
        open: true,
        object_type: 19,
        icon: 1,
        name: "Barrel".into(),
    };
    world.ask_container(71);
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(view())),
    );
    assert!(world.container().is_some());
    world.close_container();
    game(
        &mut world,
        WorldEvent::Inventory(crate::inventory::InventoryUpdate::WorldEmptied),
    );
    assert!(world.container().is_none());
    world.ask_container(71);
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(view())),
    );
    assert!(world.container().is_some());
}

#[test]
fn completed_generic_close_does_not_solicit_a_stale_replay() {
    use crate::ground::{ContainerView, GroundObject, ObjectUpdate};
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Spawn(GroundObject {
            drop_id: 71,
            model: "IT63_ACTORDEF".into(),
            object_type: 0,
            position: WorldPosition::default(),
        })),
    );
    let view = || ContainerView {
        player_id: 9,
        drop_id: 71,
        open: true,
        object_type: 19,
        icon: 1,
        name: "Barrel".into(),
    };
    world.ask_container(71);
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(view())),
    );
    world.close_container();
    game(
        &mut world,
        WorldEvent::Inventory(crate::inventory::InventoryUpdate::WorldEmptied),
    );
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(view())),
    );
    assert!(world.container().is_none());
}

#[test]
fn duplicate_generic_click_before_release_keeps_identity_ambiguous() {
    use crate::ground::{ContainerView, GroundObject, ObjectUpdate};
    let mut world = admitted();
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Spawn(GroundObject {
            drop_id: 71,
            model: "IT63_ACTORDEF".into(),
            object_type: 0,
            position: WorldPosition::default(),
        })),
    );
    let view = || ContainerView {
        player_id: 9,
        drop_id: 71,
        open: true,
        object_type: 19,
        icon: 1,
        name: "Barrel".into(),
    };
    world.ask_container(71);
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(view())),
    );
    world.close_container();
    world.ask_container(71);
    game(
        &mut world,
        WorldEvent::Inventory(crate::inventory::InventoryUpdate::WorldEmptied),
    );
    world.ask_container(71);
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Container(view())),
    );
    assert!(world.container().is_none());
}

#[test]
fn target_of_target_resolves_the_current_actor_without_changing_selection() {
    let mut world = admitted();
    world.select_target(Some(9));
    let selected = world.target().selected;
    let focus = WorldEvent::TargetOfTarget(Some(5));
    assert!(game(&mut world, focus.clone()).unshown.is_none());
    assert_eq!(world.target_of_target_health(), None);
    game(
        &mut world,
        WorldEvent::HealthPercent {
            spawn_id: 5,
            percent: 72,
        },
    );
    assert_eq!(world.target_of_target_health(), Some(72));
    game(&mut world, WorldEvent::TargetOfTarget(None));
    assert_eq!(world.target_of_target_health(), None);

    for removal in [WorldEvent::Despawn(5), WorldEvent::Spawns(vec![spawn(5)])] {
        game(&mut world, focus.clone());
        game(&mut world, removal);
        if world.spawn(5).is_none() {
            game(&mut world, focus.clone());
            game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
        }
        game(
            &mut world,
            WorldEvent::HealthPercent {
                spawn_id: 5,
                percent: 60,
            },
        );
        assert_eq!(world.target_of_target_health(), None);
        game(&mut world, focus.clone());
        assert_eq!(world.target_of_target_health(), Some(60));
    }
    game(
        &mut world,
        WorldEvent::BecameCorpse {
            spawn_id: 5,
            position: [0.0; 3],
        },
    );
    // Placement alone stops motion. Only Death converts the living actor.
    assert_eq!(world.target_of_target_health(), Some(60));
    game(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 5,
            killer_id: 0,
            corpse_id: 5,
            bind_zone_id: 0,
            corpse_name: None,
        }),
    );
    assert_eq!(world.target_of_target_health(), None);
    game(&mut world, focus.clone());
    assert_eq!(world.target_of_target_health(), None);
    game(
        &mut world,
        WorldEvent::Spawns(vec![SpawnState {
            kind: SpawnKind::Unknown(4),
            ..spawn(5)
        }]),
    );
    game(&mut world, focus);
    game(
        &mut world,
        WorldEvent::HealthPercent {
            spawn_id: 5,
            percent: 60,
        },
    );
    assert_eq!(world.target_of_target_health(), None);
    assert_eq!(world.target().selected, selected);
}

#[test]
fn target_of_target_can_point_at_self_but_never_outlives_the_admission() {
    let mut world = admitted();
    world.select_target(Some(5));
    game(&mut world, hit_points(9, 50, 100));
    game(&mut world, WorldEvent::TargetOfTarget(Some(9)));
    assert_eq!(world.target_of_target_health(), Some(50));
    game(&mut world, WorldEvent::TargetOfTarget(Some(99)));
    assert_eq!(world.target_of_target_health(), None);
    game(&mut world, WorldEvent::TargetOfTarget(Some(9)));
    connection(&mut world, false, true);
    assert_eq!(world.target_of_target_health(), None);
    game(&mut world, entered(2));
    connection(&mut world, true, false);
    game(&mut world, hit_points(9, 70, 100));
    assert_eq!(world.target_of_target_health(), None);
}

#[test]
fn target_of_target_keeps_other_dialects_unshown() {
    for dialect in [crate::GameDialect::EqMac, crate::GameDialect::Rof2] {
        let mut world = ClientWorld::default();
        game(&mut world, entered_on(dialect, 1));
        connection(&mut world, true, false);
        game(&mut world, hit_points(9, 50, 100));
        assert!(
            game(&mut world, WorldEvent::TargetOfTarget(Some(9)))
                .unshown
                .is_some()
        );
        assert_eq!(world.target_of_target_health(), None);
    }
}

fn fighting_target() -> ClientWorld {
    let mut world = admitted();
    game(&mut world, WorldEvent::Spawns(vec![spawn(6), spawn(7)]));
    game(&mut world, target_changed(1, 0, 1, Some(5), true));
    game(
        &mut world,
        WorldEvent::HealthPercent {
            spawn_id: 6,
            percent: 97,
        },
    );
    game(&mut world, WorldEvent::TargetOfTarget(Some(6)));
    assert_eq!(world.target_of_target_health(), Some(97));
    world
}

#[test]
fn target_of_target_ends_when_the_selected_actor_leaves_or_dies() {
    for killed in [false, true] {
        let mut world = fighting_target();
        if killed {
            game(
                &mut world,
                WorldEvent::Death(Death {
                    spawn_id: 5,
                    killer_id: 6,
                    corpse_id: 5,
                    bind_zone_id: 0,
                    corpse_name: None,
                }),
            );
            assert_eq!(world.target().selected, None);
            assert_eq!(world.target_of_target_health(), None);
        }
        game(&mut world, WorldEvent::Despawn(5));
        assert_eq!(world.target().selected, None);
        assert_eq!(world.health(6), Some(97));
        assert_eq!(world.target_of_target_health(), None);
        // A report with no selection must not attach to a later choice.
        game(&mut world, WorldEvent::TargetOfTarget(Some(6)));
        assert_eq!(world.target_of_target_health(), None);
        world.select_target(Some(7));
        assert_eq!(world.target_of_target_health(), None);
        game(&mut world, WorldEvent::TargetOfTarget(Some(6)));
        assert_eq!(world.target_of_target_health(), Some(97));
    }
}

#[test]
fn target_of_target_never_follows_a_local_switch_or_reselection() {
    let mut world = fighting_target();
    world.select_target(Some(7));
    assert_eq!(world.target_of_target_health(), None);
    world.select_target(Some(5));
    assert_eq!(world.target_of_target_health(), None);
    game(&mut world, WorldEvent::TargetOfTarget(Some(6)));
    assert_eq!(world.target_of_target_health(), Some(97));
    world.select_target(None);
    assert_eq!(world.target_of_target_health(), None);
}

#[test]
fn target_of_target_follows_only_the_current_projection_and_incarnation() {
    let mut world = fighting_target();
    game(&mut world, target_changed(1, 0, 2, Some(5), true));
    assert!(game(&mut world, target_changed(1, 0, 1, None, true)).ignored());
    assert_eq!(world.target_of_target_health(), Some(97));
    game(&mut world, target_changed(1, 0, 3, Some(7), true));
    assert_eq!(world.target_of_target_health(), None);
    game(&mut world, target_changed(1, 0, 4, Some(5), true));
    assert_eq!(world.target_of_target_health(), None);
    game(&mut world, WorldEvent::TargetOfTarget(Some(6)));
    assert_eq!(world.target_of_target_health(), Some(97));
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    assert_eq!(world.target_of_target_health(), None);
    game(&mut world, target_changed(1, 0, 5, Some(5), true));
    assert_eq!(world.target_of_target_health(), None);
    game(&mut world, WorldEvent::TargetOfTarget(Some(6)));
    assert_eq!(world.target_of_target_health(), Some(97));
    game(&mut world, target_changed(1, 0, 6, None, true));
    assert_eq!(world.target_of_target_health(), None);
}

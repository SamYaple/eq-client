use super::*;
use eq_client_core::{ZoningAnswer, stamp::Admitted};
use std::{num::NonZeroU32, time::Duration};

#[test]
fn a_drowning_record_from_the_server_empties_air_while_the_head_is_under() {
    use crate::online::testing;
    use eq_client_core::{
        WorldEvent,
        combat::{Damage, DamageOutcome},
        qol::Settings,
    };

    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 5, testing::player(7));
    let mut qol = Settings::default();
    qol.set(Fix::IgnoreEnvironmentalDamage, false);
    let mut state = AirState::default();
    let start = Instant::now();
    let at = |millis| start + Duration::from_millis(millis);
    let wet = |_: &PlayerState| {
        (
            Some(Medium::Water),
            Ok((Sample::Submerged(NonZeroU32::new(5).unwrap()), Some(80))),
        )
    };
    let record = || {
        WorldEvent::Damage(Damage {
            target_id: 7,
            source_id: 0,
            kind: 251,
            spell_id: None,
            outcome: DamageOutcome::Hit(10),
            push: None,
        })
    };
    let observed = LiquidBasis::Observed;
    assert_eq!(
        state.advance(at(0), online.world(), &qol, 1, observed, wet),
        None
    );
    assert_eq!(state.breath.air().unwrap().remaining, 5);
    testing::news(&mut online, [record()]);
    assert_eq!(
        state.advance(at(500), online.world(), &qol, 1, observed, wet),
        None
    );
    assert_eq!(state.breath.air().unwrap().remaining, 0);
    // The next tick under is an empty one.
    assert_eq!(
        state.advance(at(1_001), online.world(), &qol, 1, observed, wet),
        Some(10)
    );
    // A record seen once empties once: air comes back above water, and
    // the same count under again leaves the fresh counter alone.
    let dry = |_: &PlayerState| (Some(Medium::Air), Ok((Sample::CanBreathe, None)));
    assert_eq!(
        state.advance(at(2_100), online.world(), &qol, 1, observed, dry),
        None
    );
    assert_eq!(
        state.advance(at(2_200), online.world(), &qol, 1, observed, wet),
        None
    );
    assert_eq!(state.breath.air().unwrap().remaining, 5);
}

#[test]
fn pending_move_cannot_sample_the_old_projection_or_refill_spent_air() {
    use crate::online::testing;
    use eq_client_core::qol::Settings;

    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 5, testing::player(7));
    let mut qol = Settings::default();
    qol.set(Fix::IgnoreEnvironmentalDamage, false);
    let mut state = AirState::default();
    let start = Instant::now();
    // The program's tick runs strictly more than a second apart.
    let at = |seconds: u64| start + Duration::from_millis(seconds * 1_001);
    let wet = |_: &PlayerState| {
        (
            Some(Medium::Water),
            Ok((Sample::Submerged(NonZeroU32::MIN), Some(80))),
        )
    };
    for seconds in [0, 1] {
        assert_eq!(
            state.advance(
                at(seconds),
                online.world(),
                &qol,
                1,
                LiquidBasis::Observed,
                wet
            ),
            None
        );
    }
    assert_eq!(state.breath.air().unwrap().remaining, 0);
    assert_eq!(
        state.advance(at(2), online.world(), &qol, 1, LiquidBasis::Pending, |_| {
            panic!("the worker may already have moved beyond this projection")
        }),
        None
    );
    assert_eq!(state.probe, Some((None, Err(Unavailable::MovementPending))));
    assert_eq!(
        state.advance(
            at(3),
            online.world(),
            &qol,
            1,
            LiquidBasis::Unconfirmed,
            |_| { panic!("an overdue move does not establish the current head medium") }
        ),
        None
    );
    assert_eq!(
        state.probe,
        Some((None, Err(Unavailable::MovementUnconfirmed)))
    );
    assert!(state.breath.air().is_none());
    // An actual settled observation uses the still-due tick and spent
    // reserve. Neither pending interval manufactured air or damage.
    assert_eq!(
        state.advance(at(4), online.world(), &qol, 1, LiquidBasis::Observed, wet),
        Some(10)
    );
    assert_eq!(state.breath.air().unwrap().remaining, 0);
    assert_eq!(
        state.advance(at(4), online.world(), &qol, 1, LiquidBasis::Observed, wet),
        None
    );
}

#[test]
fn missing_head_basis_is_reported_and_interrupts_air_without_damage() {
    use crate::online::testing;
    use eq_client_core::qol::Settings;

    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 5, testing::player(7));
    let mut state = AirState::default();
    let now = Instant::now();
    let wet = Sample::Submerged(NonZeroU32::MIN);
    state.observe(now, (5, 7), 1, wet, Some(80));
    state.observe(now + Duration::from_millis(1_001), (5, 7), 1, wet, Some(80));
    assert_eq!(state.breath.air().unwrap().remaining, 0);

    let mut qol = Settings::default();
    qol.set(Fix::IgnoreEnvironmentalDamage, false);
    let spells = SpellNames::default();
    let amount = state.advance(
        now + Duration::from_millis(2_002),
        online.world(),
        &qol,
        1,
        LiquidBasis::Observed,
        |player| observe_head(&online, None, &spells, player),
    );
    assert_eq!(amount, None);
    assert!(state.breath.air().is_none());
    assert_eq!(
        state.probe,
        Some((None, Err(Unavailable::MissingHeadBasis)))
    );
}

#[test]
fn gills_is_inert_where_the_session_withholds_gameplay_departures() {
    use crate::{online::testing, outbox::Needs};
    use eq_client_core::{WorldEvent, options::Toggle, qol::Settings};

    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            session_id: 5,
            capabilities: vec![Capability::EnvironmentalDamage],
            choices: Vec::new(),
            zone: "Example".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    let needs = Needs::of(Toggle::Qol(Fix::GillsForDays)).unwrap();
    assert!(!needs.offered(online.world()));
    let mut qol = Settings::default();
    qol.set(Fix::GillsForDays, true);
    let mut state = AirState::default();
    let start = Instant::now();
    let wet = |_: &PlayerState| {
        (
            Some(Medium::Water),
            Ok((Sample::Submerged(NonZeroU32::MIN), Some(80))),
        )
    };
    state.advance(start, online.world(), &qol, 1, LiquidBasis::Observed, wet);
    state.advance(
        start + Duration::from_millis(1_001),
        online.world(),
        &qol,
        1,
        LiquidBasis::Observed,
        wet,
    );
    // The counter ran: the setting changed nothing on this session.
    assert_eq!(state.breath.air().unwrap().remaining, 0);
}

#[test]
fn titanium_air_and_gills_work_without_a_liquid_wire_capability() {
    use crate::{online::testing, outbox::Needs};
    use eq_client_core::{WorldEvent, options::Toggle, qol::Settings};

    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            session_id: 5,
            capabilities: vec![
                Capability::EnvironmentalDamage,
                Capability::GameplayDepartures,
            ],
            choices: Vec::new(),
            zone: "Example".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    let needs = Needs::of(Toggle::Qol(Fix::GillsForDays)).unwrap();
    assert!(needs.offered(online.world()));
    assert!(!online.world().can(Capability::Drowning));
    let mut qol = Settings::default();
    let mut state = AirState::default();
    let start = Instant::now();
    let wet = |_: &PlayerState| {
        (
            Some(Medium::Water),
            Ok((Sample::Submerged(NonZeroU32::MIN), Some(80))),
        )
    };
    for seconds in [0, 1, 2] {
        assert_eq!(
            state.advance(
                start + Duration::from_millis(seconds * 1_001),
                online.world(),
                &qol,
                1,
                LiquidBasis::Observed,
                wet
            ),
            None
        );
    }
    assert_eq!(state.breath.air().unwrap().remaining, 0);
    qol.set(Fix::GillsForDays, true);
    state.advance(
        start,
        online.world(),
        &qol,
        1,
        LiquidBasis::Observed,
        |_| panic!("gills must skip sampling"),
    );
    assert!(state.breath.air().is_none());
    assert_eq!(state.probe, Some((None, Err(Unavailable::Gills))));
}

#[test]
fn the_fallback_follows_air_without_duplicating_a_native_gauge() {
    let mut app = crate::testing::app();
    app.add_systems(Update, fallback);
    let now = Instant::now();
    let visible = |app: &mut App| {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<Fallback>>()
            .iter(world)
            .count()
    };
    let sample = |app: &mut App, sample| {
        app.world_mut()
            .resource_mut::<State>()
            .air
            .breath
            .sample(now, sample, None);
        app.update();
    };
    let wet = Sample::Submerged(NonZeroU32::MIN);
    sample(&mut app, wet);
    assert_eq!(visible(&mut app), 1);
    app.world_mut().spawn(Fallback);
    app.world_mut().spawn(Fallback);
    sample(&mut app, wet);
    assert_eq!(visible(&mut app), 1);

    let native = app.world_mut().spawn(crate::skinned::NativeGauge).id();
    app.world_mut().spawn(Fallback);
    app.update();
    assert_eq!(visible(&mut app), 0);
    app.world_mut().entity_mut(native).despawn();
    sample(&mut app, wet);
    assert_eq!(visible(&mut app), 1);
    sample(&mut app, Sample::CanBreathe);
    assert_eq!(visible(&mut app), 0);
}

#[test]
fn placement_and_admission_changes_do_not_replay_drowning_ticks() {
    let mut state = AirState::default();
    let start = Instant::now();
    // The program's tick runs strictly more than a second apart.
    let at = |seconds: u64| start + Duration::from_millis(seconds * 1_001);
    let wet = Sample::Submerged(NonZeroU32::MIN);
    let admission = (1, 7);
    assert_eq!(state.observe(at(0), admission, 1, wet, Some(80)), None);
    assert_eq!(state.observe(at(1), admission, 1, wet, Some(80)), None);
    assert_eq!(state.breath.air().unwrap().remaining, 0);
    assert_eq!(state.observe(at(10), admission, 2, wet, Some(80)), None);
    assert_eq!(state.breath.air().unwrap().remaining, 0);
    assert_eq!(state.observe(at(11), admission, 2, wet, Some(80)), Some(10));
    assert_eq!(state.observe(at(13), (2, 7), 3, wet, Some(80)), None);
    assert_eq!(state.breath.air().unwrap().remaining, 1);
}

/// A Project 1999 session lists falls, drowning and lava heat among
/// its capabilities, as every Titanium session does. With Take
/// Environmental Damage off, neither the air counter nor the heat check
/// reports anything; turned on, both report, so the test is not empty.
#[test]
fn ignore_environmental_damage_withholds_drowning_and_lava_on_a_p99_session() {
    use crate::online::testing;
    use eq_client_assets::regions::{Liquid, ZoneRegions};
    use eq_client_core::{hazards::TitaniumEnvironment, inventory::InventoryUpdate};

    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.position.z = -1.0;
    player.titanium_environment = Some(TitaniumEnvironment {
        zone_id: 27,
        base_fire_resistance: 25,
        base_cold_resistance: 25,
        base_magic_resistance: 25,
        base_disease_resistance: 15,
        base_poison_resistance: 15,
        base_armor_class: 0,
        base_attack: 0,
        has_alternate_advancement: false,
    });
    testing::enter_with(
        &mut online,
        5,
        player,
        None,
        vec![
            Capability::Moving,
            Capability::Falling,
            Capability::Swimming,
            Capability::EnvironmentalDamage,
            Capability::Drowning,
            Capability::LavaHeat,
        ],
    );
    testing::inventory(&mut online, InventoryUpdate::Snapshot(Vec::new()));
    testing::buffs(&mut online, std::collections::BTreeMap::new());
    online.regions = ZoneRegions::test_liquid_surface(0.0, Liquid::Lava);
    let spells = crate::spellbook::SpellNames::default();
    let wet = |_: &PlayerState| {
        (
            Some(Medium::Water),
            Ok((Sample::Submerged(NonZeroU32::MIN), Some(80))),
        )
    };
    let start = Instant::now();
    // The program's tick runs strictly more than a second apart.
    let at = |seconds: u64| start + Duration::from_millis(seconds * 1_001);

    let mut qol = eq_client_core::qol::Settings::default();
    qol.set(Fix::IgnoreEnvironmentalDamage, true);
    let mut air = AirState::default();
    let mut heat = lava::Heat::default();
    for seconds in 0..5 {
        let now = at(seconds);
        let world = online.world();
        assert_eq!(
            air.advance(now, world, &qol, 1, LiquidBasis::Observed, wet),
            None
        );
        assert_eq!(
            heat.advance(now, &online, &qol, &spells, LiquidBasis::Observed),
            None
        );
    }

    qol.set(Fix::IgnoreEnvironmentalDamage, false);
    let mut drowned = false;
    let mut burned = false;
    for seconds in 5..10 {
        let now = at(seconds);
        drowned |= air
            .advance(now, online.world(), &qol, 1, LiquidBasis::Observed, wet)
            .is_some();
        burned |= heat
            .advance(now, &online, &qol, &spells, LiquidBasis::Observed)
            .is_some();
    }
    assert!(drowned && burned);
}

#[test]
fn environmental_prevention_leaves_air_running_but_gills_skip_sampling() {
    use crate::online::testing;
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 5, testing::player(7));
    let mut qol = eq_client_core::qol::Settings::default();
    let mut state = AirState::default();
    let start = Instant::now();
    // The program's tick runs strictly more than a second apart.
    let at = |seconds: u64| start + Duration::from_millis(seconds * 1_001);
    let wet = |_: &PlayerState| {
        (
            Some(Medium::Water),
            Ok((Sample::Submerged(NonZeroU32::MIN), Some(80))),
        )
    };
    qol.set(Fix::IgnoreEnvironmentalDamage, true);
    for seconds in [0, 1, 2] {
        assert_eq!(
            state.advance(
                at(seconds),
                online.world(),
                &qol,
                1,
                LiquidBasis::Observed,
                wet
            ),
            None
        );
    }
    assert_eq!(state.breath.air().unwrap().remaining, 0);
    qol.set(Fix::IgnoreEnvironmentalDamage, false);
    assert_eq!(
        state.advance(at(3), online.world(), &qol, 1, LiquidBasis::Observed, wet),
        Some(10)
    );

    testing::link(&mut online, eq_client_core::world::Link::Zoning);
    assert_eq!(
        state.advance(
            at(4),
            online.world(),
            &qol,
            2,
            LiquidBasis::Observed,
            |_| panic!("zoning must skip sampling")
        ),
        None
    );
    assert!(state.breath.air().is_none());
    testing::connect(&mut online, true);
    assert_eq!(
        state.advance(at(8), online.world(), &qol, 2, LiquidBasis::Observed, wet),
        None
    );
    assert_eq!(state.breath.air().unwrap().remaining, 0);

    qol.set(Fix::GillsForDays, true);
    assert_eq!(
        state.advance(
            at(9),
            online.world(),
            &qol,
            2,
            LiquidBasis::Observed,
            |_| panic!("gills must skip sampling")
        ),
        None
    );
    assert!(state.breath.air().is_none());
    qol.set(Fix::GillsForDays, false);
    assert_eq!(
        state.advance(at(10), online.world(), &qol, 2, LiquidBasis::Observed, wet),
        None
    );
    assert_eq!(state.breath.air().unwrap().remaining, 1);

    testing::news(
        &mut online,
        [eq_client_core::WorldEvent::ZoningAnswer(Admitted {
            session_id: 5,
            event: ZoningAnswer::DeathBind,
        })],
    );
    assert_eq!(
        state.advance(at(20), online.world(), &qol, 1, LiquidBasis::Observed, wet),
        None
    );
    assert!(state.breath.air().is_none());
}

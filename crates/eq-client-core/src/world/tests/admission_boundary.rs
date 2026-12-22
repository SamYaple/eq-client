use super::*;
use crate::boats::{ControlState, Vessel};
use eq_network_game::{
    boats::BoatAnswer, hazards::HazardAnswer, inspection::InspectionAnswer, popups::PopupAnswer,
    stamp::Admitted, vision::SightAnswer,
};
use std::time::Duration;

const VESSEL: Vessel = Vessel {
    spawn_id: 8,
    incarnation: 4,
};

/// One answer from each group whose answers said nothing of an earlier
/// admission's before the groups shared one check.
fn once_silent(session_id: u64) -> [WorldEvent; 5] {
    [
        WorldEvent::HazardAnswer(Admitted {
            session_id,
            event: HazardAnswer::LiquidRevision { revision: 9 },
        }),
        WorldEvent::PopupAnswer(Admitted {
            session_id,
            event: PopupAnswer::Closed { serial: 1 },
        }),
        WorldEvent::InspectionAnswer(Admitted {
            session_id,
            event: InspectionAnswer::Refused {
                reason: "too far away".into(),
            },
        }),
        WorldEvent::BoatAnswer(Admitted {
            session_id,
            event: BoatAnswer::ControlState {
                state: ControlState::Acquired(VESSEL),
            },
        }),
        WorldEvent::SightAnswer(Admitted {
            session_id,
            event: SightAnswer::Observer {
                sees_invisible: true,
            },
        }),
    ]
}

#[test]
fn an_earlier_admissions_answer_is_marked_ignored_in_every_group() {
    let mut world = admitted();
    for event in once_silent(0) {
        let changes = game(&mut world, event.clone());
        assert!(changes.ignored(), "{event:?}");
        assert!(changes.notices.is_empty(), "{event:?}");
    }
    assert_eq!(world.boat_control(), ControlState::Unknown);
    for event in once_silent(1) {
        assert!(!game(&mut world, event.clone()).ignored(), "{event:?}");
    }
    assert_eq!(world.boat_control(), ControlState::Acquired(VESSEL));
}

/// What applying `event` leaves for the session's gap file.
fn left(world: &mut ClientWorld, event: WorldEvent) -> Option<(&'static str, String)> {
    let update = WorldUpdate::Game(event);
    let changes = world.apply(&update, Instant::now(), &NoSpells);
    world
        .left(&update, &changes)
        .map(|(name, kind)| (name, kind.key()))
}

#[test]
fn news_dropped_in_the_wrong_phase_is_left_for_the_gap_file_with_its_reason() {
    let mut world = admitted();
    let popup = |session_id| once_silent(session_id)[1].clone();
    assert_eq!(left(&mut world, popup(1)), None);
    let late = "dropped:it was for an earlier zone entry, connection or list";
    assert_eq!(
        left(&mut world, popup(0)),
        Some(("PopupAnswer", late.to_owned()))
    );
    // News the client does not show yet is still counted as before.
    assert_eq!(
        left(&mut world, WorldEvent::Spun),
        Some(("Spun", "unshown".to_owned()))
    );
    let marquee = || {
        WorldEvent::Marquee(crate::Marquee {
            message_type: 0,
            priority: 510,
            fade_in: Duration::ZERO,
            fade_out: Duration::ZERO,
            duration: Duration::from_secs(1),
            text: "Tester says hello".into(),
        })
    };
    assert_eq!(left(&mut world, marquee()), None);
    game(
        &mut world,
        WorldEvent::ZoneTransfer(ZoneOffer {
            zone_id: 2,
            instance_id: 0,
            position: WorldPosition::default(),
            reason: 0,
            to_bind: false,
            solicited: true,
        }),
    );
    assert_eq!(
        left(&mut world, marquee()),
        Some(("Marquee", "dropped:it came during a zone change".to_owned()))
    );
    let mut world = admitted();
    connection(&mut world, false, false);
    // These said nothing of being dropped while disconnected.
    for event in &once_silent(1)[1..4] {
        let (_, kind) = left(&mut world, event.clone()).unwrap();
        assert_eq!(kind, "dropped:it came while not connected", "{event:?}");
    }
}

/// The gate that turns an answer away says why, whatever else is so by then:
/// one for an earlier entry is not told as the death it arrived after.
#[test]
fn a_late_answer_keeps_its_own_reason_after_a_death() {
    let mut world = admitted();
    connection(&mut world, true, false);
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
    assert!(world.is_dead());
    let late = game(&mut world, once_silent(0)[1].clone());
    assert_eq!(late.ignored, Some(Ignored::Earlier));
}

#[test]
fn news_ignored_as_the_original_does_leaves_no_gap() {
    let mut world = admitted();
    let between_strangers = WorldEvent::Damage(crate::combat::Damage {
        target_id: 901,
        source_id: 902,
        kind: 1,
        spell_id: None,
        outcome: crate::combat::DamageOutcome::Miss,
        push: None,
    });
    let changes = game(&mut world, between_strangers.clone());
    assert!(changes.ignored() && changes.damage.len() == 1);
    assert_eq!(left(&mut world, between_strangers), None);
}

/// TAKP and Quarm send every spawn's health in one packet, read as hit points
/// and a percent; the percent is used, so the hit points beside it are no
/// loss. Elsewhere another spawn's hit points come alone.
#[test]
fn another_spawns_paired_hit_points_leave_no_gap() {
    use crate::GameDialect::{EqMac, Rof2, Titanium};
    let another = |spawn_id| WorldEvent::HitPoints {
        spawn_id,
        current: 40,
        maximum: 100,
        items: eq_network_game::world::ItemHitPoints::LeftOutOfCurrent,
    };
    for (generation, paired) in [(Titanium, false), (EqMac, true), (Rof2, false)] {
        let mut world = admitted();
        world.carry_as(generation);
        let lost = Some(("HitPoints", "dropped:it was about another spawn".to_owned()));
        assert_eq!(
            left(&mut world, another(5)),
            if paired { None } else { lost },
            "{generation:?}"
        );
        // The original leaves these unsaid whatever the generation.
        let strangers = WorldEvent::Damage(crate::combat::Damage {
            target_id: 901,
            source_id: 902,
            kind: 1,
            spell_id: None,
            outcome: crate::combat::DamageOutcome::Miss,
            push: None,
        });
        assert_eq!(left(&mut world, strangers), None, "{generation:?}");
    }
}

#[test]
fn news_that_said_nothing_when_dropped_now_leaves_a_gap() {
    let mut world = admitted();
    connection(&mut world, false, false);
    let pet = WorldEvent::PetBuffs(crate::pets::PetBuffs {
        pet: 5,
        slots: Vec::new(),
    });
    for event in [WorldEvent::Ding, pet] {
        assert!(left(&mut world, event.clone()).is_some(), "{event:?}");
    }
}

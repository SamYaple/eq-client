use super::*;
use eq_network_game::{movement::MotionAnswer, stamp::Admitted};
use std::time::Duration;

fn casting_choice(world: &mut ClientWorld, enabled: bool, now: Instant) -> u64 {
    world
        .capabilities
        .push(crate::Capability::GameplayDepartures);
    let command = world.casting_options_request(enabled, now).unwrap();
    let crate::CastCommand::SetOptions { request_id, .. } = command else {
        panic!("absolute local casting preference");
    };
    world.casting_options_submitted(&command, now);
    request_id
}

fn casting_reply(session_id: u64, id: u64, enabled: bool) -> WorldEvent {
    WorldEvent::CastAnswer(Admitted {
        session_id,
        event: crate::CastAnswer::OptionsApplied {
            request_id: id,
            options: crate::CastingOptions {
                act_while_casting: enabled,
            },
        },
    })
}

#[test]
fn casting_courtesy_needs_a_matching_applied_choice_and_keeps_the_hard_guard() {
    let mut world = admitted();
    let now = Instant::now();
    world.casting.cast = Some((42, now, Duration::from_secs(10)));
    let original = world.casting.cast;
    assert!(world.casting().holds_courtesy());
    let id = casting_choice(&mut world, true, now);
    assert!(
        world.casting().holds_courtesy(),
        "queue admission is not application"
    );
    assert!(game(&mut world, casting_reply(99, id, true)).ignored());
    assert!(game(&mut world, casting_reply(1, id + 1, true)).ignored());
    assert!(world.casting().holds_courtesy());
    game(&mut world, casting_reply(1, id, true));
    assert!(!world.casting().holds_courtesy());
    assert!(world.casting().holds_actions());
    assert_eq!(world.casting.cast, original);
    world.casting.pending = Some(43);
    assert!(
        world.casting().holds_courtesy(),
        "unacknowledged cast stays independent"
    );
    world.casting.pending = None;
    let off = casting_choice(&mut world, false, now);
    assert!(
        world.casting().holds_courtesy(),
        "disable is conservative before feedback"
    );
    assert!(game(&mut world, casting_reply(1, id, true)).ignored());
    game(&mut world, casting_reply(1, off, false));
    assert!(world.casting().holds_courtesy());
    assert_eq!(world.casting.cast, original);
}

#[test]
fn refused_casting_choices_keep_prior_policy_and_late_or_replaced_replies_do_not_enable() {
    let mut world = admitted();
    let now = Instant::now();
    world.casting.cast = Some((42, now, Duration::from_secs(10)));
    let id = casting_choice(&mut world, true, now);
    game(&mut world, casting_reply(1, id, true));
    let off = casting_choice(&mut world, false, now);
    game(
        &mut world,
        WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: crate::CastAnswer::OptionsRefused {
                request_id: off,
                reason: "Refused".into(),
            },
        }),
    );
    assert_eq!(
        world.casting_options_result(),
        Some(&(off, Err("Refused".into())))
    );
    assert!(world.casting().holds_courtesy());
    assert!(world.casting_options_request(true, now).is_none());
    assert!(
        !world.casting().holds_courtesy(),
        "refusal retained the acknowledged on policy"
    );
    let off = casting_choice(&mut world, false, now);
    let later = now + Duration::from_secs(3);
    let command = world.casting_options_request(false, later).unwrap();
    world.casting_options_submitted(&command, later);
    assert!(game(&mut world, casting_reply(1, off, true)).ignored());
    assert!(world.casting().holds_courtesy());
    game(&mut world, entered(2));
    assert!(world.casting_options_result().is_none());
    assert!(game(&mut world, casting_reply(1, id, true)).ignored());
    world.casting.cast = Some((42, later, Duration::from_secs(10)));
    assert!(world.casting().holds_courtesy());
    assert!(world.casting_options_request(false, later).is_none());
}

#[test]
fn unexpected_casting_policy_is_not_an_enable_acknowledgement() {
    let mut world = admitted();
    let now = Instant::now();
    world.casting.cast = Some((42, now, Duration::from_secs(10)));
    let id = casting_choice(&mut world, true, now);
    game(&mut world, casting_reply(1, id, false));
    assert!(world.casting().holds_courtesy());
    let later = now + Duration::from_secs(2);
    let next = casting_choice(&mut world, true, later);
    assert!(next > id);
    assert!(game(&mut world, casting_reply(1, id, true)).ignored());
    game(&mut world, casting_reply(1, next, true));
    assert!(!world.casting().holds_courtesy());
}

#[test]
fn bandage_hotbuttons_never_gain_an_active_or_pending_cast_refusal() {
    use crate::bind_wound::BandageInput;
    for enabled in [false, true] {
        let mut world = admitted();
        world.carry_as(crate::GameDialect::Titanium);
        let now = Instant::now();
        if enabled {
            let id = casting_choice(&mut world, true, now);
            game(&mut world, casting_reply(1, id, true));
        }
        world.casting.cast = Some((42, now, Duration::from_secs(10)));
        world.casting.pending = Some(43);
        assert_eq!(
            world.bandage_input_refusal(BandageInput::Hotbutton, false),
            None
        );
        assert_eq!(
            world.bandage_input_refusal(BandageInput::SkillButton, false),
            None
        );
        assert_eq!(
            world.bandage_input_refusal(BandageInput::DoAbility, false),
            if enabled { None } else { Some(12938) }
        );
        assert_eq!(
            world.bandage_input_refusal(BandageInput::DoAbility, true),
            None
        );
    }
}

#[test]
fn casting_courtesy_cannot_change_the_matching_song_or_an_independent_pending_ask() {
    let mut world = admitted();
    let now = Instant::now();
    world.casting.cast = Some((42, now, Duration::from_secs(10)));
    world.casting.singing = Some(42);
    assert!(!world.casting().holds_courtesy());
    let id = casting_choice(&mut world, true, now);
    game(&mut world, casting_reply(1, id, true));
    assert!(!world.casting().holds_courtesy());
    world.casting.pending = Some(43);
    assert!(world.casting().holds_courtesy());
    world.casting.pending = None;
    world.casting.suspend_options();
    let command = world.casting_options_request(false, now).unwrap();
    assert!(matches!(
        command,
        crate::CastCommand::SetOptions {
            act_while_casting: false,
            ..
        }
    ));
    assert!(game(&mut world, casting_reply(1, id, true)).ignored());
}

#[test]
fn movement_policy_feedback_is_local_scoped_and_cannot_grant_speed() {
    let mut world = admitted();
    let options = crate::movement::MovementOptions {
        fly: true,
        ..Default::default()
    };
    assert!(
        game(
            &mut world,
            WorldEvent::MotionAnswer(Admitted {
                session_id: 99,
                event: MotionAnswer::OptionsApplied {
                    request_id: 2,
                    options
                }
            })
        )
        .ignored()
    );
    assert!(world.movement_options_result().is_none());
    game(
        &mut world,
        WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::OptionsApplied {
                request_id: 2,
                options,
            },
        }),
    );
    assert_eq!(world.movement_options_result(), Some(&(2, Ok(options))));
    assert!(world.motion().is_none());
    game(
        &mut world,
        WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::OptionsRefused {
                request_id: 3,
                reason: "Expired".into(),
            },
        }),
    );
    assert_eq!(
        world.movement_options_result(),
        Some(&(3, Err("Expired".into())))
    );
    game(&mut world, entered(2));
    assert!(world.movement_options_result().is_none());
}

#[test]
fn only_new_known_npc_deaths_naming_the_player_are_kill_candidates() {
    let mut world = admitted();
    let death = crate::Death {
        spawn_id: 5,
        killer_id: 9,
        corpse_id: 5,
        bind_zone_id: 0,
        corpse_name: None,
    };
    assert_eq!(
        game(&mut world, WorldEvent::Death(death.clone())).kills,
        [5]
    );
    assert_eq!(world.spawn(5).unwrap().state.kind, SpawnKind::NpcCorpse);
    assert_eq!(game(&mut world, WorldEvent::Death(death.clone())).kills, []);
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    let mut another = death.clone();
    another.killer_id = 8;
    assert_eq!(game(&mut world, WorldEvent::Death(another)).kills, []);
    let mut unseen = death;
    unseen.spawn_id = 77;
    assert_eq!(game(&mut world, WorldEvent::Death(unseen)).kills, []);
}

#[test]
fn received_damage_is_available_without_inventing_health_or_chat() {
    let mut world = admitted();
    let damage = crate::combat::Damage {
        source_id: 5,
        target_id: 77,
        kind: 1,
        spell_id: None,
        outcome: crate::combat::DamageOutcome::Hit(12),
        push: None,
    };
    let changes = game(&mut world, WorldEvent::Damage(damage));
    assert_eq!(changes.damage, [damage]);
    assert_eq!(changes.notices, []);
    assert_eq!(world.health(5), None);
    assert_eq!(world.health(77), None);
}

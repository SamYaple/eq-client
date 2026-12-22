use super::*;
use crate::{
    WorldEvent, WorldUpdate,
    world::{Link, NoSpells},
};

fn tell(world: &mut ClientWorld, update: &WorldUpdate) {
    world.apply(update, Instant::now(), &NoSpells);
}

#[test]
fn a_new_zone_session_turns_the_hosts_auto_attack_off_as_the_sessions_is() {
    let mut attack = AutoAttack::default();
    attack.follow_session(Some(1), true);
    attack.on = true;
    attack.follow_session(Some(1), true);
    assert!(attack.on());
    attack.follow_session(Some(2), true);
    assert!(!attack.on());
    attack.on = true;
    attack.follow_session(None, true);
    assert!(!attack.on());
    // Nothing was sent on, so no off is owed.
    assert!(!attack.off_unsent);
}

#[test]
fn a_reset_keeps_only_the_process_lifetime_tick_comparison() {
    assert!(AutoAttack::default().last_sent.is_none());
    let full = |last_sent| AutoAttack {
        on: true,
        idle: IdleSwings([1.0, 2.0]),
        session_id: Some(7),
        off_unsent: true,
        off_quiet: true,
        last_sent,
        intent: 2,
        seen_assists: 9,
        assisted: Some((30, Instant::now())),
    };
    for last_sent in [None, Some(false), Some(true)] {
        for reset in [
            Reset::Entered,
            Reset::Camped,
            Reset::Lost {
                ended: true,
                transferring: false,
            },
        ] {
            let mut attack = full(last_sent);
            attack.news(Some(reset), false);
            assert_eq!(
                attack,
                AutoAttack {
                    last_sent,
                    ..AutoAttack::default()
                }
            );
        }
        // The other resets leave it to the zone session.
        let mut attack = full(last_sent);
        let before = attack.clone();
        attack.news(Some(Reset::Zoning { to_bind: false }), false);
        attack.news(Some(Reset::Died), false);
        assert_eq!(attack, before);
    }
}

#[test]
fn the_last_toggle_outlives_the_session_and_the_next_login() {
    let mut world = ClientWorld::default();
    world.attack_sent(true);
    tell(&mut world, &WorldUpdate::Connection(Link::Ended));
    assert!(!world.attack().on());
    world.restart();
    assert_eq!(world.attack().last_sent, Some(true));
}

#[test]
fn news_that_ends_the_attack_leaves_an_off_to_send_once() {
    let mut world = ClientWorld::default();
    tell(&mut world, &WorldUpdate::Connection(Link::Connected));
    world.attack_sent(true);
    assert!(!world.attack_off_waits());
    world.select_target(Some(9));
    tell(&mut world, &WorldUpdate::Game(WorldEvent::Despawn(9)));
    assert!(!world.attack().on());
    assert!(world.attack_off_waits());
    assert!(!world.attack_off_left(), "it leaves without a line");
    assert!(!world.attack_off_waits());
    // Off already, the same news owes nothing.
    world.select_target(Some(9));
    tell(&mut world, &WorldUpdate::Game(WorldEvent::Despawn(9)));
    assert!(!world.attack_off_waits());
}

#[test]
fn a_weapon_swings_on_its_own_delay() {
    let mut swings = IdleSwings::default();
    // A 2.2 s primary and a 3.0 s secondary.
    let delays = [Some(2.2), Some(3.0)];
    assert_eq!(swings.advance(2.0, delays), 0);
    assert_eq!(swings.advance(0.5, delays), 1);
    assert_eq!(swings.advance(0.5, delays), 1);
    // A long frame says each hand's line once.
    assert_eq!(swings.advance(31.0, delays), 2);
    // A hand with nothing to swing starts again when it has.
    assert_eq!(swings.advance(1.0, [Some(2.2), None]), 0);
    assert!(swings.0[1].abs() < f32::EPSILON);
}

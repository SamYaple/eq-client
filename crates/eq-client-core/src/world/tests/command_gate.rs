//! Whether the session can take a command now, and the reason it can't.
use super::*;
use crate::{
    Capability, CastCommand, ClientCommand, Posture, PostureCommand, StepCommand,
    exchange::TradeCommand,
    outbox::{Ready, Refusal, check},
    settings::SettingCommand,
};
use eq_network_game::stamp::Stamp;

const READY: Ready = Ready {
    spell_data: true,
    cursor_drop_pending: false,
};

fn offering(capabilities: Vec<Capability>) -> ClientWorld {
    let mut world = ClientWorld::default();
    let mut event = entered(1);
    if let WorldEvent::Entered {
        capabilities: offered,
        ..
    } = &mut event
    {
        *offered = capabilities;
    }
    game(&mut world, event);
    connection(&mut world, true, false);
    world
}

fn cast() -> ClientCommand {
    ClientCommand::Casting(Stamp::now(1).on(CastCommand::Spell {
        request_id: 1,
        gem: 0,
        spell_id: 1,
        target_id: 7,
    }))
}

fn turn() -> ClientCommand {
    ClientCommand::Step(Stamp::now(1).on(StepCommand::Turn {
        heading: 0.0,
        update: eq_network_game::movement::HeadingUpdate::Rate,
    }))
}

/// A setting the session takes from a player who is dead or between zones.
fn preference(session_id: u64) -> ClientCommand {
    ClientCommand::Setting(Stamp::now(session_id).on(SettingCommand::ListPolls { enabled: true }))
}

fn capability(command: &ClientCommand) -> Capability {
    command.capability().unwrap()
}

#[test]
fn missing_spell_data_is_the_last_reason_a_cast_does_not_go() {
    let unready = Ready {
        spell_data: false,
        ..READY
    };
    let casting = vec![Capability::Casting];
    assert_eq!(
        check(&ClientWorld::default(), &cast(), unready),
        Err(Refusal::NotAdmitted)
    );
    let mut zoning = offering(casting.clone());
    zoning.apply(
        &WorldUpdate::Connection(Link::Zoning),
        Instant::now(),
        &NoSpells,
    );
    assert_eq!(check(&zoning, &cast(), unready), Err(Refusal::Away));
    assert_eq!(
        check(&offering(Vec::new()), &cast(), unready),
        Err(Refusal::Unavailable(Capability::Casting))
    );
    let world = offering(casting);
    assert_eq!(check(&world, &cast(), unready), Err(Refusal::SpellData));
    assert_eq!(check(&world, &cast(), READY), Ok(()));
}

#[test]
fn the_dead_send_only_their_own_admissions_preferences() {
    let offered = vec![Capability::Casting, capability(&preference(1))];
    let mut world = offering(offered);
    game(
        &mut world,
        WorldEvent::Death(Death {
            spawn_id: 9,
            killer_id: 5,
            corpse_id: 10,
            bind_zone_id: 2,
            corpse_name: None,
        }),
    );
    assert!(world.is_dead());
    assert_eq!(check(&world, &cast(), READY), Err(Refusal::Dead));
    assert_eq!(check(&world, &preference(1), READY), Ok(()));
    assert_eq!(check(&world, &preference(2), READY), Err(Refusal::Away));
}

#[test]
fn an_unconscious_player_neither_moves_nor_changes_posture() {
    let sit = ClientCommand::Posture(Stamp::now(1).on(PostureCommand::Set {
        spawn_id: 9,
        posture: Posture::Sitting,
    }));
    let mut world = offering(vec![
        capability(&turn()),
        capability(&sit),
        Capability::Casting,
    ]);
    assert_eq!(check(&world, &turn(), READY), Ok(()));
    game(&mut world, inventory(Vec::new()));
    game(&mut world, hit_points(9, 0, 150));
    assert!(world.is_unconscious());
    assert_eq!(check(&world, &turn(), READY), Err(Refusal::Unconscious));
    assert_eq!(check(&world, &sit, READY), Err(Refusal::Unconscious));
    assert_eq!(check(&world, &cast(), READY), Ok(()));
}

#[test]
fn a_drop_that_waits_holds_only_what_uses_the_cursor() {
    let offer = ClientCommand::Trade(Stamp::now(1).on(TradeCommand::Offer { with_id: 5 }));
    let world = offering(vec![capability(&offer), Capability::Casting]);
    let dropping = Ready {
        cursor_drop_pending: true,
        ..READY
    };
    assert_eq!(check(&world, &offer, READY), Ok(()));
    assert_eq!(
        check(&world, &offer, dropping),
        Err(Refusal::CursorDropPending)
    );
    assert_eq!(check(&world, &cast(), dropping), Ok(()));
}

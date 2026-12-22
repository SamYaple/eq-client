use super::*;
use crate::{
    WorldEvent,
    ground::{ContainerView, ObjectAnswer, ObjectUpdate},
    inventory::InventorySlot,
    stamp::Admitted,
    tradeskills::CombineUpdate,
    world::{
        changes::Ignored,
        tests::{admitted, entered, game},
    },
};

fn stands(world: &mut ClientWorld, session_id: u64, request: WaitedRequest, state: WaitState) {
    let news = WorldEvent::RequestWait(Admitted {
        session_id,
        event: RequestWait { request, state },
    });
    let earlier = (session_id != 1).then_some(Ignored::Earlier);
    assert_eq!(game(world, news).ignored, earlier);
}

fn opened(drop_id: u32) -> WorldEvent {
    WorldEvent::Objects(ObjectUpdate::Container(ContainerView {
        player_id: 9,
        drop_id,
        open: true,
        object_type: 15,
        icon: 0,
        name: String::new(),
    }))
}

#[test]
fn the_requests_stand_as_the_session_last_said_until_the_next_admission() {
    let mut world = admitted();
    assert_eq!(world.wait(WaitedRequest::Practice), WaitState::Settled);
    stands(&mut world, 1, WaitedRequest::Practice, WaitState::Waiting);
    stands(&mut world, 1, WaitedRequest::Ask, WaitState::Late);
    stands(&mut world, 0, WaitedRequest::Ask, WaitState::Waiting);
    assert_eq!(
        world.waits().collect::<Vec<_>>(),
        [
            (WaitedRequest::Practice, WaitState::Waiting),
            (WaitedRequest::Ask, WaitState::Late),
        ]
    );
    stands(&mut world, 1, WaitedRequest::Practice, WaitState::Settled);
    assert_eq!(world.wait(WaitedRequest::Practice), WaitState::Settled);
    game(&mut world, entered(2));
    assert_eq!(world.waits().count(), 0);
}

#[test]
fn an_unanswered_station_can_be_asked_again_and_a_late_answer_opens_it() {
    let opening = WaitedRequest::StationOpening;
    let mut world = admitted();
    world.ask_container(40);
    assert_eq!(world.pending_container_open(), Some(40));
    stands(&mut world, 1, opening, WaitState::Waiting);
    assert_eq!(world.pending_container_open(), Some(40));
    stands(&mut world, 1, opening, WaitState::Late);
    assert_eq!(world.pending_container_open(), None);
    // As the session follows it up.
    game(
        &mut world,
        WorldEvent::Objects(ObjectUpdate::Closed { drop_id: 40 }),
    );
    let told = game(
        &mut world,
        WorldEvent::ObjectAnswer(Admitted {
            session_id: 1,
            event: ObjectAnswer::Action {
                drop_id: 40,
                error: Some("The station has not answered.".into()),
            },
        }),
    );
    assert_eq!(told.notices.len(), 1);
    stands(&mut world, 1, opening, WaitState::Settled);
    game(&mut world, opened(40));
    assert_eq!(world.container().map(|view| view.drop_id), Some(40));

    // Asked again, it waits again, also before the session says so.
    world.close_container();
    world.ask_container(40);
    assert_eq!(world.pending_container_open(), Some(40));
    // The first request's end is no word on the second.
    stands(&mut world, 1, opening, WaitState::Settled);
    assert_eq!(world.pending_container_open(), Some(40));
    stands(&mut world, 1, opening, WaitState::Waiting);
    stands(&mut world, 1, opening, WaitState::Settled);
    assert_eq!(world.pending_container_open(), None);
    assert_eq!(game(&mut world, opened(40)).notices, []);
    assert!(world.container().is_none());
}

#[test]
fn an_unanswered_combine_ends_with_the_sessions_wait() {
    for state in [WaitState::Late, WaitState::Settled] {
        let mut world = admitted();
        game(
            &mut world,
            WorldEvent::Combine(CombineUpdate::Started(InventorySlot(25))),
        );
        stands(&mut world, 1, WaitedRequest::Combine, WaitState::Waiting);
        assert!(world.combining().is_some());
        stands(&mut world, 1, WaitedRequest::Combine, state);
        assert_eq!(world.combining(), None);
    }
}

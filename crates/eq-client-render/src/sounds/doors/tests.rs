use super::*;
use crate::online::{self, OnlineState, Updates, receive, testing};
use crate::real_clock::TestNow;
use eq_client_core::GameDialect;
use std::{
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

fn door(id: u8, kind: u8) -> Door {
    Door {
        id,
        model: "TEST".into(),
        position: eq_client_core::WorldPosition {
            x: 3.0,
            y: 4.0,
            z: 5.0,
            heading: 0.0,
        },
        incline: 0,
        size: 100,
        open_type: kind,
        state_at_spawn: 0,
        invert_state: 0,
        parameter: 32,
        action: None,
    }
}

struct Scene {
    app: App,
    sender: mpsc::Sender<WorldUpdate>,
    start: Instant,
}
impl Scene {
    fn new(dialect: GameDialect) -> Self {
        let (sender, rx) = mpsc::channel();
        let mut app = crate::testing::app();
        let mut state = OnlineState::new(true);
        testing::generation(&mut state, dialect);
        testing::admit(&mut state, 1, testing::player(7));
        let bank = eq_client_assets::sounds::SoundBank::open(
            &std::env::temp_dir(),
            eq_client_assets::sounds::SoundFiles {
                archive_stem: "synthetic_switch",
                folders: &[],
                numbers: "unused.txt",
            },
        )
        .unwrap();
        let start = Instant::now();
        app.insert_resource(state)
            .insert_resource(Updates(Mutex::new(Some(rx))))
            .insert_resource(TestNow(start))
            .insert_resource(crate::loading::Loading::waiting_for_gesture(true))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
            .init_resource::<Assets<StandardMaterial>>()
            .insert_resource(Sounds{
                bank:Some(Arc::new(Mutex::new(bank))),
                numbers:eq_client_assets::sounds::SoundNumbers::parse("135^wood_open.wav\n136^wood_close.wav\n173^bridge_move.wav\n174^bridge_stop.wav\n181^gate_move.wav\n182^gate_stop.wav\n185^lift.wav"),
                ..default()
            })
            .add_systems(Update,(receive,online::tick,tick).chain());
        Self { app, sender, start }
    }
    fn send(&self, news: DoorUpdate) {
        self.sender
            .send(WorldUpdate::Game(WorldEvent::Doors(news)))
            .unwrap();
    }
    fn frame(&mut self, millis: u64) -> Vec<String> {
        self.app
            .insert_resource(TestNow(self.start + Duration::from_millis(millis)));
        self.app.update();
        std::mem::take(&mut self.app.world_mut().resource_mut::<Sounds>().asked)
            .into_iter()
            .map(|cue| {
                assert_eq!(cue.acoustics.near.to_bits(), 5.0_f32.to_bits());
                assert_eq!(cue.acoustics.far.to_bits(), 80.0_f32.to_bits());
                assert!(cue.at.is_some());
                cue.name
            })
            .collect()
    }
}

#[test]
fn received_door_edges_preserve_order_and_local_return_plays_once() {
    let mut s = Scene::new(GameDialect::Titanium);
    s.send(DoorUpdate::Spawn(vec![door(7, 0)]));
    assert_eq!(s.frame(0), Vec::<String>::new());
    for action in [2, 2, 3, 2] {
        s.send(DoorUpdate::Move { id: 7, action });
    }
    assert_eq!(
        s.frame(10),
        ["wood_open.wav", "wood_close.wav", "wood_open.wav"]
    );
    assert_eq!(s.frame(11_000), ["wood_close.wav"]);
    assert_eq!(s.frame(12_000), Vec::<String>::new());
}

#[test]
fn a_retained_zone_during_link_loss_cannot_repopulate_or_sound_old_switches() {
    let mut s = Scene::new(GameDialect::Titanium);
    s.send(DoorUpdate::Spawn(vec![door(7, 0)]));
    s.send(DoorUpdate::Move { id: 7, action: 2 });
    assert_eq!(s.frame(0), ["wood_open.wav"]);
    s.sender
        .send(WorldUpdate::Connection(eq_client_core::world::Link::Zoning))
        .unwrap();
    assert_eq!(s.frame(100), Vec::<String>::new());
    assert_eq!(s.frame(11_000), Vec::<String>::new());
    assert!(
        !s.app
            .world()
            .resource::<Sounds>()
            .switches
            .0
            .contains_key(&7)
    );
}

#[test]
fn moving_drawbridge_and_portcullis_stop_at_their_independent_closed_endpoints() {
    let mut s = Scene::new(GameDialect::Titanium);
    s.send(DoorUpdate::Spawn(vec![door(1, 30), door(2, 60)]));
    for id in [1, 2] {
        s.send(DoorUpdate::Move { id, action: 2 });
    }
    assert_eq!(s.frame(0), ["bridge_move.wav", "gate_move.wav"]);
    assert_eq!(s.frame(1000), Vec::<String>::new());
    for id in [1, 2] {
        s.send(DoorUpdate::Move { id, action: 3 });
    }
    assert_eq!(s.frame(1000), ["bridge_move.wav", "gate_move.wav"]);
    assert_eq!(s.frame(1250), Vec::<String>::new());
    assert_eq!(s.frame(1750), ["bridge_stop.wav"]);
    assert_eq!(s.frame(2700), ["gate_stop.wav"]);
    assert_eq!(s.frame(2900), Vec::<String>::new());
}

#[test]
fn unknown_static_and_other_generations_are_quiet_and_removal_clears_state() {
    for dialect in [GameDialect::Titanium, GameDialect::EqMac, GameDialect::Rof2] {
        let mut s = Scene::new(dialect);
        s.send(DoorUpdate::Spawn(vec![
            door(5, 59),
            door(8, 155),
            door(u8::MAX, 0),
        ]));
        for id in [5, 8, 99, u8::MAX] {
            s.send(DoorUpdate::Move { id, action: 2 });
        }
        match dialect {
            GameDialect::Titanium => assert_eq!(s.frame(0), ["lift.wav"]),
            GameDialect::EqMac | GameDialect::Rof2 => assert_eq!(s.frame(0), Vec::<String>::new()),
        }
        s.send(DoorUpdate::RemoveAll);
        s.send(DoorUpdate::Move { id: 5, action: 3 });
        assert_eq!(s.frame(1000), Vec::<String>::new());
    }
}

#[test]
fn switch_table_keeps_mechanism_direction_and_isolated_stop_variants() {
    for (kind, start, end) in [
        (0, 135, 136),
        (5, 135, 136),
        (1, 176, 175),
        (7, 179, 178),
        (36, 135, 189),
        (15, 184, 183),
        (62, 184, 183),
        (80, 184, 183),
        (30, 173, 173),
        (40, 180, 180),
        (59, 185, 185),
        (76, 181, 181),
        (135, 119, 119),
    ] {
        assert_eq!((sample(kind, 2), sample(kind, 3)), (Some(start), Some(end)));
    }
    for (kind, start) in [(110, 172), (120, 187), (125, 188)] {
        assert_eq!((sample(kind, 2), sample(kind, 3)), (Some(start), None));
    }
    assert_eq!(sample(62, 0), Some(182));
    for kind in [0, 59, 80, 110, 120, 255] {
        assert_eq!(sample(kind, 0), None);
    }
}

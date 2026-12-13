use super::*;
use crate::trade::loot_range::Model;
use bevy::ecs::system::RunSystemOnce;
use eq_client_core::WorldPosition;

fn opened(
    metadata: &std::path::Path,
) -> (
    App,
    mpsc::Receiver<ClientCommand>,
    eq_client_core::inventory::InventoryItem,
) {
    let (mut app, queue) = app();
    let mut settings = app.world_mut().resource_mut::<crate::ViewerSettings>();
    settings.0.installed_client = eq_client_assets::ui::InstalledClient::Titanium;
    settings.0.eq_directory = Some(metadata.to_owned());
    testing::news(
        &mut online(&mut app),
        [WorldEvent::ZoneDescription(
            eq_network_game::zones::ZoneDescription {
                long_name: "Test".into(),
                zone_type: 0,
                gravity: 0.4,
                safe_point: [0.0; 3],
                max_z: 0.0,
                underworld: -1000.0,
                min_clip: 50.0,
                max_clip: 2000.0,
                experience_multiplier: 1.0,
                weather: default(),
                music: None,
                sky_lock: None,
                graveyard_minutes: None,
                classic_model_scale_flag: Some(0),
            },
        )],
    );
    online(&mut app).offer_trade(NPC);
    testing::news(
        &mut online(&mut app),
        [WorldEvent::Exchange(ExchangeUpdate::Opened {
            with: u32::from(NPC),
        })],
    );
    app.update();
    assert!(matches!(
        queue.try_recv().unwrap(),
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Move(_),
            ..
        })
    ));
    let mut item = crate::preview::items()
        .into_iter()
        .find(|i| i.slot == InventorySlot(13))
        .unwrap();
    item.slot = InventorySlot(3000);
    testing::inventory(
        &mut online(&mut app),
        InventoryUpdate::Snapshot(vec![item.clone()]),
    );
    (app, queue, item)
}

#[test]
fn walking_or_roaming_closes_give_once_and_waits_for_the_returned_item() {
    let metadata = std::env::temp_dir().join(format!("eq-give-range-{}", std::process::id()));
    std::fs::create_dir_all(metadata.join("Resources")).unwrap();
    std::fs::write(
        metadata.join("Resources/moddat.ini"),
        "[HUM]\nROffset=3.125\n",
    )
    .unwrap();
    for moving in [7, NPC] {
        let (mut app, queue, mut item) = opened(&metadata);
        let move_to = |app: &mut App, x| {
            testing::news(
                &mut online(app),
                [WorldEvent::Position {
                    spawn_id: moving,
                    position: WorldPosition {
                        x,
                        ..WorldPosition::default()
                    },
                    velocity: [0.0; 3],
                    forward: 0.0,
                    turn: 0.0,
                }],
            );
        };
        // Keep the fixed partner at the origin, regardless of the test fixture's starting pose.
        testing::news(
            &mut online(&mut app),
            [WorldEvent::Position {
                spawn_id: 7,
                position: WorldPosition::default(),
                velocity: [0.0; 3],
                forward: 0.0,
                turn: 0.0,
            }],
        );
        let revision = online(&mut app).world().spawn(NPC).unwrap().revision;
        app.world_mut()
            .spawn(Model::new(NPC, revision, Some(0), "HUM", 1.2));
        move_to(&mut app, 23.75);
        app.world_mut().run_system_once(close_distant).unwrap();
        assert!(queue.try_recv().is_err());
        assert!(online(&mut app).world().exchange().is_some());
        move_to(&mut app, 24.0);
        app.world_mut().run_system_once(close_distant).unwrap();
        app.update();
        assert!(matches!(
            queue.try_recv().unwrap(),
            ClientCommand::Trade(Stamped {
                stamp: Stamp { session_id: 1, .. },
                command: TradeCommand::Cancel
            })
        ));
        assert!(!app.world().resource::<Shown>().is_open(WindowId::Give));
        app.world_mut().run_system_once(close_distant).unwrap();
        assert!(queue.try_recv().is_err());
        assert!(
            !online(&mut app)
                .world()
                .inventory()
                .items()
                .contains_key(&InventorySlot::CURSOR)
        );
        testing::inventory(&mut online(&mut app), InventoryUpdate::TradeEmptied);
        item.slot = InventorySlot::CURSOR;
        testing::inventory(
            &mut online(&mut app),
            InventoryUpdate::Cursor(vec![item.clone()]),
        );
        assert_eq!(
            online(&mut app)
                .world()
                .inventory()
                .items()
                .get(&InventorySlot::CURSOR),
            Some(&item)
        );
    }
    std::fs::remove_file(metadata.join("Resources/moddat.ini")).unwrap();
    std::fs::remove_dir(metadata.join("Resources")).unwrap();
    std::fs::remove_dir(metadata).unwrap();
}

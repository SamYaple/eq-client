use eq_client_core::{
    items::ItemCommand,
    stamp::{Stamp, Stamped},
};

use super::*;
use bevy::ecs::system::RunSystemOnce;
use eq_client_core::inspection::{Equipment, Inspection};

#[test]
fn a_titanium_character_without_a_settings_file_sends_an_empty_inspect_note() {
    let mut app = crate::testing::app();
    let (tx, rx) = std::sync::mpsc::sync_channel(3);
    app.insert_resource(Outbox::new(Some(tx)))
        .init_resource::<crate::profile_files::Profile>()
        .add_systems(Update, (crate::profile_files::follow, note::sync).chain());
    let player = crate::online::testing::player(7);
    crate::online::testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        5,
        player,
    );
    app.update();
    assert!(matches!(rx.try_recv(), Ok(ClientCommand::Inspect(Stamped {
        stamp: Stamp { session_id: 5, .. },
        command: InspectCommand::SetNote { note: Some(text) },
    })) if text.is_empty()));
    app.update();
    assert!(rx.try_recv().is_err());
}

fn receive_self_inspection(app: &mut App) {
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    let player = crate::online::testing::player(7);
    let name = player.name.clone();
    crate::online::testing::admit(&mut online, 5, player);
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::PlayerInspection(
            PlayerInspection {
                session_id: 5,
                name,
                report: Inspection {
                    recipient_id: 7,
                    player_id: 7,
                    text: "Synthetic inspection note".into(),
                    equipment: vec![
                        Equipment {
                            name: "Test charm".into(),
                            icon: None,
                        },
                        Equipment {
                            name: "Test earring".into(),
                            icon: Some(500),
                        },
                    ],
                },
            },
        )],
    );
}

#[test]
fn another_players_inspect_message_is_read_only() {
    let mut app = crate::testing::app();
    app.add_systems(Update, present);
    receive_self_inspection(&mut app);
    app.update();
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    let mut remote = crate::online::testing::pet(9, 0);
    remote.kind = SpawnKind::Player;
    let name = remote.name.clone();
    crate::online::testing::spawn_entry(&mut online, 9, remote);
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::PlayerInspection(
            PlayerInspection {
                session_id: 5,
                name,
                report: Inspection {
                    recipient_id: 7,
                    player_id: 9,
                    equipment: Vec::new(),
                    text: "Their message".into(),
                },
            },
        )],
    );
    app.update();
    let world = app.world_mut();
    assert_eq!(world.query::<&note::Field>().iter(world).count(), 0);
    assert!(
        world
            .query::<&Text>()
            .iter(world)
            .any(|line| line.0 == "Their message")
    );
}

#[test]
fn closing_self_inspection_publishes_the_edited_message_once() {
    let mut app = crate::testing::app();
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    app.insert_resource(Outbox::new(Some(tx)))
        .init_resource::<crate::profile_files::Profile>()
        .add_systems(
            Update,
            (crate::profile_files::follow, note::sync, present).chain(),
        );
    receive_self_inspection(&mut app);
    app.update();
    let initial = rx.try_recv().unwrap();
    assert!(matches!(
        initial,
        ClientCommand::Inspect(Stamped {
            command: InspectCommand::SetNote { note: Some(_) },
            ..
        })
    ));
    let world = app.world_mut();
    world
        .query_filtered::<&mut bevy::text::EditableText, With<note::Field>>()
        .single_mut(world)
        .unwrap()
        .editor_mut()
        .set_text("Updated");
    app.update();
    assert!(rx.try_recv().is_err());
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::PlayerInspection);
    app.update();
    assert!(matches!(rx.try_recv(), Ok(ClientCommand::Inspect(Stamped {
        stamp: Stamp { session_id: 5, .. },
        command: InspectCommand::SetNote {note: Some(value)},
    })) if value == "Updated"));
    app.update();
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_received_player_report_draws_its_contents_above_an_overlapping_item_window() {
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some("synthetic-no-files".into());
    let icon = crate::sheets::testing::sheet(
        &mut app,
        "dragitem1.tga",
        image::RgbaImage::from_pixel(240, 240, image::Rgba([12, 34, 56, 255])),
    );
    crate::sheets::testing::definitions(
        &mut app,
        "<XML><Ui2DAnimation item=\"A_DragItem\">\
            <Grid>true</Grid><CellWidth>40</CellWidth><CellHeight>40</CellHeight>\
            <Frames><Texture>dragitem1.tga</Texture><Size><CX>240</CX><CY>240</CY></Size></Frames>\
            </Ui2DAnimation></XML>",
    );
    // Match the production order. A report arriving in Present needs to
    // raise above an item window already stacked by Route.
    app.add_systems(
        Update,
        (windows::restack, present, windows::restack_popups).chain(),
    );
    let item = app
        .world_mut()
        .run_system_once(|mut commands: Commands| {
            windows::frame(&mut commands, WindowId::Item, Node::default())
        })
        .unwrap();
    let item_layout = app.world_mut().get_mut::<Node>(item).unwrap().into_inner();
    item_layout.left = px(0);
    item_layout.top = px(80);
    item_layout.margin = UiRect::ZERO;
    item_layout.width = px(397);
    item_layout.height = px(190);
    app.world_mut()
        .resource_mut::<Stack>()
        .raise(WindowId::Item);
    app.update();
    receive_self_inspection(&mut app);
    app.update();

    let world = app.world_mut();
    let body = world
        .query_filtered::<Entity, With<ScrollBody>>()
        .single(world)
        .unwrap();
    let panel = world.get::<ChildOf>(body).unwrap().parent();
    assert_eq!(
        world.get::<WindowId>(panel),
        Some(&WindowId::PlayerInspection)
    );
    let player = world.get::<Node>(panel).unwrap();
    let item_node = world.get::<Node>(item).unwrap();
    assert_eq!((player.left, player.top), (px(125), px(105)));
    assert_eq!((item_node.width, item_node.height), (px(397), px(190)));
    assert!(
        world.get::<GlobalZIndex>(panel).unwrap().0 > world.get::<GlobalZIndex>(item).unwrap().0
    );
    assert!(
        world.get::<GlobalZIndex>(panel).unwrap().0
            < WindowId::ServerDialog.describe().layer.base()
    );
    let rows = world.get::<Children>(body).unwrap();
    let [note, first, second] = &rows[..] else {
        panic!("expected the note followed by two received rows");
    };
    assert_eq!(
        world
            .get::<bevy::text::EditableText>(*note)
            .unwrap()
            .value()
            .to_string(),
        "Synthetic inspection note"
    );
    let row_text = |row| {
        let children = world.get::<Children>(row).unwrap();
        children[..]
            .iter()
            .find_map(|child| world.get::<Text>(*child))
            .unwrap()
            .0
            .as_str()
    };
    assert_eq!(row_text(*first), "Charm  ·  Test charm");
    assert_eq!(row_text(*second), "Left ear  ·  Test earring");
    let mut images = world.query::<&ImageNode>();
    let images: Vec<_> = images.iter(world).collect();
    let [image] = images.as_slice() else {
        panic!("only the row with a received icon should draw one");
    };
    assert_eq!(image.image, icon);

    // Escape dismisses the front inspector and leaves the item window open.
    *world.resource_mut::<crate::escape::Escape>() =
        crate::escape::Escape::Close(WindowId::PlayerInspection);
    app.update();
    assert!(app.world().get_entity(panel).is_err());
    assert_ne!(
        app.world().get::<Node>(item).unwrap().display,
        Display::None
    );
}

#[test]
fn a_new_item_selection_and_received_detail_each_raise_the_open_item_window() {
    use crate::items;
    let mut app = crate::testing::app();
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    app.insert_resource(Outbox::new(Some(sender))).add_systems(
        Update,
        (
            windows::raise_opened,
            windows::restack,
            items::input,
            items::raise,
            present,
            windows::restack_popups,
            items::update,
        )
            .chain(),
    );
    app.world_mut()
        .run_system_once(|mut commands: Commands| items::spawn(&mut commands))
        .unwrap();
    app.world_mut()
        .resource_mut::<items::ItemState>()
        .open_received(crate::preview::items()[0].details.clone());
    app.update();
    receive_self_inspection(&mut app);
    app.update();

    let world = app.world_mut();
    let item = world
        .query_filtered::<Entity, With<items::ItemPanel>>()
        .single(world)
        .unwrap();
    let body = world
        .query_filtered::<Entity, With<ScrollBody>>()
        .single(world)
        .unwrap();
    let player = world.get::<ChildOf>(body).unwrap().parent();
    let z = |app: &App, entity| app.world().get::<GlobalZIndex>(entity).unwrap().0;
    assert!(z(&app, player) > z(&app, item));
    assert_ne!(
        app.world().get::<Node>(item).unwrap().display,
        Display::None
    );

    app.world_mut()
        .run_system_once(
            |mut state: ResMut<items::ItemState>,
             online: Res<OnlineState>,
             outbox: ResMut<Outbox>| {
                let link = eq_client_core::ItemLink {
                    body: format!("00002A{}1234ABCD", "0".repeat(31)),
                    item_id: 42,
                    text: "New linked item".into(),
                    start: 0,
                    end: 0,
                    text_start: 0,
                    text_end: 15,
                };
                state
                    .inspect_link(&link, &online, &outbox, Instant::now())
                    .unwrap();
            },
        )
        .unwrap();
    assert!(matches!(
        receiver.try_recv().unwrap(),
        eq_client_core::ClientCommand::Item(Stamped {
            stamp: Stamp { session_id: 5, .. },
            command: ItemCommand::InspectLink { .. }
        })
    ));
    app.update();
    assert!(z(&app, item) > z(&app, player));

    app.world_mut()
        .resource_mut::<Stack>()
        .raise(WindowId::PlayerInspection);
    app.update();
    assert!(z(&app, player) > z(&app, item));
    let mut details = crate::preview::items()[0].details.clone();
    details.id = 42;
    details.name = "Received linked item".into();
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::ItemDetails(Box::new(details))],
    );
    app.update();
    assert!(z(&app, item) > z(&app, player));
    assert!(z(&app, item) < WindowId::ServerDialog.describe().layer.base());
    let world = app.world_mut();
    let mut text = world.query_filtered::<&Text, With<items::ItemText>>();
    assert!(
        text.single(world)
            .unwrap()
            .0
            .starts_with("Received linked item")
    );
}

#[test]
fn escape_on_a_received_server_dialog_only_dismisses_the_displayed_offer() {
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_core::popups::Popup;
    let mut app = crate::testing::app();
    let (queue, received) = std::sync::mpsc::sync_channel(2);
    app.insert_resource(Outbox::new(Some(queue)))
        .add_systems(Update, present);
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    crate::online::testing::admit(&mut online, 5, crate::online::testing::player(7));
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::PopupOpened(PopupOffer {
            session_id: 5,
            serial: 9,
            expires_at: None,
            popup: Popup {
                title: "Entity Info".into(),
                text: "Information".into(),
                buttons: 1,
                duration: None,
                popup_id: 10,
                negative_id: 11,
                timeout_id: 0,
            },
        })],
    );
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.world_mut()
        .run_system_once(crate::escape_route::route)
        .unwrap();
    assert_eq!(
        *app.world().resource::<crate::escape::Escape>(),
        crate::escape::Escape::Close(WindowId::ServerDialog)
    );
    app.world_mut().run_system_once(buttons).unwrap();
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Answer(Stamped {
            stamp: Stamp { session_id: 5, .. },
            command: AnswerCommand::Popup {
                serial: 9,
                action: PopupAction::Dismiss
            }
        }))
    ));
    assert!(received.try_recv().is_err());
}

#[test]
fn a_received_popup_presents_colored_grid_cells_and_scoped_controls() {
    use eq_client_core::popups::Popup;
    let mut app = crate::testing::app();
    app.add_systems(Update, present);
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    crate::online::testing::admit(&mut online, 5, crate::online::testing::player(7));
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::PopupOpened(PopupOffer {
            session_id: 5,
            serial: 9,
            expires_at: None,
            popup: Popup {
                title: "Entity Info".into(),
                text: "<c \"#FFFF66\">Stats</c><br><table><tbody><tr><td>Name</td><td>A test NPC</td></tr></tbody></table>".into(),
                buttons: 1,
                duration: None,
                popup_id: 10,
                negative_id: 0,
                timeout_id: 0,
            },
        })],
    );
    app.update();
    let world = app.world_mut();
    let body = world
        .query_filtered::<Entity, With<ScrollBody>>()
        .single(world)
        .unwrap();
    assert_eq!(
        world.get::<Node>(body).unwrap().overflow,
        Overflow::scroll_y()
    );
    assert!(world.get::<windows::pointer::TakesWheel>(body).is_some());
    let panel = world.get::<ChildOf>(body).unwrap().parent();
    assert_eq!(world.get::<WindowId>(panel), Some(&WindowId::ServerDialog));
    let grids = world
        .query::<(Entity, &Node)>()
        .iter(world)
        .filter(|(_, node)| node.display == Display::Grid)
        .map(|(entity, node)| (entity, node.grid_template_columns.len()))
        .collect::<Vec<_>>();
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0].1, 2);
    assert_eq!(world.get::<ChildOf>(grids[0].0).unwrap().parent(), body);
    let spans = world
        .query::<(&TextSpan, &TextColor)>()
        .iter(world)
        .map(|(text, color)| (text.0.clone(), color.0))
        .collect::<Vec<_>>();
    assert!(spans.contains(&("Stats".into(), Color::srgb_u8(255, 255, 102))));
    assert!(spans.contains(&("A test NPC".into(), Color::srgb_u8(255, 255, 255))));
    assert!(spans.iter().all(|(text, _)| !text.contains("tbody")));
    for parent in world
        .query_filtered::<&ChildOf, With<TextSpan>>()
        .iter(world)
    {
        let node = world.get::<Node>(parent.parent()).unwrap();
        assert_eq!((node.width, node.min_width), (percent(100), px(0)));
        assert_eq!(
            world.get::<TextLayout>(parent.parent()).unwrap().linebreak,
            LineBreak::WordOrCharacter
        );
    }
    assert_eq!(world.query::<&DialogButton>().iter(world).count(), 3);
    assert!(
        world
            .query::<&DialogButton>()
            .iter(world)
            .all(|button| (button.admission, button.serial) == (5, 9))
    );
    // Presenting the same offer again must retain its body and controls.
    app.update();
    let world = app.world_mut();
    assert_eq!(
        world
            .query_filtered::<Entity, With<ScrollBody>>()
            .single(world)
            .unwrap(),
        body
    );
    assert_eq!(world.query::<&DialogButton>().iter(world).count(), 3);
}

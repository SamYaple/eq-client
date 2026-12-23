//! Production skin tree, role changes and CPU layout; no GPU or live-server claim.
use super::*;
use crate::raid::{RaidList, RaidRow};

pub(super) fn xml() -> String {
    XML.replace(
        "<Page item=\"Notes\">",
        r#"<STMLbox item="Viewer"><ScreenID>MOTDViewer</ScreenID><Size><CX>180</CX><CY>40</CY></Size></STMLbox>
<Listbox item="NotesList"><ScreenID>RAID_NoteList</ScreenID><Location><Y>145</Y></Location><Size><CX>390</CX><CY>70</CY></Size><Columns><Width>30</Width><Heading>Grp</Heading></Columns><Columns><Width>100</Width><Heading>Player Name</Heading></Columns><Columns><Width>250</Width><Heading>Note</Heading></Columns></Listbox>
<Listbox item="Roster"><ScreenID>RAID_PlayerList</ScreenID><Size><CX>390</CX><CY>70</CY></Size><Columns><Width>30</Width></Columns><Columns><Width>100</Width></Columns><Columns><Width>35</Width></Columns><Columns><Width>90</Width></Columns><Columns><Width>40</Width></Columns><Columns><Width>70</Width></Columns></Listbox>
<Page item="Notes">"#,
    )
    .replace("<Pieces>Motd</Pieces>", "<Pieces>Viewer</Pieces><Pieces>NotesList</Pieces><Pieces>Motd</Pieces>")
    .replace("<Pieces>Options</Pieces>", "<Pieces>Options</Pieces><Pieces>Roster</Pieces>")
}

pub(super) fn prepare(app: &mut App) {
    app.add_systems(
        Update,
        (
            crate::raid::buttons.in_set(crate::Slot::Buttons),
            crate::raid::fill.in_set(crate::Slot::Fill),
            crate::readouts::show.in_set(crate::Stage::Present),
        ),
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [
            WorldEvent::Raid(RaidUpdate::Listed(RaidMember {
                name: "Grouped".into(),
                group: Some(2),
                class: 1,
                level: 20,
                group_leader: false,
            })),
            WorldEvent::Raid(RaidUpdate::Motd {
                text: "Received MOTD".into(),
            }),
            WorldEvent::Raid(RaidUpdate::Note {
                name: "Friend".into(),
                text: "Pull left".into(),
            }),
            WorldEvent::Raid(RaidUpdate::Note {
                name: "Grouped".into(),
                text: "Wait here".into(),
            }),
        ],
    );
    app.update();
    layout(app);
    app.update();
}

// Same headless Bevy layout stages used by the skin perimeter controls.
fn layout(app: &mut App) {
    use bevy::{
        app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin},
        camera::{ComputedCameraValues, RenderTargetInfo},
        ui::{ui_layout_system, ui_surface::UiSurface, update::propagate_ui_target_cameras},
    };
    app.add_plugins((
        TaskPoolPlugin::default(),
        bevy::camera::visibility::VisibilityPlugin,
    ))
    .init_resource::<Assets<Mesh>>()
    .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
    .add_plugins(HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(
        PostUpdate,
    ))
    .add_plugins(HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(
        PostUpdate,
    ))
    .init_resource::<UiSurface>()
    .init_resource::<bevy::text::RemSize>()
    .init_resource::<bevy::text::TextPipeline>()
    .init_resource::<bevy::text::FontCx>()
    .init_resource::<bevy::text::ScaleCx>()
    .insert_resource(UiScale(1.0))
    .add_systems(
        PostUpdate,
        (propagate_ui_target_cameras, ui_layout_system).chain(),
    )
    .configure_sets(
        PostUpdate,
        PropagateSet::<ComputedUiTargetCamera>::default()
            .after(propagate_ui_target_cameras)
            .before(ui_layout_system),
    )
    .configure_sets(
        PostUpdate,
        PropagateSet::<ComputedUiRenderTargetInfo>::default()
            .after(propagate_ui_target_cameras)
            .before(ui_layout_system),
    );
    app.world_mut().spawn((
        Camera2d,
        Camera {
            computed: ComputedCameraValues {
                target_info: Some(RenderTargetInfo {
                    physical_size: UVec2::new(1024, 768),
                    scale_factor: 1.0,
                }),
                ..default()
            },
            ..default()
        },
    ));
}

pub(super) fn page(app: &mut App, index: usize) {
    let tab = app
        .world_mut()
        .query::<(Entity, &SkinTab)>()
        .iter(app.world())
        .find_map(|(entity, tab)| {
            (tab.window == WindowId::Raid && tab.depth == 0 && tab.index == index).then_some(entity)
        })
        .unwrap();
    click(app, tab);
}

pub(super) fn visible(world: &World, mut entity: Entity) -> bool {
    loop {
        if world
            .get::<Node>(entity)
            .is_some_and(|node| node.display == Display::None)
        {
            return false;
        }
        let Some(parent) = world.get::<ChildOf>(entity) else {
            return true;
        };
        entity = parent.parent();
    }
}

pub(super) fn surfaces(app: &mut App, expected: Option<details::MotdSurface>) {
    let drawn: Vec<_> = app
        .world_mut()
        .query::<(Entity, &details::MotdSurface)>()
        .iter(app.world())
        .filter(|(entity, _)| visible(app.world(), *entity))
        .map(|(_, surface)| *surface)
        .collect();
    assert_eq!(drawn.len(), usize::from(expected.is_some()));
    if let Some(expected) = expected {
        assert_eq!(drawn, [expected]);
    }
}

pub(super) fn leader(app: &mut App, name: &str) {
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Raid(RaidUpdate::Leader { name: name.into() })],
    );
    app.update();
}

fn motd_cycle(app: &mut App, receiver: &mpsc::Receiver<ClientCommand>, notes: usize) {
    page(app, notes);
    surfaces(app, Some(details::MotdSurface::Editor));
    let editor = named(app, WindowId::Raid, "MOTDInput");
    click(app, editor);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(editor));
    assert_eq!(draft(app, 1, None), Ok(()));
    let update = named(app, WindowId::Raid, "UpdateMOTDButton");
    click(app, update);
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Raid(Stamped { command: RaidCommand::SetMotd { text }, .. })) if text == "New raid text")
    );
    leader(app, "Friend");
    surfaces(app, Some(details::MotdSurface::Viewer));
    assert_eq!(app.world().resource::<InputFocus>().get(), None);
    let text = app
        .world_mut()
        .query_filtered::<&Text, With<details::Viewer>>()
        .single(app.world())
        .unwrap();
    assert_eq!(text.0, "Received MOTD");
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Raid(RaidUpdate::Motd {
            text: "Later received MOTD".into(),
        })],
    );
    app.update();
    assert_eq!(
        app.world_mut()
            .query_filtered::<&Text, With<details::Viewer>>()
            .single(app.world())
            .unwrap()
            .0,
        "Later received MOTD"
    );
    surfaces(app, Some(details::MotdSurface::Viewer));
    assert!(draft(app, 1, None).is_err());
    click(app, update);
    assert!(receiver.try_recv().is_err());
    page(app, 1 - notes);
    surfaces(app, None);
    leader(app, "Example");
    surfaces(app, None);
    page(app, notes);
    surfaces(app, Some(details::MotdSurface::Editor));
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::Raid);
    app.update();
    surfaces(app, None);
    app.world_mut().resource_mut::<Shown>().open(WindowId::Raid);
    app.update();
    app.update();
    page(app, notes);
    surfaces(app, Some(details::MotdSurface::Editor));
    assert!(receiver.try_recv().is_err());
}

fn cells(app: &mut App, list: RaidList, index: usize, words: &[&str], widths: &[f32]) -> Entity {
    let row = app
        .world_mut()
        .query::<(Entity, &RaidRow)>()
        .iter(app.world())
        .find_map(|(entity, row)| (row.list == list && row.index == index).then_some(entity))
        .unwrap();
    let children = app.world().get::<Children>(row).unwrap();
    assert_eq!(children.len(), words.len());
    let mut x: Option<f32> = None;
    for ((child, expected), width) in children.iter().zip(words).zip(widths) {
        assert_eq!(crate::list_cells::words(app.world(), child), *expected);
        assert_eq!(app.world().get::<Node>(child).unwrap().width, px(*width));
        let measured = app.world().get::<ComputedNode>(child).unwrap().size().x;
        assert!((measured - width).abs() < 0.01);
        let center =
            bevy::math::Affine2::from(*app.world().get::<UiGlobalTransform>(child).unwrap())
                .translation
                .x;
        let left = center - measured * 0.5;
        if let Some(expected) = x {
            assert!((left - expected).abs() < 0.01);
        }
        x = Some(left + width);
    }
    row
}

fn notes_and_roster(app: &mut App, roster_widths: &[f32]) {
    cells(
        app,
        RaidList::Notes,
        0,
        &["", "Friend", "Pull left"],
        &[30.0, 100.0, 250.0],
    );
    let grouped = cells(
        app,
        RaidList::Notes,
        1,
        &["3", "Grouped", "Wait here"],
        &[30.0, 100.0, 250.0],
    );
    click(app, grouped);
    assert_eq!(
        app.world().resource::<RaidChoice>().0.as_deref(),
        Some("Grouped")
    );
    // Fill redraws the selected row: inspect the new children on the next update.
    app.update();
    let selected = cells(
        app,
        RaidList::Notes,
        1,
        &["3", "Grouped", "Wait here"],
        &[30.0, 100.0, 250.0],
    );
    assert_eq!(
        app.world().get::<BackgroundColor>(selected).unwrap().0,
        crate::theme::BUTTON
    );
    page(app, 0);
    cells(
        app,
        RaidList::Grouped,
        0,
        &["3", "Grouped", "20", "Warrior", "", ""],
        roster_widths,
    );
}

#[test]
fn raid_drawing_motd_switches_whole_controls_across_roles_tabs_and_reopen() {
    let (mut app, receiver) =
        fixture_xml(Path::new("synthetic-raid-drawing"), "fixture", Some(&xml()));
    prepare(&mut app);
    motd_cycle(&mut app, &receiver, 1);
}

#[test]
fn raid_drawing_notes_use_authored_three_columns_and_preserve_selection_and_roster() {
    let (mut app, receiver) =
        fixture_xml(Path::new("synthetic-raid-drawing"), "fixture", Some(&xml()));
    prepare(&mut app);
    page(&mut app, 1);
    notes_and_roster(&mut app, &[30.0, 100.0, 35.0, 90.0, 40.0, 70.0]);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_drawing_reordered_custom_pages_and_pieces_keep_one_motd() {
    let xml = xml()
        .replace(
            "<Pages>Members</Pages><Pages>Notes</Pages>",
            "<Pages>Notes</Pages><Pages>Members</Pages>",
        )
        .replace(
            "<Pieces>Viewer</Pieces><Pieces>NotesList</Pieces><Pieces>Motd</Pieces>",
            "<Pieces>Motd</Pieces><Pieces>NotesList</Pieces><Pieces>Viewer</Pieces>",
        );
    let (mut app, receiver) =
        fixture_xml(Path::new("synthetic-raid-drawing"), "reordered", Some(&xml));
    prepare(&mut app);
    motd_cycle(&mut app, &receiver, 0);
}

#[test]
fn raid_drawing_custom_note_widths_follow_the_authored_columns() {
    let xml = xml()
        .replace(
            "<Width>30</Width><Heading>Grp",
            "<Width>47</Width><Heading>Grp",
        )
        .replace(
            "<Width>100</Width><Heading>Player Name",
            "<Width>113</Width><Heading>Player Name",
        );
    let (mut app, receiver) = fixture_xml(Path::new("synthetic-raid-drawing"), "wide", Some(&xml));
    prepare(&mut app);
    page(&mut app, 1);
    cells(
        &mut app,
        RaidList::Notes,
        0,
        &["", "Friend", "Pull left"],
        &[47.0, 113.0, 250.0],
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_drawing_single_control_custom_skins_remain_readable_without_authority() {
    for (piece, expected) in [
        ("Viewer", details::MotdSurface::Editor),
        ("Motd", details::MotdSurface::Viewer),
    ] {
        let xml = xml().replace(&format!("<Pieces>{piece}</Pieces>"), "");
        let (mut app, receiver) =
            fixture_xml(Path::new("synthetic-raid-drawing"), "single", Some(&xml));
        prepare(&mut app);
        page(&mut app, 1);
        surfaces(&mut app, Some(expected));
        leader(&mut app, "Friend");
        surfaces(&mut app, Some(expected));
        assert!(draft(&mut app, 1, None).is_err());
        let update = named(&mut app, WindowId::Raid, "UpdateMOTDButton");
        click(&mut app, update);
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with default and Velious Titanium skins"]
fn raid_drawing_installed_default_and_velious_motd_and_notes_layout() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        let (mut app, receiver) = fixture(&directory, skin, false);
        prepare(&mut app);
        motd_cycle(&mut app, &receiver, 1);
        page(&mut app, 1);
        notes_and_roster(&mut app, &[30.0, 100.0, 30.0, 100.0, 50.0, 80.0]);
    }
}

#[test]
fn raid_member_native_motd_update_whole_control_is_hidden() {
    let (mut app, receiver) = fixture_xml(
        Path::new("raid-native-member-witness"),
        "fixture",
        Some(&xml()),
    );
    prepare(&mut app);
    leader(&mut app, "Friend");
    page(&mut app, 1);
    let update = named(&mut app, WindowId::Raid, "UpdateMOTDButton");
    assert_eq!(
        app.world().get::<Node>(update).unwrap().display,
        Display::None
    );
    assert!(!visible(app.world(), update));
    click(&mut app, update);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_member_native_locked_raid_keeps_disabled_lock_not_unlock() {
    let xml = xml().replace("<Page item=\"Members\">", r#"<Button item="Lock"><ScreenID>RAID_LockButton</ScreenID><Size><CX>20</CX><CY>20</CY></Size></Button><Button item="Unlock"><ScreenID>RAID_UnlockButton</ScreenID><Size><CX>20</CX><CY>20</CY></Size></Button><Page item="Members">"#)
        .replace("<Pieces>Options</Pieces>", "<Pieces>Options</Pieces><Pieces>Lock</Pieces><Pieces>Unlock</Pieces>");
    let (mut app, _) = fixture_xml(
        Path::new("raid-native-member-witness"),
        "fixture",
        Some(&xml),
    );
    prepare(&mut app);
    leader(&mut app, "Friend");
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Raid(RaidUpdate::Locked {
            locked: true,
            by: "Friend".into(),
        })],
    );
    app.update();
    let lock = named(&mut app, WindowId::Raid, "RAID_LockButton");
    let unlock = named(&mut app, WindowId::Raid, "RAID_UnlockButton");
    assert!(visible(app.world(), lock));
    assert!(!visible(app.world(), unlock));
    assert!(app.world().get::<Greyed>(lock).is_some());
}

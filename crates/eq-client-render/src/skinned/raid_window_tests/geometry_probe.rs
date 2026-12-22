//! Real UI clipping and script selection for authored Raid rows.
use super::*;
use crate::raid::{RaidList, RaidRow};
use bevy::{math::Affine2, ui::CalculatedClip};

#[path = "geometry_harness.rs"]
mod harness;

#[derive(Debug)]
struct Measured {
    entity: Entity,
    bounds: Rect,
    visible: Rect,
}

fn bounds(world: &World, entity: Entity) -> Rect {
    let node = world.get::<ComputedNode>(entity).unwrap();
    let transform = world.get::<UiGlobalTransform>(entity).unwrap();
    Rect::from_center_size(Affine2::from(*transform).translation, node.size())
}

fn measure(world: &World, entity: Entity) -> Measured {
    let bounds = bounds(world, entity);
    let clip = world
        .get::<CalculatedClip>(entity)
        .map(crate::controls_base::ClipRect::clip_rect);
    Measured {
        entity,
        bounds,
        visible: clip.map_or(bounds, |clip| bounds.intersect(clip)),
    }
}

fn row(app: &mut App, list: RaidList) -> Entity {
    app.world_mut()
        .query::<(Entity, &RaidRow)>()
        .iter(app.world())
        .find_map(|(entity, row)| (row.list == list && row.index == 0).then_some(entity))
        .expect("received member must have a logical row")
}

fn snapshot(app: &mut App, label: &str, list: RaidList) -> Measured {
    let entity = row(app, list);
    let measured = measure(app.world(), entity);
    println!("{label}: {list:?} {measured:?}");
    assert!(
        app.world()
            .resource::<bevy::ui::UiStack>()
            .uinodes
            .contains(&entity)
    );
    assert!(measured.bounds.min.is_finite() && measured.bounds.max.is_finite());
    measured
}

fn installed(height_delta: f32, percent: u16, skin: &str) -> (App, mpsc::Receiver<ClientCommand>) {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let library = Library::read(&directory, skin).unwrap();
    let mut screen = library
        .window(&directory, skin, "EQUI_RaidWindow.xml", "RaidWindow")
        .unwrap();
    // Only this explicit witness changes the parsed outer extent. Installed
    // templates, child offsets and page/list art remain those of this Library.
    screen.area.height += height_delta;
    let key = (directory.clone(), skin.to_owned());
    let mut screens = Screens::default();
    // This is the authored-screen witness, not a replay of a particular
    // character's saved placement or official screen-resolution defaults.
    screens.defaults.insert(directory.clone(), None);
    screens.libraries.insert(key.clone(), Some(library));
    screens.screens.insert((key, "RaidWindow"), Some(screen));
    harness::app(&directory, skin, screens, percent)
}

pub(super) fn raid_list_geometry_installed_default_authored_and_resized() {
    for percent in [100, 150] {
        for extra in [0.0, 80.0] {
            let label = format!("default percent={percent} outer-height-delta={extra}");
            for (list, key, expected) in [
                (RaidList::Grouped, "grouped", "Grouped"),
                (RaidList::Ungrouped, "ungrouped", "Friend"),
            ] {
                let (mut app, receiver) = installed(extra, percent, "default");
                snapshot(&mut app, &label, list);
                // This must complete and select through the real script input,
                // including a Grouped row taller than its authored viewport.
                harness::script_selection(&mut app, key, expected, true);
                assert!(receiver.try_recv().is_err());
            }
        }
    }
}

/// Check the source actually selected, including a legitimate nonzero Velious
/// definition. The cache holds the parsed source, not the effective fallback.
pub(super) fn authored_raid_visible(app: &mut App, directory: &Path, skin: &str) -> bool {
    assert!(
        !app.world()
            .resource::<crate::options::OptionsState>()
            .options
            .qol
            .on(Fix::HiddenWindows)
    );
    let area = app
        .world()
        .resource::<Screens>()
        .cached(directory, skin, WindowId::Raid)
        .unwrap()
        .area;
    assert!(area.width.is_finite() && area.height.is_finite());
    assert!(area.width >= 0.0 && area.height >= 0.0);
    let frame = frame_for(app, WindowId::Raid).unwrap();
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.width, node.height), (px(area.width), px(area.height)));
    assert_eq!(app.world().get::<Drawn>(frame).unwrap().0, skin);
    let visible = area.width > 0.0 && area.height > 0.0;
    if !visible {
        assert!(
            app.world_mut()
                .query::<&RaidRow>()
                .iter(app.world())
                .next()
                .is_none()
        );
        assert!(
            app.world_mut()
                .query::<&crate::raid::controls::Control>()
                .iter(app.world())
                .next()
                .is_none()
        );
    }
    visible
}

pub(super) fn raid_list_geometry_installed_velious_keeps_the_selected_authored_size() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for percent in [100, 150] {
        let (mut app, receiver) = installed(0.0, percent, "velious");
        if authored_raid_visible(&mut app, &directory, "velious") {
            // A valid nonhidden source must actually construct its roster;
            // merely accepting a nonzero Node would miss an empty scene.
            row(&mut app, RaidList::Grouped);
            row(&mut app, RaidList::Ungrouped);
            assert!(
                app.world_mut()
                    .query::<&crate::raid::controls::Control>()
                    .iter(app.world())
                    .next()
                    .is_some()
            );
        }
        assert!(receiver.try_recv().is_err());
    }
}

fn custom(percent: u16, height: u16) -> (App, mpsc::Receiver<ClientCommand>) {
    let directory = Path::new("synthetic-raid-geometry");
    let library = Library::parse("<XML/>", "<XML/>").unwrap();
    let width = if height == 0 { 0 } else { 330 };
    let xml = format!(
        r#"<XML>
<Listbox item="Grouped"><ScreenID>RAID_PlayerList</ScreenID><AutoStretch>true</AutoStretch><LeftAnchorOffset>4</LeftAnchorOffset><TopAnchorOffset>20</TopAnchorOffset><RightAnchorOffset>4</RightAnchorOffset><BottomAnchorOffset>140</BottomAnchorOffset><TopAnchorToTop>true</TopAnchorToTop><BottomAnchorToTop>false</BottomAnchorToTop><LeftAnchorToLeft>true</LeftAnchorToLeft><RightAnchorToLeft>false</RightAnchorToLeft><Columns><Width>100</Width><Heading>Name</Heading></Columns><Columns><Width>100</Width><Heading>Name2</Heading></Columns></Listbox>
<Listbox item="Ungrouped"><ScreenID>RAID_NotInGroupPlayerList</ScreenID><Location><Y>210</Y></Location><Size><CX>250</CX><CY>70</CY></Size><Columns><Width>100</Width></Columns><Columns><Width>100</Width></Columns></Listbox>
<Page item="Members"><TabText>Members</TabText><Pieces>Grouped</Pieces><Pieces>Ungrouped</Pieces></Page>
<TabBox item="Pages"><AutoStretch>true</AutoStretch><TopAnchorToTop>true</TopAnchorToTop><BottomAnchorToTop>false</BottomAnchorToTop><LeftAnchorToLeft>true</LeftAnchorToLeft><RightAnchorToLeft>false</RightAnchorToLeft><Pages>Members</Pages></TabBox>
<Screen item="RaidWindow"><Location><X>40</X><Y>40</Y></Location><Size><CX>{width}</CX><CY>{height}</CY></Size><Pieces>Pages</Pieces></Screen></XML>"#
    );
    let mut screens = Screens::default();
    let key = (directory.to_owned(), "custom".to_owned());
    screens.screens.insert(
        (key.clone(), "RaidWindow"),
        Some(library.screen(&xml, "RaidWindow").unwrap()),
    );
    screens.libraries.insert(key, Some(library));
    harness::app(directory, "custom", screens, percent)
}

#[test]
fn raid_list_geometry_custom_full_rows_use_real_stack_and_spatial_selection() {
    for percent in [100, 150] {
        for height in [360, 440] {
            let (mut app, receiver) = custom(percent, height);
            let grouped = snapshot(&mut app, "custom", RaidList::Grouped);
            assert!(grouped.visible.height() >= grouped.bounds.height());
            harness::script_selection(&mut app, "grouped", "Grouped", true);
            harness::script_selection(&mut app, "ungrouped", "Friend", true);
            assert!(receiver.try_recv().is_err());
        }
    }
}

#[test]
fn raid_list_geometry_pointer_ownership_waits_then_uses_the_same_spatial_route() {
    let (mut app, receiver) = custom(100, 360);
    harness::ownership(&mut app);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_list_geometry_real_cover_blocks_aim_and_selection() {
    let (mut app, receiver) = custom(100, 360);
    let wanted = row(&mut app, RaidList::Grouped);
    let area = bounds(app.world(), wanted);
    let cover = app
        .world_mut()
        .spawn((
            Name::new("measurement-cover"),
            Node {
                position_type: PositionType::Absolute,
                left: px(area.min.x),
                top: px(area.min.y),
                width: px(area.width()),
                height: px(area.height()),
                ..default()
            },
            bevy::ui::FocusPolicy::Block,
            GlobalZIndex(1000),
        ))
        .id();
    app.update();
    let hit = app
        .world_mut()
        .run_system_once(move |aim: crate::script::pointer::Aim| {
            aim.measurement_hit(wanted, area.center())
        })
        .unwrap();
    println!("covered wanted={wanted:?} cover={cover:?} hit={hit:?}");
    assert_eq!(hit.1, Some(cover));
    assert_eq!(hit.2, None);
    harness::script_selection(&mut app, "grouped", "Grouped", false);
    assert_eq!(app.world().resource::<RaidChoice>().0, None);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_short_rows_select_through_the_visible_part_at_both_scales() {
    for percent in [100, 150] {
        let (mut app, receiver) = custom(percent, 205);
        let grouped = snapshot(&mut app, "short", RaidList::Grouped);
        assert!(grouped.visible.height() > 0.0);
        assert!(grouped.visible.height() < grouped.bounds.height());
        let entity = grouped.entity;
        let at = grouped.visible.center();
        let hit = app
            .world_mut()
            .run_system_once(move |aim: crate::script::pointer::Aim| {
                aim.measurement_hit(entity, at)
            })
            .unwrap();
        assert_eq!(hit.2, Some(entity), "the visible part really takes input");
        harness::script_selection(&mut app, "grouped", "Grouped", true);
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn covered_short_rows_stop_without_alternating_forever_or_selecting() {
    let (mut app, receiver) = custom(100, 205);
    let grouped = snapshot(&mut app, "short-covered", RaidList::Grouped);
    assert!(grouped.visible.height() > 0.0);
    assert!(grouped.visible.height() < grouped.bounds.height());
    let area = grouped.visible;
    let cover = app
        .world_mut()
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(area.min.x),
                top: px(area.min.y),
                width: px(area.width()),
                height: px(area.height()),
                ..default()
            },
            bevy::ui::FocusPolicy::Block,
            GlobalZIndex(1000),
        ))
        .id();
    app.update();
    let entity = grouped.entity;
    let hit = app
        .world_mut()
        .run_system_once(move |aim: crate::script::pointer::Aim| {
            aim.measurement_hit(entity, area.center())
        })
        .unwrap();
    assert_eq!(hit.1, Some(cover));
    assert_eq!(hit.2, None);
    harness::script_selection(&mut app, "grouped", "Grouped", false);
    let status = app.world().resource::<crate::script::RunStatus>();
    assert_eq!(status.phase(), crate::script::Phase::Failed, "{status:?}");
    assert!(
        status
            .events()
            .iter()
            .any(|event| event.message.contains("can't be scrolled into view"))
    );
    assert_eq!(app.world().resource::<RaidChoice>().0, None);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn authored_zero_raid_stays_hidden_without_borrowed_controls_at_both_scales() {
    for percent in [100, 150] {
        let (mut app, receiver) = custom(percent, 0);
        assert!(!authored_raid_visible(
            &mut app,
            Path::new("synthetic-raid-geometry"),
            "custom"
        ));
        assert!(receiver.try_recv().is_err());
    }
}

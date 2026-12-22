//! Measured Songs placement through skin loading, defaults and real UI layout.
use super::*;
use bevy::{
    app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin},
    camera::{ComputedCameraValues, RenderTargetInfo},
    ui::{ui_layout_system, ui_surface::UiSurface, update::propagate_ui_target_cameras},
};

struct Install(std::path::PathBuf);

impl Install {
    fn new(name: &str, defaults: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("eq-songs-apart-{name}-{}", std::process::id()));
        let skin = directory.join("uifiles/default");
        std::fs::create_dir_all(&skin).unwrap();
        for file in ["EQUI_Animations.xml", "EQUI_Templates.xml"] {
            std::fs::write(skin.join(file), "<XML/>").unwrap();
        }
        for (file, xml) in [
            (
                "EQUI_GroupWindow.xml",
                r#"<XML><Screen item="GroupWindow"><Location><X>516</X><Y>78</Y></Location><Size><CX>147</CX><CY>204</CY></Size></Screen></XML>"#,
            ),
            (
                "EQUI_BuffWindow.xml",
                r#"<XML><Screen item="BuffWindow"><Location><X>415</X><Y>0</Y></Location><Size><CX>104</CX><CY>395</CY></Size></Screen></XML>"#,
            ),
            (
                "EQUI_ShortDurationBuffWindow.xml",
                r#"<XML>
<Button item="SongSlot"><ScreenID>Buff0</ScreenID><Location><X>93</X><Y>141</Y></Location><Size><CX>44</CX><CY>44</CY></Size></Button>
<Screen item="ShortDurationBuffWindow"><Location><X>415</X><Y>395</Y></Location><Size><CX>104</CX><CY>160</CY></Size><Pieces>SongSlot</Pieces></Screen></XML>"#,
            ),
        ] {
            std::fs::write(skin.join(file), xml).unwrap();
        }
        let hidden = directory.join("uifiles/hidden");
        std::fs::create_dir_all(&hidden).unwrap();
        std::fs::write(hidden.join("EQUI_ShortDurationBuffWindow.xml"), r#"<XML><Screen item="ShortDurationBuffWindow"><Size><CX>0</CX><CY>0</CY></Size></Screen></XML>"#).unwrap();
        std::fs::write(directory.join("defaults.ini"), defaults).unwrap();
        Self(directory)
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const DEFAULTS: &str = "[GroupWindow]\nXPos1920x1200=1700\nYPos1920x1200=69\n";

fn app(directory: &std::path::Path, skin: &str, screen: UVec2) -> (App, [Entity; 3]) {
    let mut app = crate::testing::app();
    app.init_resource::<DragState>().init_resource::<UiScale>();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(directory.into());
    app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
    let world = app.world_mut();
    world
        .query_filtered::<&mut Window, With<PrimaryWindow>>()
        .single_mut(world)
        .unwrap()
        .resolution = bevy::window::WindowResolution::new(screen.x, screen.y);
    app.add_systems(Update, crate::skinned::apply).add_systems(
        PostUpdate,
        layout::remember.before(bevy::ui::UiSystems::Layout),
    );
    let entities = app
        .world_mut()
        .run_system_once(|mut commands: Commands| {
            [WindowId::Group, WindowId::Effects, WindowId::ShortEffects].map(|id| {
                let entity = frame(&mut commands, id, Node::default());
                // These are root frames: visibility is explicit in this headless
                // harness, which does not install the 3D visibility/culling plugin.
                commands.entity(entity).insert(InheritedVisibility::VISIBLE);
                entity
            })
        })
        .unwrap();
    app.add_plugins(TaskPoolPlugin::default())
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
        .add_systems(
            PostUpdate,
            (
                propagate_ui_target_cameras,
                ui_layout_system.in_set(bevy::ui::UiSystems::Layout),
            )
                .chain(),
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
                    physical_size: screen,
                    scale_factor: 1.0,
                }),
                ..default()
            },
            ..default()
        },
    ));
    (app, entities)
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.update();
    }
}

fn rect(app: &App, entity: Entity) -> Rect {
    let measured = app.world().get::<ComputedNode>(entity).unwrap();
    let transform = app.world().get::<UiGlobalTransform>(entity).unwrap();
    Rect::from_center_size(transform.translation, measured.size())
}

fn edges(app: &App, entity: Entity) -> [Val; 4] {
    let node = app.world().get::<Node>(entity).unwrap();
    [node.left, node.top, node.right, node.bottom]
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && a.max.x > b.min.x && a.min.y < b.max.y && a.max.y > b.min.y
}

fn enable(app: &mut App) {
    app.add_systems(PostUpdate, layout::constrain.after(ui_layout_system));
    settle(app);
}

fn clear(app: &App, [group, effects, songs]: [Entity; 3], screen: UVec2) {
    let songs = rect(app, songs);
    assert!(songs.size().min_element() > 0.0);
    assert!(songs.min.cmpge(Vec2::ZERO).all());
    assert!(songs.max.cmple(screen.as_vec2()).all());
    assert!(!overlaps(songs, rect(app, group)));
    assert!(!overlaps(songs, rect(app, effects)));
}

#[test]
fn measured_songs_clear_first_run_group_after_fixed_slot_expansion() {
    let install = Install::new("expanded", DEFAULTS);
    let screen = UVec2::new(1000, 900);
    let (mut app, entities @ [group, _, songs]) = app(&install.0, "default", screen);
    settle(&mut app);
    let before = rect(&app, songs);
    let group_before = rect(&app, group);
    assert!(
        before.height() > 160.0,
        "use expanded slots, not the XML screen height"
    );
    assert!(
        overlaps(before, group_before),
        "the uncorrected layout demonstrates the conflict"
    );
    assert_eq!(group_before.min, Vec2::new(853.0, 288.0));
    enable(&mut app);
    clear(&app, entities, screen);
    assert_eq!(rect(&app, songs).size(), before.size());
    assert_eq!(rect(&app, group), group_before);
    assert!(!app.world().get::<Frame>(songs).unwrap().placed());
    assert_eq!(app.world().get::<Node>(songs).unwrap().left, Val::Auto);
    let settled = rect(&app, songs);
    settle(&mut app);
    assert_eq!(rect(&app, songs), settled);
}

#[test]
fn measured_songs_fit_a_small_viewport_and_leave_a_clear_arrangement_alone() {
    let install = Install::new("small", DEFAULTS);
    let screen = UVec2::new(640, 480);
    let (mut app, entities @ [_, _, songs]) = app(&install.0, "default", screen);
    settle(&mut app);
    let size = rect(&app, songs).size();
    assert!(rect(&app, songs).max.y > 480.0);
    enable(&mut app);
    clear(&app, entities, screen);
    assert_eq!(rect(&app, songs).size(), size);

    let clear_install = Install::new("clear", "[GroupWindow]\nXPos1000x900=10\nYPos1000x900=10\n");
    let (mut app, [_, _, songs]) = self::app(&clear_install.0, "default", UVec2::new(1000, 900));
    settle(&mut app);
    let before = edges(&app, songs);
    enable(&mut app);
    assert_eq!(edges(&app, songs), before);
}

#[test]
fn measured_songs_preserve_explicit_defaults_and_saved_placement() {
    for saved in [false, true] {
        let install = Install::new(
            if saved { "saved" } else { "explicit" },
            "[GroupWindow]\nXPos1000x900=853\nYPos1000x900=288\n[ShortDurationBuffWindow]\nXPos1000x900=853\nYPos1000x900=395\n",
        );
        let (mut app, [group, _, songs]) = app(&install.0, "default", UVec2::new(1000, 900));
        if saved {
            app.world_mut().resource_mut::<Layouts>().0.insert(
                WindowId::ShortEffects,
                layout::Saved {
                    entity: Entity::PLACEHOLDER,
                    edges: [px(853), px(395), Val::Auto, Val::Auto],
                    margin: UiRect::ZERO,
                    position_type: PositionType::Absolute,
                    minimized: false,
                    placed: true,
                    size: None,
                },
            );
        }
        settle(&mut app);
        assert!(overlaps(rect(&app, songs), rect(&app, group)));
        let before = edges(&app, songs);
        enable(&mut app);
        assert_eq!(edges(&app, songs), before);
        assert_eq!(app.world().get::<Frame>(songs).unwrap().placed(), saved);
    }
}

#[test]
fn measured_songs_ignore_invisible_group_and_use_the_displayed_hidden_skin_fallback() {
    let install = Install::new("hidden", DEFAULTS);
    let (mut app, [group, _, songs]) = app(&install.0, "default", UVec2::new(1000, 900));
    settle(&mut app);
    app.world_mut()
        .entity_mut(group)
        .insert(InheritedVisibility::HIDDEN);
    let before = edges(&app, songs);
    enable(&mut app);
    assert_eq!(edges(&app, songs), before);

    for show_hidden in [false, true] {
        let (mut app, entities @ [_, _, songs]) =
            self::app(&install.0, "hidden", UVec2::new(1000, 900));
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .qol
            .set(eq_client_core::qol::Fix::HiddenWindows, show_hidden);
        settle(&mut app);
        let before = edges(&app, songs);
        enable(&mut app);
        if show_hidden {
            assert!(rect(&app, songs).height() > 160.0);
            clear(&app, entities, UVec2::new(1000, 900));
        } else {
            assert_eq!(edges(&app, songs), before);
            assert_eq!(rect(&app, songs).size(), Vec2::ZERO);
        }
    }
}

#[test]
fn measured_songs_leave_an_active_drag_and_an_invisible_song_alone() {
    let install = Install::new("drag", DEFAULTS);
    let (mut app, entities @ [group, _, songs]) = app(&install.0, "default", UVec2::new(1000, 900));
    settle(&mut app);
    let before = edges(&app, songs);
    let size = rect(&app, group).size();
    app.world_mut().resource_mut::<DragState>().active = Some(ActiveDrag {
        frame: group,
        cursor: Vec2::ZERO,
        origin: Vec2::ZERO,
        inverse_scale: 1.0,
        inverse: bevy::math::Affine2::IDENTITY,
        cursor_physical: Vec2::ZERO,
        scripted: false,
        basis: Mat2::IDENTITY,
        size,
        edges: None,
        layout_revision: 0,
        resize_scope: None,
        minimized: false,
    });
    enable(&mut app);
    assert_eq!(edges(&app, songs), before);
    app.world_mut().resource_mut::<DragState>().active = None;
    app.world_mut().entity_mut(songs).insert(Visibility::Hidden);
    settle(&mut app);
    assert_eq!(edges(&app, songs), before);
    app.world_mut()
        .entity_mut(songs)
        .insert(Visibility::Inherited);
    settle(&mut app);
    clear(&app, entities, UVec2::new(1000, 900));
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with the default and Velious Titanium skins"]
fn installed_songs_use_measured_default_and_velious_window_sizes() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        for show_hidden in [false, true] {
            let screen = UVec2::new(1000, 900);
            let (mut app, entities @ [group, _, songs]) = app(&directory, skin, screen);
            app.world_mut()
                .resource_mut::<crate::options::OptionsState>()
                .options
                .qol
                .set(eq_client_core::qol::Fix::HiddenWindows, show_hidden);
            settle(&mut app);
            let before = rect(&app, songs);
            let group_before = rect(&app, group);
            let before_edges = edges(&app, songs);
            enable(&mut app);
            if before.size().min_element() > 0.0 {
                clear(&app, entities, screen);
                assert_eq!(rect(&app, songs).size(), before.size());
            } else {
                assert_eq!(edges(&app, songs), before_edges);
            }
            assert_eq!(rect(&app, group), group_before);
            assert!(!app.world().get::<Frame>(songs).unwrap().placed());
        }
    }
}

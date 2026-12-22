//! Authored geometry and real layout/clip controls, without a GPU or server.
use super::*;
use crate::controls_base::ClipRect as _;
use bevy::ui::CalculatedClip;

#[path = "resizing.rs"]
mod resizing;

fn layout(app: &mut App) {
    layout_at_scale(app, 1.0, UVec2::new(1024, 768));
}

fn layout_at_scale(app: &mut App, scale: f32, physical_size: UVec2) {
    layout_at_scale_and_dpi(app, scale, physical_size, 1.0);
}

fn layout_at_scale_and_dpi(app: &mut App, scale: f32, physical_size: UVec2, dpi: f32) {
    use bevy::{
        app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin},
        camera::{ComputedCameraValues, RenderTargetInfo},
        ui::{
            ui_layout_system,
            ui_surface::UiSurface,
            update::{propagate_ui_target_cameras, update_clipping_system},
        },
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
    .insert_resource(UiScale(scale))
    .add_systems(
        PostUpdate,
        (
            propagate_ui_target_cameras,
            reflow::update,
            ui_layout_system.in_set(bevy::ui::UiSystems::Layout),
            update_clipping_system.in_set(bevy::ui::UiSystems::PostLayout),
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
                    physical_size,
                    scale_factor: dpi,
                }),
                ..default()
            },
            ..default()
        },
    ));
    app.update();
}

fn frame(app: &mut App) -> Entity {
    app.world_mut()
        .query::<(Entity, &WindowId)>()
        .iter(app.world())
        .find_map(|(entity, id)| (*id == WindowId::BazaarSearch).then_some(entity))
        .unwrap()
}

fn no_status(app: &mut App) {
    for text in app.world_mut().query::<&Text>().iter(app.world()) {
        assert!(!text.0.starts_with("Empty/0 max price"), "{}", text.0);
        assert!(!text.0.starts_with("Request queued locally;"), "{}", text.0);
        assert!(
            !text.0.starts_with("Search requests are available only"),
            "{}",
            text.0
        );
    }
}

fn authored(app: &mut App, directory: &Path, skin: &str, height: Option<f32>) {
    let size = {
        let mut screens = app.world_mut().resource_mut::<Screens>();
        let screen = screens
            .get(directory, skin, WindowId::BazaarSearch)
            .unwrap();
        Vec2::new(screen.area.width, screen.area.height)
    };
    let frame = frame(app);
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!(
        (node.width, node.height),
        (px(size.x), px(height.unwrap_or(size.y)))
    );
    no_status(app);
    let query = named(app, "BZR_QueryButton").unwrap();
    let measured = app.world().get::<ComputedNode>(query).unwrap();
    let transform = app.world().get::<UiGlobalTransform>(query).unwrap();
    let bounds = Rect::from_center_size(
        bevy::math::Affine2::from(*transform).translation,
        measured.size(),
    );
    assert!(bounds.size().cmpgt(Vec2::ZERO).all());
    if let Some(clip) = app.world().get::<CalculatedClip>(query) {
        eprintln!(
            "skin={skin} size={size:?} Query={bounds:?} clip={:?}",
            clip.clip_rect()
        );
        assert!(
            bounds.min.cmpge(clip.clip_rect().min).all()
                && bounds.max.cmple(clip.clip_rect().max).all(),
            "authored Query {bounds:?} must remain inside its clip {:?}",
            clip.clip_rect()
        );
    }
}

fn outside_then_inside(app: &mut App, received: &mpsc::Receiver<ClientCommand>) {
    let mut outside = crate::bazaar::test_online(Instant::now());
    crate::online::testing::news(
        &mut outside,
        [eq_client_core::WorldEvent::Entered {
            capabilities: vec![eq_client_core::Capability::BazaarSearching],
            choices: Vec::new(),
            session_id: 2,
            zone: "qeynos".into(),
            zone_id: 1,
            player: Box::new(crate::online::testing::player(12)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
        }],
    );
    app.insert_resource(outside);
    app.update();
    let query = named(app, "BZR_QueryButton").unwrap();
    assert!(app.world().get::<Greyed>(query).is_some());
    click(app, query);
    assert!(received.try_recv().is_err());
    no_status(app);
    app.insert_resource(crate::bazaar::test_online(Instant::now()));
    app.update();
    class_and_query(app, received);
    no_status(app);
}

#[test]
fn bazaar_authored_frame_has_no_local_footer_and_keeps_reordered_anchors() {
    for reversed in [false, true] {
        let xml = xml(reversed, false).replace(
            "<Button item=\"Query\">",
            "<Button item=\"Query\"><AutoStretch>true</AutoStretch><LeftAnchorOffset>10</LeftAnchorOffset><RightAnchorOffset>90</RightAnchorOffset><TopAnchorToTop>false</TopAnchorToTop><TopAnchorOffset>25</TopAnchorOffset><BottomAnchorToTop>false</BottomAnchorToTop><BottomAnchorOffset>5</BottomAnchorOffset>",
        );
        let directory = Path::new("synthetic-bazaar-authored-drawing");
        let (mut app, received) = fixture(directory, "custom", Some(&xml));
        layout(&mut app);
        authored(&mut app, directory, "custom", None);
        let query = named(&mut app, "BZR_QueryButton").unwrap();
        let node = app.world().get::<Node>(query).unwrap();
        assert_eq!((node.left, node.top), (px(10), px(255)));
        outside_then_inside(&mut app, &received);
        app.world_mut()
            .resource_mut::<Shown>()
            .close(WindowId::BazaarSearch);
        app.update();
        app.world_mut()
            .resource_mut::<Shown>()
            .open(WindowId::BazaarSearch);
        app.update();
        authored(&mut app, directory, "custom", None);
        assert!(received.try_recv().is_err());
    }
}

#[test]
fn bazaar_fallback_retains_both_status_lines_and_its_own_footer() {
    let (mut app, received) = fixture(Path::new("synthetic-no-bazaar-skin"), "missing", None);
    let frame = frame(&mut app);
    assert_eq!(app.world().get::<Node>(frame).unwrap().height, px(516));
    let defaults = app
        .world_mut()
        .query::<&Text>()
        .iter(app.world())
        .filter(|text| text.0.starts_with("Empty/0 max price"))
        .count();
    assert_eq!(defaults, 1);
    class_and_query(&mut app, &received);
    let query = named(&mut app, "BZR_QueryButton").unwrap();
    let queued = app
        .world_mut()
        .query::<&Text>()
        .iter(app.world())
        .filter(|text| text.0.starts_with("Request queued locally;"))
        .count();
    assert_eq!(queued, 1);
    click(&mut app, query);
    assert!(received.try_recv().is_err());
}

fn installed(skin: &str) {
    let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let (mut app, received) = fixture(&directory, skin, None);
    layout(&mut app);
    let expected = if skin == "default" { 425.0 } else { 431.0 };
    authored(&mut app, &directory, skin, Some(expected));
    outside_then_inside(&mut app, &received);
    authored(&mut app, &directory, skin, Some(expected));
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with genuine default Bazaar skin"]
fn bazaar_installed_default_frame_has_no_footer_and_query_is_unobscured() {
    installed("default");
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with genuine Velious Bazaar skin"]
fn bazaar_installed_velious_frame_has_no_footer_and_query_is_unobscured() {
    installed("velious");
}

//! Opt-in adapter readback; no desktop window, installed files or session.
use super::*;
use bevy::{
    app::PluginsState,
    camera::{Hdr, RenderTarget},
    core_pipeline::tonemapping::Tonemapping,
    render::{
        RenderPlugin,
        render_resource::{TextureFormat, TextureUsages},
        view::{
            ColorGrading,
            screenshot::{Screenshot, ScreenshotCaptured},
        },
    },
};
use std::time::{Duration, Instant};

#[derive(Resource, Default)]
struct Captured(Option<Vec<u8>>);

fn capture(app: &mut App, image: &Handle<Image>) -> Vec<u8> {
    for _ in 0..16 {
        app.update();
    }
    app.world_mut()
        .spawn(Screenshot::image(image.clone()))
        .observe(
            |event: On<ScreenshotCaptured>, mut captured: ResMut<Captured>| {
                captured.0 = Some(event.image.data.as_ref().unwrap().clone());
            },
        );
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        app.update();
        if let Some(bytes) = app.world_mut().resource_mut::<Captured>().0.take() {
            return bytes;
        }
        assert!(
            Instant::now() < deadline,
            "offscreen viewport capture timed out"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn pixel(bytes: &[u8], x: usize, y: usize) -> [u8; 4] {
    let offset = (128 * y + x) * 4;
    bytes[offset..offset + 4].try_into().unwrap()
}

#[test]
#[ignore = "requires a GPU adapter; entirely offscreen without a desktop window"]
#[allow(clippy::too_many_lines)] // One adapter and one target for the whole comparison.
fn camera_split_preserves_full_view_hud_and_crops_only_the_world_even_with_hdr_grade() {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                ..default()
            })
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::audio::AudioPlugin>(),
    )
    .init_resource::<State>()
    .init_resource::<Captured>()
    .init_resource::<crate::options::OptionsState>()
    .init_resource::<crate::ViewerSettings>()
    .insert_resource(crate::online::OnlineState::new(false))
    .insert_resource(ClearColor(Color::srgb(0.2, 0.35, 0.5)))
    .add_systems(Update, prepare)
    .add_systems(
        PostUpdate,
        (finish, layout)
            .chain()
            .after(CameraUpdateSystems)
            .before(UiSystems::Prepare),
    );
    crate::display_options::install(&mut app);
    let deadline = Instant::now() + Duration::from_secs(12);
    while app.plugins_state() == PluginsState::Adding {
        assert!(Instant::now() < deadline, "GPU plugin did not initialize");
        std::thread::sleep(Duration::from_millis(2));
    }
    app.finish();
    app.cleanup();
    // This ECS window supplies settings geometry only; every camera targets
    // the image and Winit is disabled, so no OS window is created.
    app.world_mut().spawn((
        Window {
            resolution: (128, 96).into(),
            ..default()
        },
        PrimaryWindow,
    ));
    let mut target = Image::new_target_texture(128, 96, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let image = app.world_mut().resource_mut::<Assets<Image>>().add(target);
    let main = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            IsDefaultUiCamera,
            RenderTarget::from(image.clone()),
            Tonemapping::Linear,
            Msaa::Off,
            orbit(),
        ))
        .id();
    app.world_mut().spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(8),
            top: px(8),
            width: px(16),
            height: px(16),
            ..default()
        },
        BackgroundColor(Color::srgb(0.8, 0.1, 0.1)),
        GlobalZIndex(10),
        FocusPolicy::Pass,
    ));
    app.world_mut().spawn((
        WorldOverlay,
        Node {
            position_type: PositionType::Absolute,
            left: px(10),
            top: px(10),
            width: px(6),
            height: px(6),
            ..default()
        },
        BackgroundColor(Color::srgb(0.1, 0.8, 0.1)),
        FocusPolicy::Pass,
    ));
    app.world_mut().spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(96),
            top: px(8),
            width: px(16),
            height: px(16),
            ..default()
        },
        BackgroundColor(Color::srgba(0.8, 0.2, 0.1, 0.5)),
        GlobalZIndex(10),
        FocusPolicy::Pass,
    ));
    let before_split = capture(&mut app, &image);
    // Establish that the grading control works before introducing the HUD view.
    let mut grade = ColorGrading::default();
    grade.global.exposure = -2.0;
    grade.global.temperature = -0.12;
    app.world_mut()
        .entity_mut(main)
        .insert((Hdr, grade.clone()));
    let graded_before_split = capture(&mut app, &image);
    assert_ne!(
        pixel(&graded_before_split, 64, 48),
        pixel(&before_split, 64, 48)
    );
    app.world_mut()
        .entity_mut(main)
        .remove::<(Hdr, ColorGrading)>();
    assert_eq!(capture(&mut app, &image), before_split);
    app.world_mut()
        .entity_mut(main)
        .remove::<IsDefaultUiCamera>();
    app.world_mut().run_system_once(hud).unwrap();
    let hud = app
        .world_mut()
        .query_filtered::<Entity, With<HudCamera>>()
        .single(app.world())
        .unwrap();
    app.world_mut()
        .entity_mut(hud)
        .insert(RenderTarget::from(image.clone()));
    let full = capture(&mut app, &image);
    // Transparent UI now has its own 8-bit intermediate: allow the resulting
    // two quantization steps, while opaque/world samples remain exact below.
    let maximum_delta = full
        .iter()
        .zip(&before_split)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    assert!(
        maximum_delta <= 2,
        "full-window camera separation changed pixels by {maximum_delta}"
    );
    let hud_pixel = pixel(&full, 16, 16);
    let world_pixel = pixel(&full, 64, 48);
    app.world_mut().resource_mut::<State>().command(
        "32 24 64 48",
        UVec2::new(128, 96),
        Instant::now(),
    );
    let inset = capture(&mut app, &image);
    assert_eq!(pixel(&inset, 16, 16), hud_pixel);
    assert_eq!(pixel(&inset, 64, 48), world_pixel);
    assert_eq!(pixel(&inset, 120, 88), [0, 0, 0, 255]);
    let label = pixel(&inset, 45, 37);
    assert!(
        label[1] > label[0] + 80,
        "world overlay did not move with its viewport: {label:?}"
    );
    app.world_mut()
        .resource_mut::<State>()
        .command("reset", UVec2::new(128, 96), Instant::now());
    assert_eq!(capture(&mut app, &image), full);
    app.world_mut().entity_mut(main).insert((Hdr, grade));
    let dark = capture(&mut app, &image);
    assert_eq!(
        pixel(&dark, 16, 16),
        hud_pixel,
        "world grading reached the HUD"
    );
    assert_ne!(
        pixel(&dark, 64, 48),
        world_pixel,
        "world grading control was ineffective"
    );
    assert_eq!(
        pixel(&dark, 64, 48),
        pixel(&graded_before_split, 64, 48),
        "HUD composition replaced the graded HDR world"
    );
    for (actual, expected) in
        pixel(&dark, 104, 16)
            .into_iter()
            .zip(pixel(&graded_before_split, 104, 16))
    {
        assert!(
            actual.abs_diff(expected) <= 2,
            "translucent HUD blend changed over HDR"
        );
    }
    app.world_mut().resource_mut::<State>().command(
        "32 24 64 48",
        UVec2::new(128, 96),
        Instant::now(),
    );
    let graded_inset = capture(&mut app, &image);
    assert_eq!(pixel(&graded_inset, 64, 48), pixel(&dark, 64, 48));
    assert_eq!(pixel(&graded_inset, 16, 16), hud_pixel);
    assert_eq!(pixel(&graded_inset, 120, 88), [0, 0, 0, 255]);
    app.world_mut().resource_mut::<State>().command(
        "0 0 0 48",
        UVec2::new(128, 96),
        Instant::now(),
    );
    let empty = capture(&mut app, &image);
    assert_eq!(pixel(&empty, 16, 16), hud_pixel);
    assert_eq!(pixel(&empty, 64, 48), [0, 0, 0, 255]);
    println!(
        "Viewport offscreen RGBA hud={hud_pixel:?} world={world_pixel:?} inset-label={label:?} hdr-world={:?}; maximum full-view byte delta={maximum_delta}",
        pixel(&dark, 64, 48)
    );
}

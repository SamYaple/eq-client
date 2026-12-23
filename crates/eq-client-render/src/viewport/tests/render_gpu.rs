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

/// The world's colour under the interface.
const GROUND: [u8; 4] = [51, 89, 180, 255];

/// What the display shows for a colour of this opacity over the world.
fn over(colour: [u8; 3], opacity: f32) -> [f32; 3] {
    std::array::from_fn(|index| {
        f32::from(colour[index]) * opacity + f32::from(GROUND[index]) * (1.0 - opacity)
    })
}

fn assert_shows(bytes: &[u8], at: (usize, usize), expected: [f32; 3], what: &str) {
    let shown = pixel(bytes, at.0, at.1);
    let near = |(shown, expected): (&u8, &f32)| (f32::from(*shown) - expected).abs() <= 1.0;
    assert!(
        shown[3] == 255 && shown.iter().zip(&expected).all(near),
        "{what} shows {shown:?}, not {expected:?}"
    );
}

/// The world's view and the interface's over one offscreen picture.
fn app() -> (App, Entity, Handle<Image>) {
    let mut app = App::new();
    let [red, green, blue, _] = GROUND;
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
    .init_resource::<Captured>()
    .init_resource::<crate::options::OptionsState>()
    .init_resource::<crate::ViewerSettings>()
    .insert_resource(crate::online::OnlineState::new(false))
    .insert_resource(ClearColor(Color::srgb_u8(red, green, blue)));
    crate::display_options::install(&mut app);
    testing::interface(&mut app);
    let deadline = Instant::now() + Duration::from_secs(12);
    while app.plugins_state() == PluginsState::Adding {
        assert!(Instant::now() < deadline, "GPU plugin did not initialize");
        std::thread::sleep(Duration::from_millis(2));
    }
    app.finish();
    app.cleanup();
    let mut target = Image::new_target_texture(128, 96, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let image = app.world_mut().resource_mut::<Assets<Image>>().add(target);
    let main = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            RenderTarget::from(image.clone()),
            Tonemapping::Linear,
            Msaa::Off,
            orbit(),
        ))
        .id();
    testing::offscreen(&mut app, &image, UVec2::new(128, 96));
    (app, main, image)
}

/// A square of sixteen pixels with its corner here.
fn square(left: f32, top: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(left),
        top: px(top),
        width: px(16),
        height: px(16),
        ..default()
    }
}

/// Exposure darkens the world only, in a high-range picture.
fn dark() -> (Hdr, ColorGrading) {
    let mut grade = ColorGrading::default();
    grade.global.exposure = -2.0;
    grade.global.temperature = -0.12;
    (Hdr, grade)
}

/// A one-colour picture, one pixel or a sheet large enough to slice.
fn picture(app: &mut App, colour: [u8; 4], side: u32) -> Handle<Image> {
    let image = Image::new_fill(
        bevy::render::render_resource::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        &colour,
        TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::default(),
    );
    app.world_mut().resource_mut::<Assets<Image>>().add(image)
}

#[test]
#[ignore = "requires a GPU adapter; entirely offscreen without a desktop window"]
fn see_through_parts_mix_the_display_s_values_with_the_world() {
    const ALPHA: u8 = 122;
    let opacity = f32::from(ALPHA) / 255.0;
    let (mut app, main, image) = app();
    let [black, cream] = [[0, 0, 0], [240, 220, 120]];
    for (row, colour) in [(8.0, black), (32.0, cream)] {
        let [red, green, blue] = colour;
        let clear = [red, green, blue, ALPHA];
        let whole = Color::srgba_u8(red, green, blue, ALPHA);
        let node = |column: f32| (square(column, row), FocusPolicy::Pass);
        app.world_mut().spawn((node(8.0), BackgroundColor(whole)));
        let plain = picture(&mut app, clear, 1);
        app.world_mut().spawn((node(32.0), ImageNode::new(plain)));
        let sheet = picture(&mut app, clear, 8);
        app.world_mut().spawn((
            node(56.0),
            ImageNode::new(sheet).with_mode(NodeImageMode::Sliced(TextureSlicer {
                border: BorderRect::all(2.0),
                ..default()
            })),
        ));
        app.world_mut().spawn((
            node(80.0),
            BackgroundGradient::from(LinearGradient::to_right(vec![whole.into(), whole.into()])),
        ));
        app.world_mut().spawn((
            FocusPolicy::Pass,
            BorderColor::all(whole),
            Node {
                border: UiRect::all(px(8)),
                ..square(104.0, row)
            },
        ));
    }
    app.world_mut().spawn((
        square(8.0, 56.0),
        BackgroundColor(Color::srgb_u8(200, 30, 90)),
        FocusPolicy::Pass,
    ));
    let shown = capture(&mut app, &image);
    for (y, colour) in [(16, black), (40, cream)] {
        for (x, what) in [
            (16, "a plain colour"),
            (40, "a picture"),
            (64, "a sliced picture"),
            (88, "a gradient"),
            (108, "a border"),
        ] {
            assert_shows(&shown, (x, y), over(colour, opacity), what);
        }
    }
    assert_eq!(pixel(&shown, 16, 64), [200, 30, 90, 255]);
    assert_eq!(pixel(&shown, 64, 80), GROUND, "the world alone");

    app.world_mut().entity_mut(main).insert(dark());
    let graded = capture(&mut app, &image);
    let world = pixel(&graded, 64, 80);
    assert_ne!(world, pixel(&shown, 64, 80), "the grade did nothing");
    assert_eq!(pixel(&graded, 16, 64), [200, 30, 90, 255]);
    let through = world.map(|value| f32::from(value) * (1.0 - opacity));
    for (channel, expected) in through.iter().enumerate().take(3) {
        let shown = f32::from(pixel(&graded, 40, 16)[channel]);
        assert!((shown - expected).abs() <= 1.5, "{shown} is not {expected}");
    }
}

/// Each letter's edge lies between the ink and the ground, on the line the
/// display's own values draw between them.
#[test]
#[ignore = "requires a GPU adapter; entirely offscreen without a desktop window"]
fn a_word_s_soft_edges_mix_the_display_s_values() {
    let (mut app, _, image) = app();
    app.world_mut().spawn((
        Text::new("Sow"),
        TextFont {
            font_size: FontSize::Px(40.0),
            ..default()
        },
        TextColor(Color::srgb_u8(240, 240, 0)),
        Node {
            position_type: PositionType::Absolute,
            left: px(10),
            top: px(20),
            ..default()
        },
    ));
    let shown = capture(&mut app, &image);
    let mut edges = 0;
    for shown in shown.as_chunks::<4>().0 {
        let share = (f32::from(shown[0]) - 51.0) / (240.0 - 51.0);
        if !(0.2..0.8).contains(&share) {
            continue;
        }
        edges += 1;
        let blue = 180.0 * (1.0 - share);
        assert!((f32::from(shown[2]) - blue).abs() <= 2.5, "{shown:?}");
    }
    assert!(edges > 20, "{edges} soft pixels");
}

#[test]
#[ignore = "requires a GPU adapter; entirely offscreen without a desktop window"]
fn the_view_crops_only_the_world_and_its_grade_leaves_the_interface_alone() {
    let (mut app, main, image) = app();
    let window = UVec2::new(128, 96);
    let hud = [204, 26, 26, 255];
    app.world_mut().spawn((
        square(8.0, 8.0),
        BackgroundColor(Color::srgb_u8(204, 26, 26)),
        GlobalZIndex(10),
        FocusPolicy::Pass,
    ));
    let label = Color::srgb_u8(26, 204, 26);
    app.world_mut().spawn((
        WorldOverlay,
        Node {
            width: px(6),
            height: px(6),
            ..square(10.0, 10.0)
        },
        BackgroundColor(label),
        GlobalZIndex(1),
        FocusPolicy::Pass,
    ));
    let world = GROUND;
    let full = capture(&mut app, &image);
    assert_eq!(pixel(&full, 12, 12), hud, "the label covers a window");
    assert_eq!(pixel(&full, 64, 48), world);

    let command = |app: &mut App, words: &str| {
        app.world_mut()
            .resource_mut::<State>()
            .command(words, window, Instant::now());
    };
    command(&mut app, "32 24 64 48");
    let inset = capture(&mut app, &image);
    assert_eq!(pixel(&inset, 16, 16), hud);
    assert_eq!(pixel(&inset, 64, 48), world);
    assert_eq!(pixel(&inset, 120, 88), [0, 0, 0, 255]);
    assert_eq!(
        pixel(&inset, 45, 37),
        [26, 204, 26, 255],
        "the label did not move with its view"
    );
    command(&mut app, "reset");
    assert_eq!(capture(&mut app, &image), full);

    app.world_mut().entity_mut(main).insert(dark());
    let graded = capture(&mut app, &image);
    assert_eq!(pixel(&graded, 16, 16), hud, "the grade reached a window");
    let dark = pixel(&graded, 64, 48);
    assert_ne!(dark, world, "the grade did nothing");
    command(&mut app, "32 24 64 48");
    let inset = capture(&mut app, &image);
    assert_eq!(pixel(&inset, 64, 48), dark);
    assert_eq!(pixel(&inset, 16, 16), hud);
    assert_eq!(pixel(&inset, 120, 88), [0, 0, 0, 255]);
    command(&mut app, "0 0 0 48");
    let empty = capture(&mut app, &image);
    assert_eq!(pixel(&empty, 16, 16), hud);
    assert_eq!(pixel(&empty, 64, 48), [0, 0, 0, 255]);
}

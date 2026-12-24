//! The scene a run starts from: the zone or viewer map the launch loaded, its
//! light and camera, and the player's body with the HUD around it.
use crate::camera::spawn_camera;
use crate::motion::PlayerBody;
use crate::scene_collision::TerrainSurface;
use crate::theme::{self, Size};
use crate::{daylight, hud, names, online, windows, zone};
use bevy::prelude::*;
use eq_client_assets::{ZoneAsset, characters::CharacterAsset};
use eq_client_core::{render_position, world_position};
use eq_client_state::ViewerSettings;
use eq_client_world::scene::{Player, SceneEntity};

use crate::status_box::HudText;

/// The zone and character the launch loaded, until the scene takes them.
#[derive(Resource)]
pub(crate) struct PendingZone {
    pub(crate) zone: Option<ZoneAsset>,
    pub(crate) character: Option<CharacterAsset>,
}

pub(crate) fn setup_scene(
    mut commands: Commands,
    mut ambient_light: ResMut<GlobalAmbientLight>,
    mut pending: ResMut<PendingZone>,
    settings: Res<ViewerSettings>,
    mut online: ResMut<online::OnlineState>,
    mut scene: zone::Scene,
) {
    let zone = pending
        .zone
        .take()
        .expect("startup only consumes the zone once");
    // A run that logs in starts with no zone.
    let none = zone.short_name.is_empty();
    let (bounds_min, bounds_max) = zone.bounds().unwrap_or(([-100.0; 3], [100.0; 3]));
    let min = Vec3::from_array(bounds_min);
    let max = Vec3::from_array(bounds_max);
    let zone_center = (min + max) * 0.5;
    let terrain_surface = TerrainSurface::from_primitives(&zone.primitives);
    let requested_position = settings
        .0
        .start_position
        .map(render_position)
        .map_or(Vec3::ZERO, Vec3::from_array);
    let start_x = requested_position.x.clamp(min.x, max.x);
    let start_z = requested_position.z.clamp(min.z, max.z);
    // A given height finds the floor under it, so a start inside a building
    // is not put on its roof; without one, the highest surface is the guess.
    let start_y = settings
        .0
        .start_height_known
        .then(|| terrain_surface.height_below(start_x, start_z, requested_position.y + 5.0))
        .flatten()
        .or_else(|| terrain_surface.height_at(start_x, start_z))
        .unwrap_or(zone_center.y);
    let character = pending.character.take();
    let height = character.as_ref().map_or(6.0, CharacterAsset::height);
    let body = PlayerBody {
        feet_offset: height * 0.5,
        height,
        size: 6.0,
    };
    let player_position = Vec3::new(start_x, start_y + body.feet_offset, start_z);
    // A login starts as near the character as the character list shows them;
    // the original starts nearer still, in first person.
    let default_radius = if none {
        eq_client_core::select_spots::DISTANCE
    } else {
        120.0
    };
    let radius = settings
        .0
        .camera_distance
        .unwrap_or(default_radius)
        .clamp(20.0, 20_000.0);
    // The viewer faces the given heading (`--start-heading`), north if none.
    let heading = settings.0.start_position.map_or(0.0, |start| start.heading);
    let placed = Transform::from_translation(player_position).with_rotation(Quat::from_rotation_y(
        eq_client_core::render_heading(heading),
    ));
    // Where the viewer stood, as /loc says it, so an offline view can be
    // found again with `--start-x`, `--start-y` and `--start-z`.
    let feet = world_position([start_x, start_y, start_z], heading);
    info!(x = feet.x, y = feet.y, z = feet.z, heading, "Offline start");
    let staged = scene.stage();
    scene.enter(
        &mut commands,
        zone::Entry {
            zone,
            character,
            placed,
            body,
            native_head: None,
            native_body: None,
            // The offline viewer stands its model at the mesh's own size,
            // with no spawn to size it by.
            scale: 1.0,
            zone_scale: eq_client_assets::scale::ZoneScale::default(),
        }
        .prepare(
            zone::Preparing {
                navmesh: settings.0.navmesh,
                titanium_swimming: false,
                terrain_only: settings.0.terrain_only,
            },
            staged,
        ),
        &mut online.regions,
    );
    if none {
        scene.spawn_surface_shapes(&mut commands);
    }
    spawn_lighting(&mut commands, &mut ambient_light);
    spawn_camera(&mut commands, placed, radius, settings.0.projection);
}

pub(crate) fn spawn_player_and_hud(
    commands: &mut Commands,
    player_position: Vec3,
    placeholder: bool,
    body: PlayerBody,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> Entity {
    let player_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.1, 0.45, 0.95),
        metallic: 0.15,
        perceptual_roughness: 0.7,
        ..default()
    });
    let player = commands
        .spawn((
            Player,
            body,
            SceneEntity,
            Transform::from_translation(player_position),
            Visibility::Inherited,
        ))
        .id();
    if placeholder {
        commands.entity(player).insert((
            Mesh3d(meshes.add(Capsule3d::new(0.5, body.height - 1.0))),
            MeshMaterial3d(player_material),
            names::Overhead(body.height / 2.0),
        ));
    }

    let status_panel = commands
        .spawn((
            HudText,
            Text::new(""),
            theme::font(Size::Label),
            TextColor(theme::INK),
            windows::placed(
                windows::WindowId::Status,
                Node {
                    padding: UiRect::all(px(10)),
                    ..default()
                },
            ),
            BackgroundColor(theme::SCRIM),
        ))
        .id();
    windows::passive(commands, status_panel);
    windows::identify(commands, status_panel, windows::WindowId::Status);
    hud::spawn(commands);
    player
}

pub(crate) fn spawn_lighting(commands: &mut Commands, ambient_light: &mut GlobalAmbientLight) {
    // The day's light; online, the time of day changes it.
    commands.spawn((
        DirectionalLight {
            illuminance: daylight::DAY_SUN,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -1.0, -0.8, 0.0)),
        daylight::Sun,
    ));
    *ambient_light = daylight::launch_ambient();
}

use super::api::Phase;
use super::{Action, Config, FrameClock, PlayerSnapshot, PresentationSet, Status, prepare, sweep};
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    ecs::message::MessageCursor,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
};
use eq_client_assets::{
    path_style::{LoadedStyle, Range, Style, StyleError},
    ui::InstalledClient,
};
use eq_client_state::background::Background;
use std::path::PathBuf;

/// Registers only Find Person presentation resources and its ordered update.
/// Producers send [`Action`] and update [`PlayerSnapshot`] before
/// [`PresentationSet`]. This installs no input routing or network sender.
pub fn register(app: &mut App) {
    if app.world().contains_resource::<State>() {
        return;
    }
    app.add_message::<Action>()
        .init_resource::<Config>()
        .init_resource::<PlayerSnapshot>()
        .init_resource::<Status>()
        .init_resource::<State>()
        .init_resource::<Time<Real>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(
            Update,
            update
                .in_set(PresentationSet)
                .in_set(eq_client_state::Stage::Present)
                .after(crate::daylight::update),
        );
}

#[derive(Resource, Default)]
struct State {
    reader: MessageCursor<Action>,
    accepting: bool,
    raw: Option<Raw>,
    prepared: Option<prepare::Path>,
    model: Option<(u32, bool)>,
    installation: Option<(PathBuf, InstalledClient)>,
    read: Background<Result<LoadedStyle, StyleError>>,
    epoch: u64,
    attempted: bool,
    style: Option<Style>,
    phases: Option<prepare::Phases>,
    clock: FrameClock,
    images: Vec<Handle<Image>>,
    materials: Vec<Handle<StandardMaterial>>,
    drawn: Option<Drawn>,
    clear_assets: bool,
    scene: Option<String>,
    diagnostic: Option<super::GeometryError>,
}

struct Raw {
    destination: [f32; 3],
    points: Vec<[f32; 3]>,
}
struct Drawn {
    entity: Entity,
    mesh: Handle<Mesh>,
}

#[derive(Component)]
struct Visual;

/// The exclusive presentation system makes ordered actions, resource teardown
/// and entity changes atomic within this module, with no deferred ghost frame.
fn update(world: &mut World) {
    world.resource_scope(|world, mut state: Mut<State>| {
        let now =
            u64::try_from(world.resource::<Time<Real>>().elapsed().as_millis()).unwrap_or(u64::MAX);
        let mut status = world.resource::<Status>().clone();
        let actions: Vec<_> = state
            .reader
            .read(world.resource::<Messages<Action>>())
            .cloned()
            .collect();
        for action in actions {
            consume(action, &mut state, &mut status);
        }
        let scene = world
            .get_resource::<crate::scene::SceneInfo>()
            .map(|info| info.zone_name.clone());
        if state.scene.is_some() && state.scene != scene {
            clear(&mut state, &mut status, true);
            state.clear_assets = true;
        }
        state.scene = scene;
        if state.clear_assets {
            release_assets(world, &mut state);
            state.clear_assets = false;
        }
        load(world, &mut state, &status, now);
        draw(world, &mut state, &mut status, now);
        world.insert_resource(status);
    });
}

fn clear(state: &mut State, status: &mut Status, suppress: bool) {
    state.raw = None;
    state.prepared = None;
    state.model = None;
    state.diagnostic = None;
    status.phase = if suppress { Phase::Ended } else { Phase::Idle };
    status.drawable = false;
    if suppress {
        state.accepting = false;
    }
}

fn consume(action: Action, state: &mut State, status: &mut Status) {
    match action {
        Action::Admission(admission) => {
            if status.admission != admission {
                clear(state, status, true);
                status.admission = admission;
                status.phase = Phase::Idle;
                state.clear_assets = true;
                state.scene = None;
            }
        }
        Action::Request { admission } if status.admission == Some(admission) => {
            clear(state, status, false);
            status.phase = Phase::Waiting;
            state.accepting = true;
        }
        Action::Geometry {
            admission,
            destination,
            points,
        } if status.admission == Some(admission) && state.accepting => {
            clear(state, status, false);
            if !points.is_empty()
                && points.len() <= 10_000
                && destination.iter().all(|v| v.is_finite())
                && points.iter().flatten().all(|v| v.is_finite())
            {
                state.raw = Some(Raw {
                    destination,
                    points,
                });
                status.phase = Phase::Active;
                if let (Some(style), Some(phases)) = (state.style.as_ref(), state.phases.as_mut()) {
                    phases.reset_sines(style);
                }
            }
        }
        Action::NoPath { admission } if status.admission == Some(admission) && state.accepting => {
            clear(state, status, false);
        }
        Action::End { admission } if status.admission == Some(admission) => {
            clear(state, status, true);
        }
        _ => {}
    }
}

fn installation(world: &World) -> Option<(PathBuf, InstalledClient)> {
    let config = world.resource::<Config>();
    if config.directory.is_some() || config.client.is_some() {
        return Some((config.directory.clone()?, config.client?));
    }
    let viewer = world.get_resource::<eq_client_state::ViewerSettings>()?;
    Some((viewer.0.eq_directory.clone()?, viewer.0.installed_client))
}

fn load(world: &mut World, state: &mut State, status: &Status, now: u64) {
    let installation = installation(world)
        .filter(|(_, client)| eq_client_state::generations::installed(*client).find_path);
    if state.installation != installation {
        release_assets(world, state);
        state.installation = installation;
    }
    if status.admission.is_none() {
        return;
    }
    if !state.attempted
        && let Some((directory, _)) = &state.installation
    {
        let directory = directory.clone();
        state.epoch = state.epoch.wrapping_add(1);
        state
            .read
            .start(state.epoch, move || LoadedStyle::read_titanium(&directory));
        state.attempted = true;
    }
    if let Some(loaded) = state.read.poll(Some(state.epoch)) {
        match loaded {
            Ok(loaded) => {
                install_loaded(world, state, loaded, now);
            }
            Err(error) => warn!("Find Person path style unavailable: {error}"),
        }
    }
}

fn install_loaded(world: &mut World, state: &mut State, loaded: LoadedStyle, now: u64) {
    for (name, failure) in &loaded.failures {
        warn!("Find Person path image {name} unavailable: {failure}");
    }
    state.clock = FrameClock::start(now);
    state.phases = Some(prepare::Phases::new(&loaded.style, now));
    for frame in loaded.frames {
        let handle = world
            .resource_mut::<Assets<Image>>()
            .add(image(frame.pixels));
        let material = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color_texture: Some(handle.clone()),
                unlit: true,
                double_sided: true,
                cull_mode: None,
                fog_enabled: false,
                alpha_mode: if loaded.style.additive {
                    AlphaMode::Add
                } else {
                    AlphaMode::Blend
                },
                ..default()
            });
        state.images.push(handle);
        state.materials.push(material);
    }
    state.style = Some(loaded.style);
    state.prepared = None;
}

fn image(pixels: image::RgbaImage) -> Image {
    let mut image = Image::new(
        bevy::render::render_resource::Extent3d {
            width: pixels.width(),
            height: pixels.height(),
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        pixels.into_raw(),
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

fn release_draw(world: &mut World, state: &mut State) {
    if let Some(drawn) = state.drawn.take() {
        world.despawn(drawn.entity);
        world.resource_mut::<Assets<Mesh>>().remove(drawn.mesh.id());
    }
}

fn release_assets(world: &mut World, state: &mut State) {
    release_draw(world, state);
    state.read.clear();
    state.attempted = false;
    state.style = None;
    state.phases = None;
    state.prepared = None;
    state.model = None;
    for handle in state.materials.drain(..) {
        world
            .resource_mut::<Assets<StandardMaterial>>()
            .remove(handle.id());
    }
    for handle in state.images.drain(..) {
        world.resource_mut::<Assets<Image>>().remove(handle.id());
    }
}

fn draw(world: &mut World, state: &mut State, status: &mut Status, now: u64) {
    status.drawable = false;
    if status.phase != Phase::Active || state.style.is_none() {
        release_draw(world, state);
        return;
    }
    let player = world.resource::<PlayerSnapshot>();
    if player.admission != status.admission
        || prepare::reference(player).is_none()
        || player.skip_floor.is_none()
    {
        state.prepared = None;
        release_draw(world, state);
        return;
    }
    let player = player.clone();
    let model = (
        player.scaled_roffset.map(f32::to_bits).unwrap_or_default(),
        player.skip_floor.unwrap_or_default(),
    );
    if state.model != Some(model) {
        state.prepared = None;
        state.model = Some(model);
    }
    let view = view_range(world, status.admission);
    let result = prepare_mesh(world, state, &player, view, now);
    let mesh = match result {
        Ok(Some(mesh)) => mesh,
        Ok(None) => {
            clear(state, status, false);
            status.phase = Phase::Ended;
            release_draw(world, state);
            return;
        }
        Err(error) => {
            if state.diagnostic != Some(error) {
                warn!("Find Person geometry withheld: {error:?}");
            }
            state.diagnostic = Some(error);
            release_draw(world, state);
            return;
        }
    };
    state.diagnostic = None;
    if state.materials.is_empty() {
        release_draw(world, state);
        return;
    }
    if state
        .drawn
        .as_ref()
        .is_some_and(|drawn| world.get_entity(drawn.entity).is_err())
    {
        release_draw(world, state);
    }
    let Some(style) = state.style.as_ref() else {
        return;
    };
    let index = state
        .clock
        .poll(now, style.frame_millis, state.materials.len())
        .unwrap_or(0);
    let material = state.materials[index].clone();
    if let Some(drawn) = &state.drawn {
        if let Some(mut asset) = world.resource_mut::<Assets<Mesh>>().get_mut(&drawn.mesh) {
            rewrite(&mut asset, mesh);
        }
        if let Ok(mut entity) = world.get_entity_mut(drawn.entity) {
            entity.insert(MeshMaterial3d(material));
        }
    } else {
        let mut asset = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        rewrite(&mut asset, mesh);
        let mesh = world.resource_mut::<Assets<Mesh>>().add(asset);
        let layers = world.query_filtered::<Option<&bevy::camera::visibility::RenderLayers>, With<crate::camera::OrbitCamera>>()
            .iter(world).next().flatten().cloned().unwrap_or_default();
        let entity = world
            .spawn((
                Visual,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material),
                Transform::IDENTITY,
                NoFrustumCulling,
                layers,
            ))
            .id();
        state.drawn = Some(Drawn { entity, mesh });
    }
    status.drawable = state.drawn.is_some();
}

fn prepare_mesh(
    world: &World,
    state: &mut State,
    player: &PlayerSnapshot,
    view: Option<(Vec3, Range)>,
    now: u64,
) -> Result<Option<super::MeshData>, super::GeometryError> {
    let style = state
        .style
        .as_ref()
        .ok_or(super::GeometryError::Incomplete)?;
    let raw = state.raw.as_ref().ok_or(super::GeometryError::Incomplete)?;
    // Arrival is independent of whether close controls survive merging.
    if prepare::arrived(
        raw.destination,
        prepare::reference(player).ok_or(super::GeometryError::Incomplete)?,
        style,
    ) {
        return Ok(None);
    }
    let collision = world
        .get_resource::<crate::scene_collision::Collision>()
        .and_then(|collision| collision.0.as_ref());
    if state.prepared.is_none() {
        state.prepared = Some(prepare::Path::receive(
            raw.destination,
            &raw.points,
            style,
            player,
            collision,
            now,
        )?);
    }
    let prepared = state
        .prepared
        .as_mut()
        .ok_or(super::GeometryError::Incomplete)?;
    let phases = state
        .phases
        .as_mut()
        .ok_or(super::GeometryError::Incomplete)?;
    let samples = prepared.samples(style, player, collision, phases, now);
    phases.advance(style, now);
    let mut samples = samples?;
    if let Some((eye, range)) = view {
        for sample in &mut samples {
            let distance =
                eq_client_core::axes::from_wld(Vec3::from_array(sample.position)).distance(eye);
            sample.draw_opacity = view_opacity(distance, range);
        }
    }
    sweep(style, &samples).map(Some)
}

fn view_range(world: &mut World, admission: Option<u64>) -> Option<(Vec3, Range)> {
    let mut cameras = world.query_filtered::<(
        &GlobalTransform,
        Option<&bevy::pbr::DistanceFog>,
        Option<&crate::water::Haze>,
    ), With<crate::camera::OrbitCamera>>();
    let (position, fog, haze) = cameras.iter(world).next()?;
    // Under water the path ends in the haze, not in the zone's fog.
    let fog = haze.map(|haze| &haze.fog).or(fog);
    if !position.translation().is_finite() {
        return None;
    }
    let online = world.get_resource::<crate::online::OnlineState>();
    let scene = world.get_resource::<crate::scene::SceneInfo>();
    if let Some(online) = online {
        let scene = scene?;
        if online.world().session_id() != admission
            || online.world().zone() != scene.zone_name
            || online.world().sky().is_none()
        {
            return None;
        }
    }
    let range = if let Some(fog) = fog {
        let bevy::pbr::FogFalloff::Linear { start, end } = &fog.falloff else {
            return None;
        };
        (start.is_finite() && end.is_finite() && start < end).then_some((*start, *end))?
    } else {
        let online = online?;
        let scene = scene?;
        let viewer = world.get_resource::<eq_client_state::ViewerSettings>()?;
        let options = world.get_resource::<eq_client_state::options::OptionsState>()?;
        crate::daylight::find_path_fog_range(
            online.world(),
            admission,
            &scene.zone_name,
            viewer.0.installed_client,
            &options.options,
        )?
    };
    Some((
        position.translation(),
        Range {
            min: range.0,
            max: range.1,
        },
    ))
}

fn view_opacity(distance: f32, range: Range) -> u8 {
    let fade = ((distance - range.min) / (range.max - range.min)).clamp(0.0, 1.0);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounded native fog alpha byte"
    )]
    let faded = (fade * 255.0) as u8;
    255 - faded
}

fn rewrite(mesh: &mut Mesh, data: super::MeshData) {
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, data.positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, data.texture_coordinates);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, data.colors);
    mesh.insert_indices(bevy::mesh::Indices::U32(data.indices));
}

#[cfg(test)]
mod tests;

//! Day and night: outdoors ([`outdoors`]), the scene's brightness, the sun,
//! the sky's color and the fog follow the time in Norrath. Every other
//! Titanium zone is coloured per vertex by `lighting`, by the sun too where
//! the zone follows the day ([`follows_day`], `docs/zone-lighting.md`). The outdoor
//! scene's unlit materials use camera exposure to darken at night. Fog
//! ends at the far clip and takes its depth from the zone's header. The hour the sky follows, when dawn and dusk come and
//! which zones keep one hour are the installed client's
//! ([`eq_client_assets::clock::ClientClock`]).
use crate::camera::OrbitCamera;
use bevy::{
    core_pipeline::tonemapping::Tonemapping,
    pbr::{DistanceFog, FogFalloff},
    prelude::*,
    render::view::ColorGrading,
};
use eq_client_assets::clock::ClientClock;
use eq_client_core::{
    clock::{GameTime, ZoneSky},
    daylight::{DayNight, PROVISIONAL_DAY_NIGHT},
};

/// The light the time of day sets: the sun by day, the moon by night.
#[derive(Component)]
pub struct Sun;

/// The sun's illuminance at noon, as the scene is lit without a time.
pub const DAY_SUN: f32 = 12_000.0;
/// The moon's.
const NIGHT_SUN: f32 = 600.0;
/// The ambient brightness by day, as the scene is lit without a time.
const DAY_AMBIENT: f32 = 150.0;
/// And by night.
const NIGHT_AMBIENT: f32 = 40.0;
/// The ambient color by day, as the scene is lit without a time.
const DAY_AMBIENT_COLOR: [f32; 3] = [0.62, 0.68, 0.8];
const NIGHT_AMBIENT_COLOR: [f32; 3] = [0.25, 0.3, 0.5];
const MOONLIGHT: [f32; 3] = [0.6, 0.7, 1.0];
const SUNSET: [f32; 3] = [1.0, 0.6, 0.4];

fn mix(from: [f32; 3], to: [f32; 3], amount: f32) -> [f32; 3] {
    std::array::from_fn(|index| from[index] + (to[index] - from[index]) * amount)
}

fn color([red, green, blue]: [f32; 3]) -> Color {
    Color::srgb(red, green, blue)
}

/// How the scene is lit at a time in a zone: its exposure, color
/// temperature and saturation, the sun's illuminance and color, the ambient
/// brightness and color, the sky's color, and the fog's color and distances
/// when the zone has fog.
#[derive(Debug, PartialEq)]
pub struct Lighting {
    /// The camera's exposure.
    pub exposure: f32,
    /// The colour grading's temperature.
    pub temperature: f32,
    /// The colour grading's saturation.
    pub saturation: f32,
    /// The sun's illuminance and colour.
    pub sun: (f32, [f32; 3]),
    /// The ambient light's brightness and colour.
    pub ambient: (f32, [f32; 3]),
    /// The sky's colour.
    pub sky: [f32; 3],
    /// The fog's colour and its start and end distances, where the zone has fog.
    pub fog: Option<([f32; 3], f32, f32)>,
}

/// The look of day and night for the installed client: the provisional
/// look, with the client's own dawn and dusk where they are known.
pub fn day_night(clock: ClientClock) -> DayNight {
    clock
        .twilight
        .map_or(PROVISIONAL_DAY_NIGHT, |twilight| DayNight {
            dawn: twilight.dawn,
            dusk: twilight.dusk,
            ..PROVISIONAL_DAY_NIGHT
        })
}

/// The minute after 12 AM that a zone's sky follows: the hour the zone
/// keeps, if the client keeps one for it, or else the time as the client's
/// sky takes it; None while the time is not yet given.
pub fn sky_minute(clock: ClientClock, zone: Option<u16>, time: Option<GameTime>) -> Option<u16> {
    zone.and_then(|zone| clock.sky_hour(zone))
        .map(|hour| u16::from(hour) * 60)
        .or_else(|| {
            time.map(|time| u16::from(clock.sky_hour_of(time.hour)) * 60 + u16::from(time.minute))
        })
}

/// Whether the time of day lights a zone: its header's time type is 1, 2 or
/// 5. The original sets the sun and the ambient from the time type alone
/// (eqgame.exe 0x4437e5 and 0x441295), never from whether the zone has a
/// sky, so an open zone sent without one, such as Everfrost, has a sun too.
#[must_use]
pub const fn follows_day(zone: &ZoneSky) -> bool {
    matches!(zone.time_type, 1 | 2 | 5)
}

/// Whether a zone takes this renderer's outdoor look: plain textures under a
/// sky, graded by the time of day. A zone that shows no sky can be a forest
/// or a dungeon whatever its time type (Everfrost and Mistmoore are sent
/// alike), and one the day doesn't light has no sun, so both are coloured
/// per vertex instead, where the zone file says what the sun reaches.
#[must_use]
pub const fn outdoors(zone: &ZoneSky) -> bool {
    zone.sky != 0 && follows_day(zone)
}

/// How a zone is lit at a minute after the sky hour's 12 AM, by a look of day and
/// night. Only [`outdoors`] follows it; every other zone keeps the day's
/// light here and takes the hour in its vertex colours (`lighting`). A time
/// not yet given counts as noon.
pub fn lighting(sky: &ZoneSky, minute: Option<u16>, look: &DayNight) -> Lighting {
    let outdoors = outdoors(sky);
    let (light, dusk) = match minute {
        Some(minute) if outdoors => (look.daylight(minute), look.twilight(minute)),
        _ => (1.0, 0.0),
    };
    let sky_color = if sky.sky != 0 {
        mix(
            mix(look.night_sky, look.day_sky, light),
            look.twilight_sky,
            dusk * 0.6,
        )
    } else {
        [0.0; 3]
    };
    let fog = sky.fog[0];
    let fog_color = if fog.color == [0; 3] {
        sky_color
    } else {
        let zone = fog.color.map(|channel| f32::from(channel) / 255.0);
        if outdoors {
            mix(zone, sky_color, 1.0 - light)
        } else {
            zone
        }
    };
    let night = 1.0 - light;
    Lighting {
        exposure: look.night_exposure * night,
        temperature: look.night_temperature * night + look.twilight_temperature * dusk,
        saturation: 1.0 - (1.0 - look.night_saturation) * night,
        sun: (
            NIGHT_SUN + (DAY_SUN - NIGHT_SUN) * light,
            mix(mix(MOONLIGHT, [1.0; 3], light), SUNSET, dusk * 0.5),
        ),
        ambient: (
            NIGHT_AMBIENT + (DAY_AMBIENT - NIGHT_AMBIENT) * light,
            mix(NIGHT_AMBIENT_COLOR, DAY_AMBIENT_COLOR, light),
        ),
        sky: sky_color,
        fog: (fog.far > fog.near && fog.far > 0.0).then_some((fog_color, fog.near, fog.far)),
    }
}

/// The fog, closed in so the scene fades out before the Far Clip Plane cuts
/// it: the zone's own fog ends no farther than the clip, and a zone with no
/// fog gets one in the sky's colour over the last fifth once the clip is
/// nearer than the zone's far clip. This stands in where the installed
/// program's own rule isn't read ([`program_fog_range`]).
fn closed_in(
    fog: Option<([f32; 3], f32, f32)>,
    clip: Option<f32>,
    far_clip: Option<f32>,
    sky: [f32; 3],
) -> Option<([f32; 3], f32, f32)> {
    let Some(clip) = clip else {
        return fog;
    };
    match fog {
        Some((tint, start, end)) => Some((tint, start.min(clip * 0.8), end.min(clip))),
        None if far_clip.is_some_and(|far| clip < far) => Some((sky, clip * 0.8, clip)),
        None => None,
    }
}

/// Where the Titanium program's fog starts and ends: the far clip distance is
/// its end in every zone, and the zone header's two distances give only how
/// deep it is (eqgame.exe 0x4940e1 and 0x44104c).
fn program_fog_range(zone: &ZoneSky, clip: f32) -> (f32, f32) {
    let (mut near, mut far) = (zone.fog[0].near, zone.fog[0].far);
    if follows_day(zone) {
        (near, far) = (near.max(30.0), far.max(105.0));
    }
    if near < 0.1 && far < 0.1 {
        (near, far) = (clip - 50.0, clip - 1.0);
    }
    near = near.max(0.0);
    if far < near {
        far = near + 50.0;
    }
    // A header whose distances are the same makes the fog a wall at the clip,
    // which the shader still needs a depth for.
    let depth = (far - near).max(1.0);
    ((clip - depth).max(0.0), clip)
}

/// The colour of the program's fog where the header gives it and no day dims
/// it ([`crate::lighting::day_fog`]): grey for black (0x44104c).
fn header_fog_colour(zone: &ZoneSky) -> [f32; 3] {
    match zone.fog[0].color {
        [0, 0, 0] => [192.0 / 255.0; 3],
        given => given.map(|channel| f32::from(channel) / 255.0),
    }
}

/// Current same-zone distance range before Clear View removes shader fog.
/// Find Person uses it only when no active linear camera range is available.
/// This reuses the client's clip approximation; it does not establish the
/// original program's retained disabled-fog state. No range is remembered.
pub fn find_path_fog_range(
    world: &eq_client_core::world::ClientWorld,
    admission: Option<u64>,
    scene_zone: &str,
    client: eq_client_assets::ui::InstalledClient,
    options: &eq_client_core::options::Options,
) -> Option<(f32, f32)> {
    if admission.is_none()
        || world.session_id() != admission
        || scene_zone.is_empty()
        || world.zone() != scene_zone
    {
        return None;
    }
    let zone = world.sky()?;
    let clip = crate::camera::clip_distance(client, options, world);
    if let Some(clip) = clip.filter(|_| eq_client_state::generations::installed(client).fog_read) {
        let (start, end) = program_fog_range(&zone, clip);
        return (start.is_finite() && start < end).then_some((start, end));
    }
    let fog = zone.fog[0];
    let raw = (fog.near.is_finite() && fog.far.is_finite() && fog.far > fog.near && fog.far > 0.0)
        .then_some(([0.0; 3], fog.near, fog.far));
    let (_, start, end) = closed_in(raw, clip, world.far_clip(), [0.0; 3])?;
    (start.is_finite() && end.is_finite() && start < end).then_some((start, end))
}

/// The sky over a scene this client stages with no world behind it, such as
/// the login screen's, always seen at noon; None leaves such a scene as it is
/// lit at launch. A world's own sky is shown over it.
#[derive(Resource, Default, Debug, PartialEq)]
pub struct StagedSky(pub Option<StagedZone>);

/// What a staged zone's server would send for how it looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StagedZone {
    /// The sky, the time type and the fog.
    pub sky: ZoneSky,
    /// How far it is drawn.
    pub clip: f32,
}

/// The sky drawn: the world's, or else a staged scene's.
pub fn drawn_sky(
    world: &eq_client_core::world::ClientWorld,
    staged: Option<&StagedSky>,
) -> Option<ZoneSky> {
    world.sky().or_else(|| Some(staged?.0?.sky))
}

/// How far a staged scene is drawn; None once a world shows its own zone.
pub fn staged_clip(
    world: &eq_client_core::world::ClientWorld,
    staged: Option<&StagedSky>,
) -> Option<f32> {
    world
        .sky()
        .is_none()
        .then(|| Some(staged?.0?.clip))
        .flatten()
}

/// The scene's camera, with the fog and grading the time of day sets.
type Cameras<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Option<&'static mut DistanceFog>,
        Option<&'static mut ColorGrading>,
        Option<&'static Tonemapping>,
    ),
    With<OrbitCamera>,
>;

/// The ambient light the scene has at launch, before any zone has said how
/// it is lit.
pub fn launch_ambient() -> GlobalAmbientLight {
    let [red, green, blue] = DAY_AMBIENT_COLOR;
    GlobalAmbientLight {
        color: Color::srgb(red, green, blue),
        brightness: DAY_AMBIENT,
        affects_lightmapped_meshes: true,
    }
}

/// Lights the scene for the zone and the time of day.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update(
    mut commands: Commands,
    online: Res<crate::online::OnlineState>,
    options: Res<eq_client_state::options::OptionsState>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut clear: Option<ResMut<ClearColor>>,
    mut suns: Query<&mut DirectionalLight, With<Sun>>,
    mut cameras: Cameras,
    mut lit: Local<bool>,
    settings: Res<eq_client_state::ViewerSettings>,
    scene_lights: Option<Res<crate::lighting::SceneLights>>,
    (names, staged): (
        Option<Res<eq_client_state::spell_names::SpellNames>>,
        Option<Res<StagedSky>>,
    ),
    (real, time, mut fog_light): (
        eq_client_state::real_clock::RealClock,
        Res<Time>,
        Option<ResMut<crate::lighting::FogLight>>,
    ),
    mut fade: Local<Option<f32>>,
) {
    let world = online.world();
    // Offline, or before the zone has said, the scene stays as it was lit.
    // Leaving the world, as a camp back to character select does, forgets
    // the zone's sky: the scene goes back to the light it had at launch, so
    // the character shown at select (item 6.256) stands in the same light
    // after a camp as after a fresh login, not in the last zone's.
    let Some(sky) = drawn_sky(world, staged.as_deref()) else {
        *fade = None;
        if let Some(fog_light) = fog_light.as_mut() {
            fog_light.0 = None;
        }
        if std::mem::take(&mut *lit) {
            for mut sun in &mut suns {
                sun.illuminance = DAY_SUN;
                sun.color = DirectionalLight::default().color;
            }
            *ambient = launch_ambient();
            if let Some(clear) = clear.as_mut() {
                clear.0 = ClearColor::default().0;
            }
            for (camera, fog, grading, _) in &mut cameras {
                if fog.is_some() {
                    commands.entity(camera).remove::<DistanceFog>();
                }
                if let Some(mut grading) = grading {
                    *grading = ColorGrading::default();
                }
            }
        }
        return;
    };
    *lit = true;
    let clock = settings.0.installed_client.clock();
    let minute = sky_minute(
        clock,
        eq_client_core::zones::number(world.zone()),
        world.game_time(real.now()),
    );
    // The player may ask to see the scene clearly whatever the hour and the
    // weather: the same zone, lit as if the clock said midday, with the
    // zone's distance fog kept out of the view. What the world sees is the
    // same either way; this is the drawn scene alone.
    let clearly = options.options.qol.on(eq_client_core::qol::Fix::ClearView);
    let lit_minute = if clearly { None } else { minute };
    let day_night = day_night(clock);
    let mut lit = lighting(&sky, lit_minute, &day_night);
    let interior = crate::lighting::interior(
        scene_lights.as_deref(),
        (world, staged.as_deref()),
        &settings,
        clearly,
    );
    let observer_dark =
        eq_client_state::generations::installed(settings.0.installed_client).observer_dark;
    let vision = crate::lighting::observer(world, names.as_deref());
    let now = scene_lights
        .as_deref()
        .and_then(|scene| scene.daytime(lit_minute));
    if !clearly && observer_dark {
        let darkness = lit_minute
            .filter(|_| outdoors(&sky))
            .map_or(0.0, |minute| 1.0 - day_night.daylight(minute));
        crate::lighting::adjust(
            &mut lit,
            vision,
            interior.then(|| crate::lighting::interior_ambient(sky.time_type, vision, now)),
            darkness,
        );
    }
    // The original moves this by 0.01 a frame (0x441295).
    let ground = scene_lights
        .as_deref()
        .map_or(1.0, crate::lighting::SceneLights::player_brightness);
    let step = 0.6 * time.delta_secs();
    let brightness = fade.map_or(ground, |fade| fade + (ground - fade).clamp(-step, step));
    *fade = Some(brightness);
    let clip = crate::camera::clip_distance(settings.0.installed_client, &options.options, world)
        .or_else(|| staged_clip(world, staged.as_deref()));
    let fog_read = eq_client_state::generations::installed(settings.0.installed_client).fog_read;
    let hour = crate::lighting::HourLight {
        light: crate::lighting::interior_ambient(sky.time_type, vision, now),
        vision,
        brightness,
    };
    if let Some(fog_light) = fog_light.as_mut() {
        fog_light.0 = (fog_read && !clearly).then_some(hour);
    }
    let sky_off = options
        .options
        .presentation
        .selected(eq_client_core::options::DisplayChoice::Sky)
        == 0;
    lit.fog = match clip.filter(|_| fog_read) {
        Some(clip) => {
            let (start, end) = program_fog_range(&sky, clip);
            // A sky that shows gives the fog its own colour. The outdoor look
            // still mixes the header's with this client's sky.
            let own = now
                .filter(|_| sky.sky != 0 && !sky_off)
                .and_then(|now| now.fog);
            let tint = if interior {
                // Without the program's table there is no telling the hour's
                // light, and the header's black is grey.
                let given = sky.fog[0].color;
                let by_day = now.filter(|_| follows_day(&sky) && given != [0; 3]);
                own.or_else(|| {
                    let light =
                        crate::lighting::interior_ambient(sky.time_type, vision, Some(by_day?));
                    Some(crate::lighting::day_fog(
                        given.map(u16::from),
                        light,
                        vision,
                        brightness,
                    ))
                })
                .unwrap_or_else(|| header_fog_colour(&sky))
            } else {
                lit.fog.map_or(lit.sky, |(tint, _, _)| tint)
            };
            Some((tint, start, end))
        }
        None => closed_in(lit.fog, clip, world.far_clip(), lit.sky),
    };
    if clearly {
        lit.fog = None;
    }
    for mut sun in &mut suns {
        sun.illuminance = lit.sun.0;
        sun.color = color(lit.sun.1);
    }
    ambient.brightness = lit.ambient.0;
    ambient.color = color(lit.ambient.1);
    if let Some(mut clear) = clear {
        // Without a sky, Titanium clears to the current fog colour
        // (EQGraphicsDX9.dll 0x1007f0d6). Masked
        // leaves and other uncovered pixels must reveal that background,
        // while a zone with a sky keeps its own day/night colour.
        let fog_background = fog_read && sky.sky == 0;
        let background = if fog_background || sky_off {
            lit.fog.map_or(lit.sky, |(tint, _, _)| tint)
        } else {
            lit.sky
        };
        clear.0 = color(background);
    }
    for (camera, fog, grading, tone) in &mut cameras {
        // The original's plain colours take no white balance: only a view
        // with a tone curve is warmed or cooled. The engine applies it
        // wherever tone mapping runs, `Linear` in HDR included, but never
        // in a plain LDR view, so leave it out of both.
        let balance = if tone == Some(&Tonemapping::Linear) {
            0.0
        } else {
            lit.temperature
        };
        let grade = |grading: &mut ColorGrading| {
            grading.global.exposure = lit.exposure;
            grading.global.temperature = balance;
            grading.global.post_saturation = lit.saturation;
        };
        if let Some(mut grading) = grading {
            grade(&mut grading);
        } else {
            let mut grading = ColorGrading::default();
            grade(&mut grading);
            commands.entity(camera).insert(grading);
        }
        match (lit.fog, fog) {
            (Some((tint, start, end)), Some(mut fog)) => {
                fog.color = color(tint);
                fog.falloff = FogFalloff::Linear { start, end };
            }
            (Some((tint, start, end)), None) => {
                commands.entity(camera).insert(DistanceFog {
                    color: color(tint),
                    directional_light_color: Color::NONE,
                    directional_light_exponent: 8.0,
                    falloff: FogFalloff::Linear { start, end },
                });
            }
            (None, Some(_)) => {
                commands.entity(camera).remove::<DistanceFog>();
            }
            (None, None) => (),
        }
    }
}

#[cfg(test)]
mod tests;

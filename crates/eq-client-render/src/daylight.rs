//! Day and night: where a zone has a sky, the scene's brightness, the sun,
//! the sky's color and the fog follow the time in Norrath. Supported
//! Titanium zones without a sky are coloured per vertex by `lighting`
//! (`docs/zone-lighting.md`). The outdoor
//! scene's unlit materials use camera exposure to darken at night. Fog
//! follows the zone header's distances and color. The hour the sky follows, when dawn and dusk come and
//! which zones keep one hour are the installed client's
//! ([`eq_client_assets::clock::ClientClock`]).
use super::OrbitCamera;
use bevy::{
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
pub(super) struct Sun;

/// The sun's illuminance at noon, as the scene is lit without a time.
pub(super) const DAY_SUN: f32 = 12_000.0;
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
pub(super) struct Lighting {
    pub exposure: f32,
    pub temperature: f32,
    pub saturation: f32,
    pub sun: (f32, [f32; 3]),
    pub ambient: (f32, [f32; 3]),
    pub sky: [f32; 3],
    pub fog: Option<([f32; 3], f32, f32)>,
}

/// The look of day and night for the installed client: the provisional
/// look, with the client's own dawn and dusk where they are known.
pub(super) fn day_night(clock: ClientClock) -> DayNight {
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
pub(super) fn sky_minute(
    clock: ClientClock,
    zone: Option<u16>,
    time: Option<GameTime>,
) -> Option<u16> {
    zone.and_then(|zone| clock.sky_hour(zone))
        .map(|hour| u16::from(hour) * 60)
        .or_else(|| {
            time.map(|time| u16::from(clock.sky_hour_of(time.hour)) * 60 + u16::from(time.minute))
        })
}

/// How a zone is lit at a minute after the sky hour's 12 AM, by a look of day and
/// night; a zone without a sky keeps the day's light, and a time not yet
/// given counts as noon.
pub(super) fn lighting(sky: &ZoneSky, minute: Option<u16>, look: &DayNight) -> Lighting {
    let outdoors = sky.sky != 0;
    let (light, dusk) = match minute {
        Some(minute) if outdoors => (look.daylight(minute), look.twilight(minute)),
        _ => (1.0, 0.0),
    };
    let sky_color = if outdoors {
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
/// nearer than the zone's far clip.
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

/// Current same-zone distance range before Clear View removes shader fog.
/// Find Person uses it only when no active linear camera range is available.
/// This reuses the client's clip approximation; it does not establish the
/// original program's retained disabled-fog state. No range is remembered.
pub(crate) fn find_path_fog_range(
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
    let fog = world.sky()?.fog[0];
    let raw = (fog.near.is_finite() && fog.far.is_finite() && fog.far > fog.near && fog.far > 0.0)
        .then_some(([0.0; 3], fog.near, fog.far));
    let (_, start, end) = closed_in(
        raw,
        crate::camera::clip_distance(client, options, world),
        world.far_clip(),
        [0.0; 3],
    )?;
    (start.is_finite() && end.is_finite() && start < end).then_some((start, end))
}

/// The scene's camera, with the fog and grading the time of day sets.
type Cameras<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Option<&'static mut DistanceFog>,
        Option<&'static mut ColorGrading>,
    ),
    With<OrbitCamera>,
>;

/// The ambient light the scene has at launch, before any zone has said how
/// it is lit.
pub(super) fn launch_ambient() -> GlobalAmbientLight {
    let [red, green, blue] = DAY_AMBIENT_COLOR;
    GlobalAmbientLight {
        color: Color::srgb(red, green, blue),
        brightness: DAY_AMBIENT,
        affects_lightmapped_meshes: true,
    }
}

/// Lights the scene for the zone and the time of day.
#[allow(
    clippy::needless_pass_by_value,
    clippy::too_many_arguments,
    clippy::too_many_lines
)]
#[expect(
    clippy::match_same_arms,
    reason = "each RoF2 arm stays its own until a read of its program replaces it (6.489)"
)]
pub(super) fn update(
    mut commands: Commands,
    online: Res<super::online::OnlineState>,
    options: Res<super::options::OptionsState>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut clear: Option<ResMut<ClearColor>>,
    mut suns: Query<&mut DirectionalLight, With<Sun>>,
    mut cameras: Cameras,
    mut lit: Local<bool>,
    settings: Res<crate::ViewerSettings>,
    scene_lights: Option<Res<super::lighting::SceneLights>>,
    names: Option<Res<super::spellbook::SpellNames>>,
    real: crate::real_clock::RealClock,
) {
    let world = online.world();
    // Offline, or before the zone has said, the scene stays as it was lit.
    // Leaving the world, as a camp back to character select does, forgets
    // the zone's sky: the scene goes back to the light it had at launch, so
    // the character shown at select (item 6.256) stands in the same light
    // after a camp as after a fresh login, not in the last zone's.
    let Some(sky) = world.sky() else {
        if std::mem::take(&mut *lit) {
            for mut sun in &mut suns {
                sun.illuminance = DAY_SUN;
                sun.color = DirectionalLight::default().color;
            }
            *ambient = launch_ambient();
            if let Some(clear) = clear.as_mut() {
                clear.0 = ClearColor::default().0;
            }
            for (camera, fog, grading) in &mut cameras {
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
    let interior = super::lighting::interior(scene_lights.as_deref(), world, &settings, clearly);
    let observer_dark = match settings.0.installed_client {
        eq_client_assets::ui::InstalledClient::Titanium => true,
        // Titanium's, inferred for RoF2 (6.489).
        eq_client_assets::ui::InstalledClient::Rof2 => true,
        eq_client_assets::ui::InstalledClient::EqMac => false,
    };
    if !clearly && observer_dark {
        let vision = super::lighting::observer(world, names.as_deref());
        let darkness = lit_minute
            .filter(|_| sky.sky != 0)
            .map_or(0.0, |minute| 1.0 - day_night.daylight(minute));
        super::lighting::adjust(
            &mut lit,
            vision,
            interior.then(|| {
                super::lighting::interior_ambient(
                    sky.time_type,
                    lit_minute,
                    vision,
                    scene_lights
                        .as_deref()
                        .and_then(super::lighting::SceneLights::day),
                )
            }),
            darkness,
        );
    }
    lit.fog = closed_in(
        lit.fog,
        crate::camera::clip_distance(settings.0.installed_client, &options.options, world),
        world.far_clip(),
        lit.sky,
    );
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
        let fog_background = match settings.0.installed_client {
            eq_client_assets::ui::InstalledClient::Titanium => sky.sky == 0,
            // The Mac engine's no-sky clear is unread; retain its prior background.
            eq_client_assets::ui::InstalledClient::EqMac => false,
            // RoF2's no-sky clear is unread too; do not infer Titanium's rule.
            eq_client_assets::ui::InstalledClient::Rof2 => false,
        };
        let sky_off = options
            .options
            .presentation
            .selected(eq_client_core::options::DisplayChoice::Sky)
            == 0;
        let background = if fog_background || sky_off {
            lit.fog.map_or(lit.sky, |(tint, _, _)| tint)
        } else {
            lit.sky
        };
        clear.0 = color(background);
    }
    for (camera, fog, grading) in &mut cameras {
        let grade = |grading: &mut ColorGrading| {
            grading.global.exposure = lit.exposure;
            grading.global.temperature = lit.temperature;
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

/// Registers the sky's and the sun's update, after the selection preview is
/// remembered and before the spell effects load as the world is received.
pub(crate) struct DaylightPlugin;

impl Plugin for DaylightPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            update
                .after(crate::select_preview::remember)
                .before(crate::spell_effects::load)
                .in_set(crate::Stage::Receive),
        );
    }
}

#[cfg(test)]
mod tests;

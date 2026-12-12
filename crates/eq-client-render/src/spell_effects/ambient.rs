//! Zone-placed environmental effects from the installed Titanium environment list.
use super::{
    Background, Drawing, ImageFamily, Particles, SpellEffects, SpellParticles, Spray, TOTAL_CAP,
    draw, rate_scale,
};
use crate::{SceneInfo, ViewerSettings, options::OptionsState};
use bevy::prelude::*;
use eq_client_assets::ui::InstalledClient;
use std::path::Path;

#[cfg(test)]
mod tests;

#[derive(Resource, Default)]
pub(crate) struct Environment {
    zone: String,
    admission: Option<u64>,
    job: Background<Vec<Placed>>,
    emitters: Vec<Placed>,
    entered: f32,
}

struct Placed {
    position: Vec3,
    seconds: f32,
    spray: Spray,
}

fn placements(directory: &Path, zone: &str) -> std::io::Result<Vec<Placed>> {
    if zone.is_empty() || !zone.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Ok(Vec::new());
    }
    let list =
        match std::fs::read_to_string(directory.join(format!("{zone}_EnvironmentEmitters.txt"))) {
            Ok(list) => list,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
    let bytes = std::fs::read(directory.join("EnvironmentEmittersNew.edd"))?;
    let definitions = SpellEffects::parse(&[], &bytes).map_err(std::io::Error::other)?;
    Ok(definitions
        .environment_placements(&list)
        .into_iter()
        .enumerate()
        .map(|(i, (emitter, xyz, lifespan))| Placed {
            // Environment lists share the zone mesh coordinate frame.
            position: eq_client_core::axes::from_wld(Vec3::from_array(xyz)),
            seconds: lifespan * 0.001,
            spray: Spray {
                emitter: emitter.clone(),
                family: ImageFamily::Environment,
                anchor: None,
                floor: None,
                nimbus: None,
                source: 0,
                caster: false,
                until: None,
                particles: Particles::new(u32::try_from(i).unwrap_or_default()),
                drawn: None,
            },
        })
        .collect())
}

#[allow(clippy::needless_pass_by_value, reason = "Bevy system parameters")]
pub(crate) fn update(
    mut commands: Commands,
    (scene, settings, options, time): (
        Option<Res<SceneInfo>>,
        Res<ViewerSettings>,
        Res<OptionsState>,
        Res<Time>,
    ),
    online: Res<crate::online::OnlineState>,
    mut state: ResMut<Environment>,
    mut pictures: ResMut<SpellParticles>,
    camera: Query<&GlobalTransform, With<crate::OrbitCamera>>,
    (mut meshes, mut materials, mut images): Drawing,
) {
    let zone = scene.as_deref().map_or("", |s| s.zone_name.as_str());
    let now = time.elapsed_secs();
    let admission = online.world().session_id();
    if state.zone != zone || state.admission != admission {
        state.admission = admission;
        for old in state.emitters.drain(..) {
            if let Some(drawn) = old.spray.drawn {
                commands.entity(drawn.entity).despawn();
            }
        }
        zone.clone_into(&mut state.zone);
        state.entered = now;
        state.job.clear();
        match settings.0.installed_client {
            InstalledClient::Titanium => {
                if !zone.is_empty()
                    && let Some(dir) = settings.0.eq_directory.clone()
                {
                    let zone = zone.to_owned();
                    state.job.start(0, move || {
                        placements(&dir, &zone).unwrap_or_else(|e| {
                            warn!("Environment particle list for {zone}: {e}");
                            Vec::new()
                        })
                    });
                }
            }
            InstalledClient::EqMac | InstalledClient::Rof2 => {}
        }
    }
    if let Some(loaded) = state.job.poll(Some(0)) {
        state.emitters = loaded;
    }
    let Some(eye) = camera.iter().next() else {
        return;
    };
    let facing = (eye.right().into(), eye.up().into());
    let near = 2.0 * f32::from(1 + options.options.environment_particle_near_clip.min(3));
    let opacity = f32::from(options.options.environment_particle_opacity.min(100)) / 100.0;
    let rate = rate_scale(options.options.environment_particle_density);
    let elapsed = now - state.entered;
    let mut room =
        TOTAL_CAP.saturating_sub(state.emitters.iter().map(|s| s.spray.particles.len()).sum());
    for placed in &mut state.emitters {
        let spray = &mut placed.spray;
        let births = if elapsed < placed.seconds && opacity > 0.0 {
            rate
        } else {
            0.0
        };
        spray.particles.step(
            &spray.emitter,
            placed.position,
            time.delta_secs().min(0.1),
            births,
            &mut room,
        );
        if spray.particles.len() == 0 && spray.drawn.is_none() {
            continue;
        }
        draw(
            &mut commands,
            spray,
            (&mut pictures, &mut materials, &mut images),
            &mut meshes,
            (facing, &bevy::camera::visibility::RenderLayers::layer(0)),
            (
                if rate > 0.0 { opacity } else { 0.0 },
                Some((eye.translation(), near * near)),
            ),
        );
    }
}

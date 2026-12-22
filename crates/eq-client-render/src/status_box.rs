//! The status box: what the client has to say where the official one has no
//! window, and the developer's readings.
use crate::{camera, entities, interact, keys, motion, notices, online, options, real_clock};
use bevy::prelude::*;
use eq_client_core::world_position;
use eq_client_state::ViewerSettings;
use eq_client_world::scene::{Player, SceneInfo};

/// The status box's text.
#[derive(Component)]
pub(crate) struct HudText;

/// Shows the status line and what the player can use here, and the
/// developer's readings (the zone's short name among them) only when the
/// debug overlay is on. With nothing to show, the box hides.
pub(crate) fn update_hud(
    (motion, real): (Res<motion::Controls>, real_clock::RealClock),
    (scene, settings, notices, map): (
        Res<SceneInfo>,
        Res<ViewerSettings>,
        Res<notices::Lines>,
        Res<keys::KeyMap>,
    ),
    nearby: Res<entities::NearbyEntities>,
    online: Res<online::OnlineState>,
    players: Query<&Transform, With<Player>>,
    mut labels: Query<(&mut Text, &mut Visibility), With<HudText>>,
    (free, options): (
        Query<(), With<camera::FreeCamera>>,
        Option<Res<options::OptionsState>>,
    ),
) {
    let (Ok(player), Ok((mut label, mut visibility))) = (players.single(), labels.single_mut())
    else {
        return;
    };
    let mut lines = vec![notices.hud_status().to_owned()];
    if !free.is_empty() {
        lines.push(map.named(keys::Act::FreeCamera, "Free camera - return to character"));
    }
    let nearest = interact::nearest(&online, real.now());
    // Where the key casts the centre ray, the nearest thing is not what it
    // uses, so it is not offered (the program shows no such hint).
    let by_ray = interact::by_ray(&online, &interact::qol(options.as_deref()));
    lines.push(match nearest.as_ref().filter(|_| !by_ray) {
        Some(interact::Use::Door(..)) => map.help(&[(keys::Act::Use, "use the door")]),
        Some(interact::Use::Object(_)) => {
            map.help(&[(keys::Act::Use, "pick up or open what is here")])
        }
        None => String::new(),
    });
    if settings.0.debug_overlay {
        lines.push(scene.zone_name.clone());
        let position = world_position(player.translation.to_array(), 0.0);
        lines.push(format!(
            "{:.0}, {:.0}, {:.0}",
            position.x, position.y, position.z
        ));
        lines.push(movement_help(&online, &motion, &map));
        lines.push(format!("Nearby entities: {}", nearby.rendered.len()));
        if let Some(interact::Use::Door(id, model)) = nearest {
            lines.push(format!("Door {id} ({model})"));
        }
    }
    let text = lines
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    // The official client has no such box, so it shows only while it has
    // something to say.
    let wanted = if text.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    if *visibility != wanted {
        *visibility = wanted;
    }
    if label.0 != text {
        label.0 = text;
    }
}

/// The movement mode and its keys, for the debug overlay.
fn movement_help(
    online: &online::OnlineState,
    motion: &motion::Controls,
    map: &keys::KeyMap,
) -> String {
    use keys::Act;
    let moving = !online.enabled || motion.granted.speed.is_some();
    let mode = if !online.enabled {
        "Offline"
    } else if motion.granted.speed.is_none() {
        // Zoning, dead or rooted: the session grants movement again once
        // it is over.
        "Movement paused"
    } else if motion.choices.walking {
        "Walking"
    } else {
        "Running"
    };
    let mut acts = Vec::new();
    if moving {
        acts.push((Act::Jump, "jump"));
    }
    if online.enabled && motion.granted.walk_speed.is_some() {
        acts.push((
            Act::Walk,
            if motion.choices.walking {
                "run"
            } else {
                "walk"
            },
        ));
    }
    let keys = map.help(&acts);
    [mode, &keys, "Right-drag: orbit", "Wheel: zoom"]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" | ")
}

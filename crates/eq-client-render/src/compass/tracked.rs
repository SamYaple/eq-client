//! Passive tracked bearings in the existing compass client area.
use super::Strip;
use crate::{
    map::{MapMotion, WatchState},
    online::OnlineState,
    options::OptionsState,
    windows::WindowId,
};
use bevy::{prelude::*, ui::FocusPolicy};
use eq_client_core::{Capability, WorldPosition, qol::Fix};
use std::collections::BTreeMap;

/// The authored client rectangle clips the markers just as it clips the strips.
#[derive(Component)]
pub(super) struct Area;

#[derive(Component)]
pub(super) struct Fallback;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hint {
    Tick,
    Left,
    Right,
    Back,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Bearing {
    pub(super) x: f32,
    pub(super) hint: Hint,
}

/// World X increases to the west; strip positions increase to the right.
/// Keep the strip's heading quantization and its north-letter origin.
/// An off-strip hint names a turn, never a falsely clamped bearing.
pub(super) fn bearing(player: WorldPosition, target: WorldPosition, width: f32) -> Option<Bearing> {
    const NORTH_TICK: f32 = 146.5;
    const POINTER: f32 = 48.5;
    let delta = Vec2::new(target.x - player.x, target.y - player.y);
    if !delta.is_finite()
        || delta.length_squared() <= f32::EPSILON
        || !player.heading.is_finite()
        || !width.is_finite()
        || width < 8.0
    {
        return None;
    }
    let heading = delta.x.atan2(delta.y) / std::f32::consts::TAU * 512.0;
    let turn = (player.heading - heading + 256.0).rem_euclid(512.0) - 256.0;
    if (turn.abs() - 256.0).abs() < 0.001 {
        return Some(Bearing {
            x: POINTER.min(width - 3.0),
            hint: Hint::Back,
        });
    }
    let x = (NORTH_TICK - heading * (180.0 / 512.0) + Strip::First.left(player.heading))
        .rem_euclid(180.0);
    // Select the same repeat as the visible strip around the fixed pointer.
    let x = if x > POINTER + 90.0 { x - 180.0 } else { x };
    let (x, hint) = if (1.0..=width - 1.0).contains(&x) {
        (x, Hint::Tick)
    } else if turn < 0.0 {
        (3.0, Hint::Left)
    } else {
        (width - 3.0, Hint::Right)
    };
    Some(Bearing { x, hint })
}

fn enabled(online: &OnlineState, options: &OptionsState, watches: &WatchState) -> bool {
    let world = online.world();
    options.options.qol.on(Fix::TrackedCompass)
        && watches.has_names()
        && world.in_world()
        && world.connected()
        && !online.scene_loading()
        && world.can(Capability::GameplayDepartures)
}

/// No standalone HUD is created. A pre-existing unskinned Compass frame may
/// hold a small passive row; removing the option or all watches removes that row.
pub(super) fn fallback(
    mut commands: Commands,
    state: (Res<OnlineState>, Res<OptionsState>, Res<WatchState>),
    frames: Query<(
        Entity,
        &WindowId,
        Option<&crate::skinned::Drawn>,
        Option<&Children>,
    )>,
    rows: Query<Entity, With<Fallback>>,
) {
    let active = enabled(&state.0, &state.1, &state.2);
    for (frame, id, authored, children) in &frames {
        if *id != WindowId::Compass {
            continue;
        }
        let row = children
            .into_iter()
            .flatten()
            .copied()
            .find(|child| rows.contains(*child));
        if !active || authored.is_some() {
            if let Some(row) = row {
                commands.entity(row).despawn();
            }
        } else if row.is_none() {
            commands.entity(frame).with_child((
                Area,
                Fallback,
                FocusPolicy::Pass,
                bevy::picking::Pickable::IGNORE,
                Node {
                    width: px(98),
                    height: px(8),
                    flex_shrink: 0.0,
                    overflow: Overflow::clip(),
                    ..default()
                },
            ));
        }
    }
}

#[derive(Component)]
pub(super) struct Marker {
    area: Entity,
    admission: u64,
    pub(super) id: u16,
    revision: u64,
}

struct Placement {
    marker: Marker,
    bearing: Bearing,
    top: f32,
}

/// Two rows distinguish coincident bearings where the compact strip has room.
/// They sit below the letters and away from the fixed needle at the top.
fn lane(earlier: &[Bearing], point: Bearing, height: f32) -> f32 {
    let count = earlier
        .iter()
        .filter(|p| p.hint == point.hint && (p.x - point.x).abs() < 3.0)
        .count();
    (height - if count.is_multiple_of(2) { 6.0 } else { 3.0 }).max(0.0)
}

fn style(point: Bearing, top: f32) -> (Node, BackgroundColor, BorderColor, UiTransform) {
    let tick = point.hint == Hint::Tick;
    let angle = match point.hint {
        Hint::Tick => 0.0,
        Hint::Left => 45.0,
        Hint::Right => -135.0,
        Hint::Back => -45.0,
    };
    // One extra logical pixel across a tick; half a pixel more ink on each
    // chevron arm. Bearing centres, lanes and chevron bounds stay fixed.
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(point.x - 1.5),
            top: px(top),
            width: px(3),
            height: px(3),
            border: if tick {
                UiRect::ZERO
            } else {
                UiRect {
                    left: px(1.5),
                    bottom: px(1.5),
                    ..default()
                }
            },
            ..default()
        },
        BackgroundColor(if tick {
            crate::map::TRACKED_INK
        } else {
            Color::NONE
        }),
        BorderColor::all(crate::map::TRACKED_INK),
        UiTransform::from_rotation(Rot2::degrees(angle)),
    )
}

/// Reconcile against the current snapshot every frame, including stop, ID reuse,
/// corpse replacement and admission changes; no stale screen entity is authority.
pub(super) fn draw(
    mut commands: Commands,
    state: (
        Res<OnlineState>,
        Res<OptionsState>,
        Res<WatchState>,
        Res<MapMotion>,
    ),
    areas: Query<(Entity, &Node), With<Area>>,
    mut old: Query<(Entity, &Marker, &Node, &UiTransform, &mut Visibility)>,
) {
    let (online, options, watches, motion) = (&state.0, &state.1, &state.2, &state.3);
    let world = online.world();
    let mut wanted = BTreeMap::new();
    if enabled(online, options, watches)
        && let (Some(admission), Some(player), Some(own)) =
            (world.session_id(), motion.player(world), world.player())
    {
        for (area, node) in &areas {
            let (Val::Px(width), Val::Px(height)) = (node.width, node.height) else {
                continue;
            };
            if !height.is_finite() || height < 6.0 {
                continue;
            }
            let mut earlier = Vec::new();
            for spawn in world.spawns().values() {
                let target = &spawn.state;
                if target.spawn_id == own.spawn_id || !watches.tracks(&target.name) {
                    continue;
                }
                let Some(point) = bearing(player, target.position, width) else {
                    continue;
                };
                let top = lane(&earlier, point, height);
                earlier.push(point);
                wanted.insert(
                    (area, target.spawn_id),
                    Placement {
                        marker: Marker {
                            area,
                            admission,
                            id: target.spawn_id,
                            revision: spawn.revision,
                        },
                        bearing: point,
                        top,
                    },
                );
            }
        }
    }
    for (entity, marker, node, transform, mut visibility) in &mut old {
        let key = (marker.area, marker.id);
        if let Some(place) = wanted.get(&key)
            && marker.admission == place.marker.admission
            && marker.revision == place.marker.revision
        {
            let style = style(place.bearing, place.top);
            if node.left != style.0.left
                || node.top != style.0.top
                || node.width != style.0.width
                || node.border != style.0.border
                || transform.rotation != style.3.rotation
            {
                commands.entity(entity).insert(style);
            }
            visibility.set_if_neq(Visibility::Inherited);
            wanted.remove(&key);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
            commands.entity(entity).despawn();
        }
    }
    for place in wanted.into_values() {
        let parent = place.marker.area;
        commands.entity(parent).with_child((
            place.marker,
            style(place.bearing, place.top),
            FocusPolicy::Pass,
            bevy::picking::Pickable::IGNORE,
            ZIndex(1),
            Visibility::Inherited,
        ));
    }
}

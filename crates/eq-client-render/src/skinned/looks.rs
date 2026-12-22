//! The official client's look for each skinned window's background, as the
//! character last saved it: how opaque it is, the skin's texture in a tint
//! or a flat colour instead, and how it fades while the pointer is away.
//! Read only through `ViewerConfig::official_settings`, so a client
//! generation without a checked reader keeps the skin's look, and nothing is
//! written back.
use super::WindowId;
use bevy::{prelude::*, window::PrimaryWindow};
use eq_client_assets::ui::WindowLook;
use std::{collections::BTreeMap, time::Duration};

/// Each window's background as the character saved it.
#[derive(Resource, Default)]
pub(crate) struct Looks {
    looks: BTreeMap<WindowId, WindowLook>,
    locks: BTreeMap<WindowId, bool>,
}

/// A skinned window's background, which its look tints and fades.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Backdrop(pub(crate) WindowId);

/// A position lock installed here, rather than owned by another window feature.
#[derive(Component)]
pub(crate) struct InstalledLock;

/// Reads the character's window looks again when the character or world
/// changes, and only then.
pub(crate) fn load(
    profile: Res<crate::profile_files::Profile>,
    settings: Res<crate::ViewerSettings>,
    mut looks: ResMut<Looks>,
) {
    if !profile.is_changed() {
        return;
    }
    let saved = profile
        .names()
        .zip(settings.0.official_settings())
        .map(|((character, world), official)| official.window_looks(character, world))
        .unwrap_or_default();
    let immovable = profile
        .names()
        .zip(settings.0.official_settings())
        .map(|((character, world), official)| official.window_locks(character, world))
        .unwrap_or_default();
    looks.locks = WindowId::ALL
        .into_iter()
        .chain(WindowId::bags())
        .filter_map(|id| {
            let section = id.section()?;
            immovable
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&section))
                .map(|(_, locked)| (id, *locked))
        })
        .collect();
    looks.looks = WindowId::ALL
        .into_iter()
        .chain(WindowId::bags())
        .filter_map(|id| {
            let section = id.section()?;
            let look = saved
                .iter()
                .find(|look| look.window.eq_ignore_ascii_case(&section))?;
            Some((id, look.clone()))
        })
        .collect();
}

/// Applies installed position locks to newly built frames as well as reloads.
#[allow(clippy::type_complexity)] // Bevy system wrappers.
pub(crate) fn lock(
    mut commands: Commands,
    looks: Res<Looks>,
    frames: Query<
        (
            Entity,
            &WindowId,
            Has<InstalledLock>,
            Has<crate::windows::PositionLocked>,
        ),
        With<crate::windows::Frame>,
    >,
) {
    for (entity, id, ours, locked) in &frames {
        // The map's lock is already managed by its own saved controls.
        if *id == WindowId::Map {
            continue;
        }
        if looks.locks.get(id) == Some(&true) {
            if !locked {
                commands
                    .entity(entity)
                    .insert((InstalledLock, crate::windows::PositionLocked));
            }
        } else if ours {
            commands
                .entity(entity)
                .remove::<(InstalledLock, crate::windows::PositionLocked)>();
        }
    }
}

/// The opacity a look gives its window's background: its own while the
/// pointer is on the window; where it fades, the share of its own that it
/// fades to, reached over its duration once the pointer has been away its
/// delay. The program draws the product of the two (0x5a1070), so its Window
/// Transparency slider (0x5aee00) shows at once on every window, the ones the
/// pointer is away from included.
///
/// The program also multiplies by the opacity a window in use fades back to,
/// its own again, so a half-transparent window turns fainter under the
/// pointer (0x5a0e50). This client draws one in use at its own opacity.
fn opacity(look: &WindowLook, away: Option<Duration>) -> u8 {
    opacity_with(
        look.fades,
        away,
        look.delay_ms,
        look.duration_ms,
        look.alpha,
        look.fade_to_alpha,
    )
}

fn opacity_with(
    fades: bool,
    away: Option<Duration>,
    delay: u32,
    duration: u32,
    alpha: u8,
    target: u8,
) -> u8 {
    let Some(away) = away.filter(|_| fades) else {
        return alpha;
    };
    let Some(fading) = away.checked_sub(Duration::from_millis(delay.into())) else {
        return alpha;
    };
    let duration = Duration::from_millis(duration.into());
    let done = if duration.is_zero() {
        1.0
    } else {
        (fading.as_secs_f32() / duration.as_secs_f32()).min(1.0)
    };
    let from = f32::from(alpha);
    let to = from * f32::from(target) / 255.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Between two bytes.
    let alpha = (from + (to - from) * done).round().clamp(0.0, 255.0) as u8;
    alpha
}

/// Draws each skinned window's background as its look says, faded while the
/// pointer is away from the window; a window without one keeps the skin's.
pub(crate) fn dress(
    (time, looks): (Res<Time<Real>>, Res<Looks>),
    options: Option<Res<crate::options::OptionsState>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    frames: Query<(&WindowId, &UiGlobalTransform, &ComputedNode), With<crate::windows::Frame>>,
    mut backdrops: Query<(&Backdrop, Option<&mut ImageNode>, &mut BackgroundColor)>,
    mut left: Local<BTreeMap<WindowId, Duration>>,
) {
    let now = time.elapsed();
    let cursor = windows
        .single()
        .ok()
        .and_then(Window::physical_cursor_position);
    let defaults = WindowLook::new("");
    let overrides = options.as_deref().map(|s| &s.options).filter(|o| {
        o.fade_delay_ms.is_some()
            || o.fade_duration_ms.is_some()
            || o.window_alpha.is_some()
            || o.fade_to_alpha.is_some()
    });
    for (Backdrop(id), image, mut background) in &mut backdrops {
        let (texture, fill) = match looks.looks.get(id).or(overrides.map(|_| &defaults)) {
            Some(look) => {
                let over = cursor.is_some_and(|cursor| {
                    frames.iter().any(|(frame, transform, node)| {
                        frame == id && crate::windows::contains(cursor, transform, node)
                    })
                });
                // Since when the pointer has been away from the window.
                let away = if over {
                    left.remove(id);
                    None
                } else {
                    Some(now.saturating_sub(*left.entry(*id).or_insert(now)))
                };
                let alpha = if let Some(o) = overrides {
                    opacity_with(
                        look.fades,
                        away,
                        o.fade_delay_ms.map_or(look.delay_ms, u32::from),
                        o.fade_duration_ms.map_or(look.duration_ms, u32::from),
                        o.window_alpha
                            .and_then(|v| u8::try_from(v).ok())
                            .unwrap_or(look.alpha),
                        o.fade_to_alpha
                            .and_then(|v| u8::try_from(v).ok())
                            .unwrap_or(look.fade_to_alpha),
                    )
                } else {
                    opacity(look, away)
                };
                // The tint colours the flat fill. Whether it also colours the
                // skin's texture is not known: two windows on the PC this was
                // written on keep a tint with the texture (counted), so the
                // texture keeps its own colours until a recording says.
                if look.flat {
                    let [red, green, blue] = look.tint;
                    (Color::NONE, Color::srgba_u8(red, green, blue, alpha))
                } else {
                    (Color::srgba_u8(255, 255, 255, alpha), Color::NONE)
                }
            }
            None => (Color::WHITE, Color::NONE),
        };
        if let Some(mut image) = image
            && image.color != texture
        {
            image.color = texture;
        }
        if background.0 != fill {
            background.0 = fill;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(alpha: u8, fade_to_alpha: u8) -> WindowLook {
        WindowLook {
            window: "MainChat".into(),
            alpha,
            fades: true,
            fade_to_alpha,
            delay_ms: 2000,
            duration_ms: 500,
            flat: true,
            tint: [0, 0, 0],
        }
    }

    #[test]
    fn a_background_fades_once_the_pointer_has_been_away_its_delay() {
        let look = look(255, 55);
        let away = |ms| Some(Duration::from_millis(ms));
        // In use, and for its delay after, it keeps its own opacity.
        assert_eq!(opacity(&look, None), 255);
        assert_eq!(opacity(&look, away(1999)), 255);
        // Halfway through the fade, halfway there; then there.
        assert_eq!(opacity(&look, away(2250)), 155);
        assert_eq!(opacity(&look, away(9000)), 55);
        // What it fades to is a share of its own opacity.
        let sheer = WindowLook {
            alpha: 128,
            ..look.clone()
        };
        assert_eq!(opacity(&sheer, away(9000)), 28);
        // A window that does not fade keeps its opacity.
        let still = WindowLook {
            fades: false,
            ..look
        };
        assert_eq!(opacity(&still, away(9000)), 255);
    }

    #[test]
    fn installed_locks_follow_new_frames_and_release_only_locks_they_own() {
        let mut app = crate::testing::app();
        app.add_systems(Update, lock);
        app.world_mut()
            .resource_mut::<Looks>()
            .locks
            .insert(WindowId::Loot, true);
        let frame = app
            .world_mut()
            .spawn((
                Node::default(),
                crate::windows::Frame::default(),
                WindowId::Loot,
            ))
            .id();
        let other = app
            .world_mut()
            .spawn((
                Node::default(),
                crate::windows::Frame::default(),
                WindowId::Inventory,
                crate::windows::PositionLocked,
            ))
            .id();
        app.update();
        assert!(
            app.world()
                .get::<crate::windows::PositionLocked>(frame)
                .is_some()
        );
        app.world_mut().resource_mut::<Looks>().locks.clear();
        app.update();
        assert!(
            app.world()
                .get::<crate::windows::PositionLocked>(frame)
                .is_none()
        );
        assert!(
            app.world()
                .get::<crate::windows::PositionLocked>(other)
                .is_some()
        );
    }

    #[test]
    fn saved_and_option_alpha_change_the_backdrop_without_dimming_content() {
        for flat in [false, true] {
            let mut app = crate::testing::app();
            app.add_systems(Update, dress);
            let look = WindowLook {
                window: "LootWnd".into(),
                alpha: 96,
                fades: false,
                flat,
                tint: [17, 31, 49],
                ..WindowLook::new("")
            };
            app.world_mut()
                .resource_mut::<Looks>()
                .looks
                .insert(WindowId::Loot, look);
            let backdrop = app
                .world_mut()
                .spawn((
                    Node::default(),
                    Backdrop(WindowId::Loot),
                    ImageNode::default(),
                ))
                .id();
            let content = app
                .world_mut()
                .spawn((Text::new("An item"), TextColor(Color::WHITE)))
                .id();
            app.world_mut().entity_mut(backdrop).add_child(content);
            for (override_alpha, expected) in
                [(None, 96), (Some(37), 37), (Some(0), 0), (Some(255), 255)]
            {
                app.world_mut()
                    .resource_mut::<crate::options::OptionsState>()
                    .options
                    .window_alpha = override_alpha;
                app.update();
                let image = app.world().get::<ImageNode>(backdrop).unwrap();
                let background = app.world().get::<BackgroundColor>(backdrop).unwrap();
                if flat {
                    assert_eq!(image.color, Color::NONE);
                    assert_eq!(background.0, Color::srgba_u8(17, 31, 49, expected));
                } else {
                    assert_eq!(image.color, Color::srgba_u8(255, 255, 255, expected));
                    assert_eq!(background.0, Color::NONE);
                }
                assert_eq!(
                    app.world().get::<TextColor>(content).unwrap().0,
                    Color::WHITE
                );
            }
        }
    }

    /// A window left as the program opens it fades to its whole opacity, so
    /// the slider reaches one the pointer has been away from for long.
    #[test]
    fn window_transparency_shows_at_once_on_a_window_the_pointer_is_away_from() {
        let mut app = crate::testing::app();
        app.add_systems(Update, dress);
        let backdrop = app
            .world_mut()
            .spawn((
                Node::default(),
                Backdrop(WindowId::Loot),
                ImageNode::default(),
            ))
            .id();
        for alpha in [200, 128, 0, 255] {
            app.world_mut()
                .resource_mut::<crate::options::OptionsState>()
                .options
                .window_alpha = Some(alpha);
            app.update();
            let shown = |app: &App| app.world().get::<ImageNode>(backdrop).unwrap().color;
            let wanted = Color::srgba_u8(255, 255, 255, u8::try_from(alpha).unwrap());
            assert_eq!(shown(&app), wanted);
            // And it stays there past the delay and the fade.
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .advance_by(Duration::from_secs(10));
            app.update();
            assert_eq!(shown(&app), wanted);
        }
    }

    #[test]
    fn option_fade_uses_the_same_delay_and_duration_as_the_saved_background() {
        let mut app = crate::testing::app();
        app.add_systems(Update, dress);
        app.world_mut()
            .resource_mut::<Looks>()
            .looks
            .insert(WindowId::Loot, look(255, 55));
        {
            let mut options = app
                .world_mut()
                .resource_mut::<crate::options::OptionsState>();
            options.options.fade_delay_ms = Some(100);
            options.options.fade_duration_ms = Some(200);
            options.options.window_alpha = Some(200);
            options.options.fade_to_alpha = Some(40);
        }
        let backdrop = app
            .world_mut()
            .spawn((Node::default(), Backdrop(WindowId::Loot)))
            .id();
        // No pointer over this frame: the first update starts the away clock.
        app.update();
        for (advance, expected) in [(99, 200), (1, 200), (100, 116), (100, 31), (1000, 31)] {
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .advance_by(Duration::from_millis(advance));
            app.update();
            assert_eq!(
                app.world().get::<BackgroundColor>(backdrop).unwrap().0,
                Color::srgba_u8(0, 0, 0, expected)
            );
        }
    }
}

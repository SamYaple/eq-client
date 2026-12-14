//! Keep window UI independent of the world rectangle.
use super::{State, model::ViewRect};
use bevy::{
    camera::{
        CameraOutputMode, CameraUpdateSystems, Viewport,
        visibility::{RenderLayers, VisibilitySystems},
    },
    picking::Pickable,
    prelude::*,
    render::render_resource::BlendState,
    ui::{FocusPolicy, IsDefaultUiCamera, UiSystems, UiTargetCamera},
    window::PrimaryWindow,
};

/// A projected label or number, clipped and positioned in the world viewport.
#[derive(Component)]
pub(crate) struct WorldOverlay;

#[derive(Component)]
struct OverlayRoot;
#[derive(Component)]
struct HudCamera;
#[derive(Component)]
struct Border(usize);

/// The world projection is final before labels and UI layout consume it.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Ready;

fn hud(mut commands: Commands) {
    let camera = commands
        .spawn((
            HudCamera,
            Camera2d,
            IsDefaultUiCamera,
            Camera {
                order: 1,
                // The world can switch between LDR and HDR. Clear this view's
                // intermediate to transparent and blend its premultiplied UI
                // onto the completed output; loading an LDR intermediate can
                // otherwise overwrite the current HDR world with stale pixels.
                clear_color: ClearColorConfig::Custom(Color::NONE),
                output_mode: CameraOutputMode::Write {
                    blend_state: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    clear_color: ClearColorConfig::None,
                },
                ..default()
            },
            RenderLayers::none(),
            Msaa::Off,
        ))
        .id();
    for side in 0..4 {
        commands.spawn((
            Border(side),
            UiTargetCamera(camera),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(i32::MIN),
            FocusPolicy::Pass,
            Pickable::IGNORE,
        ));
    }
}

fn set_view(camera: &mut Camera, rect: ViewRect, size: UVec2) -> bool {
    // A zero extent is valid command state but must never reach a GPU viewport.
    camera.is_active = !rect.empty();
    let viewport = if rect == ViewRect::full((size.x, size.y)) || rect.empty() {
        None
    } else {
        Some(Viewport {
            physical_position: UVec2::new(rect.x, rect.y),
            physical_size: UVec2::new(rect.width, rect.height),
            ..default()
        })
    };
    let same = match (&camera.viewport, &viewport) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.physical_position == b.physical_position
                && a.physical_size == b.physical_size
                && a.depth == b.depth
        }
        _ => false,
    };
    if !same {
        camera.viewport = viewport;
    }
    !same
}

/// Apply early so the outline allocates its mask for this frame's world size.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are wrappers.
pub(crate) fn prepare(
    state: Res<State>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cameras: Query<&mut Camera, With<crate::OrbitCamera>>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let size = window.physical_size();
    for mut camera in &mut cameras {
        set_view(&mut camera, state.at(size), size);
    }
}

/// Bevy scales then crops explicit viewports on a DPI change. Our saved
/// rectangles are physical pixels, with extent-first clamping instead. Restore
/// that rectangle after its camera update and refresh the same public projection
/// matrix before frusta, rays and UI use it. Target information and the engine's
/// change-detection caches remain owned by Bevy.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are wrappers.
fn finish(
    state: Res<State>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cameras: Query<(&mut Camera, &mut Projection), With<crate::OrbitCamera>>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let size = window.physical_size();
    for (mut camera, mut projection) in &mut cameras {
        let corrected = set_view(&mut camera, state.at(size), size);
        if corrected
            && camera.is_active
            && let Some(size) = camera.logical_viewport_size()
        {
            projection.update(size.x, size.y);
            camera.computed.clip_from_view = camera.sub_camera_view.as_ref().map_or_else(
                || projection.get_clip_from_view(),
                |sub| projection.get_clip_from_view_for_sub(sub),
            );
        }
    }
}

/// Convert a projected window point to the world overlay parent's UI coordinates.
pub(crate) fn local(camera: &Camera, at: Vec2, ui_scale: f32) -> Option<Vec2> {
    let rect = camera.logical_viewport_rect()?;
    (camera.is_active
        && rect.width() > 0.0
        && rect.height() > 0.0
        && ui_scale.is_finite()
        && ui_scale > 0.0)
        .then_some((at - rect.min) / ui_scale)
}

/// Four disjoint physical rectangles outside the view; an empty view fills all.
fn borders(size: UVec2, view: ViewRect) -> [URect; 4] {
    if view.empty() {
        return [
            URect::from_corners(UVec2::ZERO, size),
            URect::default(),
            URect::default(),
            URect::default(),
        ];
    }
    let right = view.x + view.width;
    let bottom = view.y + view.height;
    [
        URect::from_corners(UVec2::ZERO, UVec2::new(size.x, view.y)),
        URect::from_corners(UVec2::new(0, bottom), size),
        URect::from_corners(UVec2::new(0, view.y), UVec2::new(view.x, bottom)),
        URect::from_corners(UVec2::new(right, view.y), UVec2::new(size.x, bottom)),
    ]
}

#[allow(clippy::needless_pass_by_value)] // Bevy queries.
fn layout(
    mut commands: Commands,
    (windows, scale): (Query<&Window, With<PrimaryWindow>>, Option<Res<UiScale>>),
    state: Res<State>,
    main: Query<(Entity, &Camera), With<crate::OrbitCamera>>,
    mut roots: Query<(Entity, &mut UiTargetCamera, &mut Visibility), With<OverlayRoot>>,
    overlays: Query<(Entity, Option<&ChildOf>), With<WorldOverlay>>,
    mut panels: Query<(&Border, &mut Node, &mut Visibility), Without<OverlayRoot>>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let size = window.physical_size();
    let view = state.at(size);
    let factor = window.scale_factor() * scale.as_ref().map_or(1.0, |scale| scale.0);
    let sides = borders(size, view);
    for (side, mut node, mut visibility) in &mut panels {
        let rect = sides[side.0];
        let origin = rect.min.as_vec2() / factor;
        let size = rect.size().as_vec2() / factor;
        node.left = px(origin.x);
        node.top = px(origin.y);
        node.width = px(size.x);
        node.height = px(size.y);
        *visibility = if size.x > 0.0 && size.y > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    let Ok((main, camera)) = main.single() else {
        for (_, _, mut visibility) in &mut roots {
            *visibility = Visibility::Hidden;
        }
        return;
    };
    let visible = if camera.is_active {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let root = if let Ok((root, mut target, mut visibility)) = roots.single_mut() {
        target.0 = main;
        *visibility = visible;
        root
    } else {
        commands
            .spawn((
                OverlayRoot,
                UiTargetCamera(main),
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    overflow: Overflow::clip(),
                    ..default()
                },
                FocusPolicy::Pass,
                Pickable::IGNORE,
                visible,
            ))
            .id()
    };
    for (entity, parent) in &overlays {
        if parent.is_none_or(|parent| parent.parent() != root) {
            commands.entity(root).add_child(entity);
        }
    }
}

pub(super) fn register(app: &mut App) {
    app.add_systems(Startup, hud)
        .add_systems(Update, prepare.in_set(crate::Stage::Present))
        .add_systems(
            PostUpdate,
            finish
                .in_set(Ready)
                .after(CameraUpdateSystems)
                .before(VisibilitySystems::UpdateFrusta)
                .before(UiSystems::Prepare),
        )
        .add_systems(
            PostUpdate,
            layout
                .after(Ready)
                .after(crate::names::update)
                .after(crate::combat_text::update)
                .before(UiSystems::Prepare),
        );
}

#[cfg(test)]
mod tests;

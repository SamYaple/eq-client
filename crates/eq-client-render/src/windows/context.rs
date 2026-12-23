//! Context actions on a window's background or title bar. Controls inside
//! the frame retain their own secondary-click actions.
use super::{
    DragHandle, Frame, KeepsPress, Layouts, Minimize, WindowId,
    pointer::{Point, Pointer, PointerUi},
};
use crate::controls_base::Button;
use crate::{clicks::Clicks, escape::Escape, options::OptionsState, theme};
use bevy::{prelude::*, window::PrimaryWindow};
use eq_client_core::options::Toggle;

#[derive(Resource, Default)]
/// The open menu, its window, and the pointer that opened it.
pub(crate) struct ContextMenu(Option<(Entity, Entity, Point)>);

impl ContextMenu {
    pub(crate) const fn is_open(&self) -> bool {
        self.0.is_some()
    }
}

#[derive(Component)]
struct ResetPosition;
#[derive(Component)]
struct Dismiss;
/// Shows or hides the pets' bars in the menu's window, by its option.
#[derive(Component, Clone, Copy)]
struct PetBars(Toggle);

pub(crate) fn install(app: &mut App) {
    app.init_resource::<ContextMenu>().add_systems(
        Update,
        input
            .after(crate::escape::Routed)
            .in_set(crate::Stage::Route),
    );
}

fn input(
    mut commands: Commands,
    (options, escape, scale): (Res<OptionsState>, Res<Escape>, Option<Res<UiScale>>),
    (mouse, pointer, ui): (Res<ButtonInput<MouseButton>>, Pointer, PointerUi),
    windows: Query<&Window, With<PrimaryWindow>>,
    (handles, frames): (Query<&DragHandle>, Query<(&WindowId, &Frame, &Node)>),
    (reset, dismiss, pet_bars): (Clicks<ResetPosition>, Clicks<Dismiss>, Clicks<PetBars>),
    mut menu: ResMut<ContextMenu>,
) {
    let window = windows.single().ok();
    let point = pointer.point();
    if let Some((panel, frame, opener)) = menu.0 {
        let visible = frames
            .get(frame)
            .is_ok_and(|(_, _, node)| node.display != Display::None);
        if reset.any() && visible && options.options.context_menus && window.is_some() {
            commands.queue(move |world: &mut World| reset_position(world, frame));
        }
        if let Some(PetBars(bars)) = pet_bars.iter().next().copied() {
            commands.queue(move |world: &mut World| {
                let mut options = world.resource_mut::<OptionsState>();
                let on = options.options.get(bars);
                options.options.set(bars, !on);
            });
        }
        // A script's press elsewhere leaves a menu the player opened.
        let dismisses = opener.yields_to(point);
        let outside = mouse.just_pressed(MouseButton::Left)
            && dismisses
            && point
                .and_then(|point| ui.top_at(point.at))
                .is_none_or(|hit| !ui.descends_from(hit, panel));
        if reset.any()
            || dismiss.any()
            || pet_bars.any()
            || outside
            || !options.options.context_menus
            || window.is_none()
            || !visible
            || *escape == Escape::ContextMenu
            || dismisses && mouse.just_pressed(MouseButton::Right)
        {
            commands.entity(panel).despawn();
            menu.0 = None;
        }
        return;
    }
    if !options.options.context_menus || !mouse.just_pressed(MouseButton::Right) {
        return;
    }
    let Some(window) = window else {
        return;
    };
    let Some(point) = point else {
        return;
    };
    let Some(frame) = ui
        .top_at(point.at)
        .and_then(|hit| handles.get(hit).ok())
        .map(|handle| handle.0)
    else {
        return;
    };
    let Ok((id, state, _)) = frames.get(frame) else {
        return;
    };
    if !id.describe().persists || *id == WindowId::ServerDialog {
        return;
    }
    let ui_scale = scale.as_deref().map_or(1.0, |scale| scale.0);
    let logical = point.at / (window.scale_factor() * ui_scale);
    let bounds = Vec2::new(window.width(), window.height()) / ui_scale;
    let panel = commands
        .spawn((
            KeepsPress,
            Button,
            Name::new("Window context menu"),
            GlobalZIndex(852),
            Node {
                position_type: PositionType::Absolute,
                left: px(logical.x.min((bounds.x - 160.0).max(0.0))),
                top: px(logical.y.min((bounds.y - 96.0).max(0.0))),
                width: px(160),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(theme::COVER),
        ))
        .with_children(|ui| items(ui, (frame, *id, state), &options))
        .id();
    menu.0 = Some((panel, frame, point));
}

/// What the menu of this window offers.
fn items(
    ui: &mut ChildSpawnerCommands,
    (frame, id, state): (Entity, WindowId, &Frame),
    options: &OptionsState,
) {
    theme::button_with(
        ui,
        ResetPosition,
        "Reset window position",
        theme::Size::Small,
    );
    if id.can_minimize() {
        theme::button_with(
            ui,
            (Minimize(frame), Dismiss),
            if state.minimized() {
                "Restore window"
            } else {
                "Minimize window"
            },
            theme::Size::Small,
        );
    }
    if let Some(bars) = id.describe().pet_bars {
        let words = if options.options.get(bars) {
            "Hide pet bars"
        } else {
            "Show pet bars"
        };
        theme::button_with(ui, PetBars(bars), words, theme::Size::Small);
    }
}

fn reset_position(world: &mut World, entity: Entity) {
    let Ok((id, mut frame, mut node)) = world
        .query::<(&WindowId, &mut Frame, &mut Node)>()
        .get_mut(world, entity)
    else {
        return;
    };
    let id = *id;
    frame.placed = false;
    frame.clear_size(&mut node);
    id.describe().placement.apply(&mut node);
    if let Some(mut layouts) = world.get_resource_mut::<Layouts>() {
        layouts.0.remove(&id);
    }
    world.entity_mut(entity).remove::<crate::skinned::Drawn>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ui::ComputedStackIndex;

    #[test]
    fn only_enabled_secondary_clicks_on_the_frame_open_its_menu() {
        let mut app = crate::testing::app();
        app.init_resource::<ContextMenu>()
            .add_systems(Update, input);
        let size = Vec2::splat(100.0);
        let surface = || {
            (
                ComputedNode {
                    size,
                    inverse_scale_factor: 1.0,
                    ..default()
                },
                Node::default(),
                UiGlobalTransform::default(),
                InheritedVisibility::VISIBLE,
            )
        };
        let frame = app
            .world_mut()
            .spawn((WindowId::Inventory, Frame::default(), surface()))
            .id();
        app.world_mut().entity_mut(frame).insert(DragHandle(frame));
        let w = app.world_mut();
        w.query::<&mut Window>()
            .single_mut(w)
            .unwrap()
            .set_cursor_position(Some(Vec2::splat(10.0)));
        let right_click = |app: &mut App| {
            let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            mouse.reset_all();
            mouse.press(MouseButton::Right);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .reset_all();
        };
        app.world_mut()
            .resource_mut::<OptionsState>()
            .options
            .context_menus = false;
        right_click(&mut app);
        assert!(!app.world().resource::<ContextMenu>().is_open());
        app.world_mut()
            .resource_mut::<OptionsState>()
            .options
            .context_menus = true;
        let control = app
            .world_mut()
            .spawn((Button, surface(), ComputedStackIndex(42)))
            .id();
        right_click(&mut app);
        assert!(!app.world().resource::<ContextMenu>().is_open());
        app.world_mut().despawn(control);
        right_click(&mut app);
        assert!(app.world().resource::<ContextMenu>().is_open());
        *app.world_mut().resource_mut::<Escape>() = Escape::ContextMenu;
        app.update();
        assert!(!app.world().resource::<ContextMenu>().is_open());
        // Only a window with pets' bars offers to hide them.
        right_click(&mut app);
        let mut bars = app.world_mut().query_filtered::<Entity, With<PetBars>>();
        assert_eq!(bars.iter(app.world()).count(), 0);
        *app.world_mut().resource_mut::<Escape>() = Escape::ContextMenu;
        app.update();
        *app.world_mut().resource_mut::<Escape>() = Escape::default();
        app.world_mut().entity_mut(frame).insert(WindowId::Group);
        for shown in [false, true] {
            right_click(&mut app);
            let item = bars.single(app.world()).unwrap();
            // As the layout would, puts it over the frame, under the pointer.
            app.world_mut()
                .entity_mut(item)
                .insert((surface(), ComputedStackIndex(42)));
            crate::clicks::testing::click(&mut app, item);
            app.update();
            let options = &app.world().resource::<OptionsState>().options;
            assert_eq!(options.get(Toggle::GroupPetBars), shown);
            assert!(options.get(Toggle::PlayerPetBars));
            assert!(!app.world().resource::<ContextMenu>().is_open());
        }
    }
}

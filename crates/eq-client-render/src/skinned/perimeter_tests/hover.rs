//! Ordinary button factories, physical pointer focus and the tooltip's real-time clock.
use super::{SHEET, app, bounds, color_field::focus_stack, fixture};
use crate::controls_base::Interaction;
use crate::{skinned, tooltip, windows::WindowId};
use bevy::{
    input::touch::Touches,
    prelude::*,
    ui::{UiStack, ui_focus_system},
    window::PrimaryWindow,
};
use eq_client_assets::{
    sidl::{Button, ButtonLook, Piece},
    ui::Area,
};
use std::time::Duration;

fn controls(mut commands: Commands, mut art: crate::sheets::Art) {
    let piece = |y| {
        Some(Piece {
            texture: SHEET.into(),
            x: 0,
            y,
            width: 12,
            height: 6,
        })
    };
    let inside = Area {
        x: 0.,
        y: 0.,
        width: 240.,
        height: 60.,
    };
    commands
        .spawn(Node {
            width: px(240),
            height: px(60),
            ..default()
        })
        .with_children(|ui| {
            for (id, owner, x) in [
                ("AMP_CampButton", WindowId::ActionsWindow, 5.),
                ("DoneButton", WindowId::Inventory, 130.),
            ] {
                let button = Button {
                    id: Some(id.into()),
                    area: Area {
                        x,
                        y: 5.,
                        width: 90.,
                        height: 20.,
                    },
                    placed: true,
                    anchors: None,
                    look: ButtonLook {
                        normal: piece(0),
                        flyby: piece(24),
                        pressed: piece(48),
                        pressed_flyby: piece(72),
                        disabled: piece(96),
                    },
                    checkbox: false,
                    text: Some(id.into()),
                    text_color: None,
                    font: None,
                    decal: None,
                    decal_area: None,
                    decal_grid: None,
                    tooltip: Some(format!("Help for {id}")),
                };
                skinned::button(
                    ui,
                    &mut art,
                    &button,
                    &inside,
                    crate::window_skins::owner(owner),
                    &[],
                );
            }
        });
}

fn observe(
    app: &mut App,
    control: Entity,
    elapsed_ms: u64,
    interaction: Interaction,
    row: f32,
    tip: bool,
) {
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_millis(elapsed_ms));
    app.update();
    let world = app.world_mut();
    assert_eq!(*world.get::<Interaction>(control).unwrap(), interaction);
    assert_eq!(
        world.get::<ImageNode>(control).unwrap().rect.unwrap().min,
        Vec2::new(0., row)
    );
    let node = world
        .query_filtered::<&Node, With<tooltip::TooltipBox>>()
        .single(world)
        .unwrap();
    assert_eq!(node.display != Display::None, tip);
    world.resource_mut::<ButtonInput<MouseButton>>().clear();
}

#[test]
fn button_trace_steady_hover_on_actions_and_inventory_keeps_help_and_flyby_until_real_button_down()
{
    use crate::button_trace::{self, Row};
    let mut app = app(1., fixture().1);
    app.insert_resource(crate::online::OnlineState::new(false))
        .init_resource::<crate::options::OptionsState>()
        .init_resource::<crate::windows::Shown>()
        .init_resource::<crate::report_windows::ReportWindows>()
        .init_resource::<crate::map::Presentation>()
        .init_resource::<Time<Real>>()
        .init_resource::<Touches>()
        .init_resource::<UiStack>()
        .init_resource::<ButtonInput<MouseButton>>()
        .add_systems(Startup, (controls, tooltip::spawn))
        .add_systems(PreUpdate, ui_focus_system)
        .add_systems(
            Update,
            ((skinned::stand, skinned::buttons).chain(), tooltip::show),
        )
        .add_systems(PostUpdate, crate::windows::block_clicks);
    let window = app
        .world_mut()
        .spawn((
            Window {
                focused: true,
                ..default()
            },
            PrimaryWindow,
        ))
        .id();
    button_trace::test_observer(&mut app);
    app.update();
    focus_stack(&mut app);
    for owner in [WindowId::ActionsWindow, WindowId::Inventory] {
        let world = app.world_mut();
        let entity = world
            .query::<(Entity, &skinned::SkinId)>()
            .iter(world)
            .find(|(_, id)| id.window == owner)
            .unwrap()
            .0;
        let center = bounds(world, entity).center().as_dvec2();
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(center));
        button_trace::take(&app);
        for (ms, visible) in [
            (0, false),
            (499, false),
            (1, false),
            (1, true),
            (500, true),
            (3000, true),
        ] {
            observe(&mut app, entity, ms, Interaction::Hovered, 24., visible);
        }
        assert_eq!(
            button_trace::take(&app)
                .into_iter()
                .filter(|row| matches!(row, Row::Button(target, ..) if *target == entity))
                .collect::<Vec<_>>(),
            [
                Row::Button(entity, Interaction::Hovered, "flyby", false),
                Row::Button(entity, Interaction::Hovered, "flyby", true),
            ]
        );
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        observe(&mut app, entity, 1, Interaction::Pressed, 72., true);
        observe(&mut app, entity, 500, Interaction::Pressed, 72., true);
        assert_eq!(
            button_trace::take(&app),
            [Row::Button(
                entity,
                Interaction::Pressed,
                "pressed_flyby",
                true
            )]
        );
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        observe(&mut app, entity, 1, Interaction::Hovered, 24., true);
        assert_eq!(
            button_trace::take(&app),
            [Row::Button(entity, Interaction::Hovered, "flyby", true)]
        );
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(center + bevy::math::DVec2::X));
        observe(&mut app, entity, 1, Interaction::Hovered, 24., false);
    }
}

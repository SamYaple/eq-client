//! Actual label factory, Bevy layout/focus and tooltip presentation.
use super::color_field::focus_stack;
use super::{app, bounds, fixture};
use crate::controls_base::{Button, Interaction};
use crate::{skinned, tooltip, windows::WindowId};
use bevy::{
    ecs::system::RunSystemOnce,
    input::touch::Touches,
    prelude::*,
    ui::{UiStack, ui_focus_system},
    window::PrimaryWindow,
};
use eq_client_assets::{
    sidl::{Align, Label},
    ui::Area,
};
use std::time::Duration;

#[test]
#[allow(clippy::too_many_lines)] // Real label layout, focus and tooltip at three UI scales.
fn stamina_help_covers_the_authored_value_box_and_releases_outside_it() {
    for scale in [0.75, 1.0, 2.0] {
        let mut app = app(scale, fixture().1);
        app.insert_resource(crate::online::OnlineState::new(false))
            .init_resource::<crate::options::OptionsState>()
            .init_resource::<Time<Real>>()
            .init_resource::<Touches>()
            .init_resource::<UiStack>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Startup, tooltip::spawn)
            .add_systems(PreUpdate, ui_focus_system)
            .add_systems(Update, tooltip::show)
            // This minimal app injects physical input without InputPlugin.
            .add_systems(Last, |mut buttons: ResMut<ButtonInput<MouseButton>>| {
                buttons.clear();
            });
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
        let root = app
            .world_mut()
            .run_system_once(|mut commands: Commands| {
                commands
                    .spawn((
                        skinned::at(0.0, 0.0, 240.0, 60.0),
                        Button,
                        tooltip::Tooltip("Window help".into()),
                    ))
                    .with_children(|ui| {
                        let area = Area {
                            x: 10.0,
                            y: 10.0,
                            width: 80.0,
                            height: 20.0,
                        };
                        let label = Label {
                            id: Some("IW_STA".into()),
                            area,
                            anchors: None,
                            eq_type: Some(6),
                            client_value: None,
                            text: "~84".into(),
                            color: None,
                            align: Align::Left,
                            font: None,
                            wraps: false,
                        };
                        skinned::label(
                            ui,
                            "IW_STA",
                            &label,
                            &Area {
                                x: 0.0,
                                y: 0.0,
                                width: 240.0,
                                height: 60.0,
                            },
                            crate::window_skins::owner(WindowId::Inventory),
                        );
                    })
                    .id()
            })
            .unwrap();
        app.update();
        let field = app.world().get::<Children>(root).unwrap()[0];
        let text = app.world().get::<Children>(field).unwrap()[0];
        // A controlled measured text footprint, smaller than the authored box.
        // The hit target must not depend on glyph width or a particular font.
        {
            let mut node = app.world_mut().get_mut::<Node>(text).unwrap();
            node.width = px(20.0);
            node.height = px(10.0);
        }
        app.update();
        focus_stack(&mut app);
        let rect = bounds(app.world(), field);
        let point = rect.max - Vec2::splat(2.0);
        assert!(!bounds(app.world(), text).contains(point));
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(point.as_dvec2()));
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(3));
        app.update();
        let world = app.world_mut();
        // Neither the underlying window help nor its drag surface may activate.
        assert_eq!(*world.get::<Interaction>(root).unwrap(), Interaction::None);
        assert_eq!(
            *world.get::<Interaction>(field).unwrap(),
            Interaction::Hovered
        );
        let (line, node) = world
            .query_filtered::<(&Text, &Node), With<tooltip::TooltipBox>>()
            .single(world)
            .unwrap();
        assert!(line.0.contains("~ marks an estimate"));
        assert_eq!(node.display, Display::Flex);
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        let world = app.world_mut();
        assert_eq!(*world.get::<Interaction>(root).unwrap(), Interaction::None);
        assert_eq!(
            *world.get::<Interaction>(field).unwrap(),
            Interaction::Pressed
        );
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some((rect.max + Vec2::splat(8.0)).as_dvec2()));
        app.update();
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_millis(501));
        app.update();
        let world = app.world_mut();
        assert_eq!(
            *world.get::<Interaction>(root).unwrap(),
            Interaction::Hovered
        );
        let (line, _) = world
            .query_filtered::<(&Text, &Node), With<tooltip::TooltipBox>>()
            .single(world)
            .unwrap();
        assert_eq!(line.0, "Window help");
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(None);
        app.update();
        let world = app.world_mut();
        let node = world
            .query_filtered::<&Node, With<tooltip::TooltipBox>>()
            .single(world)
            .unwrap();
        assert_eq!(node.display, Display::None);
    }
}

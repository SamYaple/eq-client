//! Input-owner regression with deliberately rounded measurements, not UI layout.
use super::*;
use crate::windows::WindowId;

fn rounded_fixture(id: WindowId) -> (App, Entity) {
    let (mut app, entity) = fixture(0.75, true);
    app.world_mut().entity_mut(entity).insert(id);
    {
        let mut node = app.world_mut().get_mut::<Node>(entity).unwrap();
        node.left = px(100);
        node.top = px(50);
        node.width = px(515);
        node.height = px(425);
    }
    app.world_mut().get_mut::<Frame>(entity).unwrap().floor.y = 425.0;
    app.world_mut()
        .get_mut::<ComputedNode>(entity)
        .unwrap()
        .size = Vec2::new(386.0, 318.0);
    *app.world_mut()
        .get_mut::<UiGlobalTransform>(entity)
        .unwrap() = UiGlobalTransform::from_translation(Vec2::new(268.0, 197.0));
    (app, entity)
}

#[test]
fn horizontal_capture_preserves_query_fit_height_despite_rounded_measurement() {
    for id in [
        WindowId::BazaarSearch,
        WindowId::Map,
        WindowId::Chat,
        WindowId::ChatGroup(1),
    ] {
        let (mut app, entity) = rounded_fixture(id);
        let from = Vec2::new(459.5, 197.0) / 0.75;
        press(&mut app, entity, from, 0.75);
        // This must hold on the zero-delta press, before a drag or a redraw.
        assert_eq!(app.world().get::<Node>(entity).unwrap().height, px(425));
        assert_eq!(
            app.world()
                .get::<Frame>(entity)
                .unwrap()
                .preferred_size()
                .unwrap()
                .y,
            425.0
        );
        point(&mut app, from + Vec2::new(180.0, 0.0), 0.75);
        app.update();
        let node = app.world().get::<Node>(entity).unwrap();
        let Val::Px(width) = node.width else {
            panic!("explicit resized width")
        };
        assert!((width - (386.0 / 0.75 + 180.0)).abs() < 0.001);
        assert_eq!(node.height, px(425));
        assert_eq!(
            app.world()
                .get::<Frame>(entity)
                .unwrap()
                .preferred_size()
                .unwrap()
                .y,
            425.0
        );
    }
}

#[test]
fn vertical_capture_preserves_declared_width_and_selected_height_minimum() {
    for id in [WindowId::BazaarSearch, WindowId::Map, WindowId::Chat] {
        let (mut app, entity) = rounded_fixture(id);
        let from = Vec2::new(268.0, 354.5) / 0.75;
        press(&mut app, entity, from, 0.75);
        let node = app.world().get::<Node>(entity).unwrap();
        assert_eq!((node.width, node.height), (px(515), px(425)));
        point(&mut app, from + Vec2::new(0.0, 180.0), 0.75);
        app.update();
        let node = app.world().get::<Node>(entity).unwrap();
        assert_eq!((node.width, node.height), (px(515), px(604)));
        assert_eq!(
            app.world().get::<Frame>(entity).unwrap().preferred_size(),
            Some(Vec2::new(515.0, 604.0))
        );
    }
}

#[test]
fn resize_start_uses_declared_pixels_only_on_unselected_axes() {
    let node = Node {
        width: px(515),
        height: px(425),
        ..default()
    };
    let measured = Vec2::new(514.6667, 424.0);
    for x in -1..=1 {
        for y in -1..=1 {
            if x == 0 && y == 0 {
                continue;
            }
            let start = Edges { x, y }.start_size(measured, &node);
            assert_eq!(start.x, if x == 0 { 515.0 } else { measured.x });
            assert_eq!(start.y, if y == 0 { 425.0 } else { measured.y });
        }
    }
}

#[test]
fn resize_start_keeps_measured_fallback_for_unusable_or_nonpixel_dimensions() {
    let measured = Vec2::new(514.6667, 424.0);
    for invalid in [
        Val::Auto,
        Val::Percent(50.0),
        px(0),
        px(-1),
        px(f32::NAN),
        px(f32::INFINITY),
    ] {
        let node = Node {
            width: invalid,
            height: invalid,
            ..default()
        };
        for edges in [
            Edges { x: 0, y: 1 },
            Edges { x: -1, y: 0 },
            Edges { x: 1, y: 1 },
        ] {
            assert_eq!(edges.start_size(measured, &node), measured);
        }
    }
}

//! Production registration, physical phases and ordinary input geometry.
use super::*;

fn client(app: &mut App) -> Entity {
    let query = named(app, "BZR_QueryButton").unwrap();
    app.world().get::<ChildOf>(query).unwrap().parent()
}

fn aligned(app: &mut App, enabled: bool) {
    let client = client(app);
    if enabled {
        app.world_mut()
            .entity_mut(client)
            .insert(bazaar_fit::Client);
    } else {
        app.world_mut()
            .entity_mut(client)
            .remove::<bazaar_fit::Client>();
    }
    app.update();
    app.update();
}

#[test]
fn bazaar_query_grid_covers_fractional_origins_and_effective_dpi_without_resizing() {
    for dpi in [1.0, 1.25, 1.5] {
        for y in [49.5, 50.0, 50.25] {
            for percent in [75, 100, 150] {
                let mut screen = synthetic(400.0);
                screen.area.x = 57.25;
                screen.area.y = y;
                screen.pieces.reverse();
                let (mut app, received) = painted_app_at_dpi(
                    Path::new("synthetic-query-grid-dpi"),
                    "custom",
                    Some(screen),
                    percent,
                    UVec2::new(2400, 1600),
                    dpi,
                );
                let root = frame(&mut app);
                let style = app.world().get::<Node>(root).unwrap().clone();
                let physical = bounds(&app, root);
                let effective = app
                    .world()
                    .get::<ComputedNode>(root)
                    .unwrap()
                    .inverse_scale_factor()
                    .recip();
                assert!((effective - f32::from(percent) / 100.0 * dpi).abs() < 0.001);
                assert!(query_clear_of_paint(&mut app, "fractional origin and DPI"));
                for _ in 0..3 {
                    app.update();
                }
                assert_eq!(bounds(&app, root), physical, "no accumulated translation");
                let after = app.world().get::<Node>(root).unwrap();
                assert_eq!(
                    (after.left, after.top, after.width, after.height),
                    (style.left, style.top, style.width, style.height)
                );
                assert!(received.try_recv().is_err());
            }
        }
    }
}

#[test]
fn bazaar_query_grid_translates_descendants_and_retains_their_affine_and_hit_geometry() {
    let (mut app, received) = painted_app(
        Path::new("synthetic-query-grid-child"),
        "custom",
        Some(synthetic(400.0)),
        75,
        UVec2::new(1000, 900),
    );
    let query = named(&mut app, "BZR_QueryButton").unwrap();
    let child = app
        .world_mut()
        .spawn((
            at(3.0, 2.0, 12.0, 7.0),
            UiTransform::from_rotation(Rot2::radians(0.1)),
            ChildOf(query),
        ))
        .id();
    aligned(&mut app, false);
    let before = app
        .world()
        .get::<UiGlobalTransform>(child)
        .unwrap()
        .affine();
    let query_before = bounds(&app, query);
    aligned(&mut app, true);
    let after = app
        .world()
        .get::<UiGlobalTransform>(child)
        .unwrap()
        .affine();
    let query_after = bounds(&app, query);
    assert_eq!(after.matrix2, before.matrix2);
    assert_eq!(
        after.translation - before.translation,
        query_after.min - query_before.min
    );
    assert_ne!(
        query_after.min, query_before.min,
        "this fixture must actually correct an edge"
    );
    assert!(query_clear_of_paint(
        &mut app,
        "descendants move with Query"
    ));
    app.world_mut()
        .entity_mut(query)
        .insert(bevy::ui::ComputedStackIndex(100));
    let point = Vec2::new(query_after.center().x, query_after.max.y - 0.5);
    let hit = app
        .world_mut()
        .run_system_once(move |ui: crate::windows::pointer::WorldUi| ui.top_at(point))
        .unwrap();
    assert_eq!(hit, Some(query));
    assert_eq!(app.world().get::<Action>(query), Some(&Action::Query));
    // The physical correction never supplies the missing search criteria.
    click(&mut app, query);
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_query_grid_retains_hidden_cached_frame_then_aligns_on_show_and_scale_change() {
    let (mut app, received) = painted_app(
        Path::new("synthetic-query-grid-hidden"),
        "custom",
        Some(synthetic(400.0)),
        100,
        UVec2::new(1000, 900),
    );
    let root = frame(&mut app);
    let parent = app
        .world_mut()
        .spawn(Node {
            width: percent(100),
            height: percent(100),
            display: Display::None,
            ..default()
        })
        .id();
    app.world_mut().entity_mut(root).insert(ChildOf(parent));
    app.update();
    select_scale(&mut app, 75);
    assert_eq!(
        app.world().get::<ComputedNode>(root).unwrap().size(),
        Vec2::ZERO
    );
    app.world_mut().get_mut::<Node>(parent).unwrap().display = Display::Flex;
    app.update();
    app.update();
    assert_eq!(frame(&mut app), root);
    assert!(query_clear_of_paint(
        &mut app,
        "same cached frame after hidden scale change"
    ));
    assert!(exercise_paint(&mut app, &received));
}

#[test]
fn bazaar_query_grid_does_not_move_tall_missing_duplicate_or_parked_controls() {
    for kind in ["tall", "missing", "duplicate", "parked"] {
        let mut screen = synthetic(if kind == "tall" { 500.0 } else { 430.0 });
        if kind == "duplicate" {
            let query = screen.pieces.iter().find(|(_, piece)| matches!(piece, Element::Button(button) if button.id.as_deref() == Some("BZR_QueryButton"))).unwrap().clone();
            screen.pieces.push(query);
        }
        for (_, piece) in &mut screen.pieces {
            if let Element::Button(button) = piece
                && button.id.as_deref() == Some("BZR_QueryButton")
            {
                if kind == "missing" {
                    button.id = Some("OtherQuery".into());
                }
                if kind == "parked" {
                    button.area.y = 5000.0;
                }
            }
        }
        let (mut app, received) = painted_app(
            Path::new("synthetic-query-grid-guards"),
            "custom",
            Some(screen),
            75,
            UVec2::new(1000, 900),
        );
        let root = frame(&mut app);
        let inset = app
            .world_mut()
            .query_filtered::<Entity, With<bazaar_fit::Client>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .entity_mut(inset)
            .remove::<bazaar_fit::Client>();
        app.update();
        let before = bounds(&app, inset);
        let outer = bounds(&app, root);
        app.world_mut().entity_mut(inset).insert(bazaar_fit::Client);
        app.update();
        assert_eq!(bounds(&app, inset), before, "{kind}");
        assert_eq!(bounds(&app, root), outer, "{kind}");
        assert!(received.try_recv().is_err());
    }
}

#[test]
fn bazaar_query_grid_preserves_explicit_unrounded_or_transformed_layouts() {
    for unrounded in [false, true] {
        let (mut app, received) = painted_app(
            Path::new("synthetic-query-grid-optout"),
            "custom",
            Some(synthetic(400.0)),
            75,
            UVec2::new(1000, 900),
        );
        let root = frame(&mut app);
        if unrounded {
            app.world_mut().entity_mut(root).insert(LayoutConfig {
                use_rounding: false,
            });
        } else {
            app.world_mut()
                .entity_mut(root)
                .insert(UiTransform::from_translation(Val2::px(0.0, 0.25)));
        }
        aligned(&mut app, false);
        let query = named(&mut app, "BZR_QueryButton").unwrap();
        let before = bounds(&app, query);
        aligned(&mut app, true);
        assert_eq!(bounds(&app, query), before);
        assert!(received.try_recv().is_err());
    }
}

#[test]
fn bazaar_query_grid_ignores_hidden_query_and_unrelated_window_geometry() {
    let (mut app, received) = painted_app(
        Path::new("synthetic-query-grid-hidden-control"),
        "custom",
        Some(synthetic(400.0)),
        75,
        UVec2::new(1000, 900),
    );
    let query = named(&mut app, "BZR_QueryButton").unwrap();
    app.world_mut().get_mut::<Node>(query).unwrap().display = Display::None;
    aligned(&mut app, false);
    let inset = client(&mut app);
    let before = bounds(&app, inset);
    aligned(&mut app, true);
    assert_eq!(
        app.world().get::<Node>(query).unwrap().display,
        Display::None
    );
    assert_eq!(bounds(&app, inset), before);

    let root = app
        .world_mut()
        .spawn((WindowId::Spellbook, at(600.0, 100.0, 100.0, 200.0)))
        .id();
    let other_client = app
        .world_mut()
        .spawn((at(2.0, 18.0, 96.0, 180.0), ChildOf(root)))
        .id();
    let other_query = app
        .world_mut()
        .spawn((
            at(3.0, 160.0, 80.0, 20.0),
            ChildOf(other_client),
            SkinId {
                window: WindowId::BazaarSearch,
                id: "BZR_QueryButton".into(),
            },
        ))
        .id();
    app.update();
    let client_before = bounds(&app, other_client);
    let query_before = bounds(&app, other_query);
    app.world_mut()
        .entity_mut(other_client)
        .insert(bazaar_fit::Client);
    app.update();
    assert_eq!(bounds(&app, other_client), client_before);
    assert_eq!(bounds(&app, other_query), query_before);
    assert!(received.try_recv().is_err());
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with genuine default and Velious Bazaar skins"]
fn installed_bazaar_query_grid_keeps_normal_zone_eligibility_and_one_search() {
    let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        let (mut app, received) = painted_app(&directory, skin, None, 75, UVec2::new(1000, 900));
        assert!(query_clear_of_paint(&mut app, "normal eligibility"));
        outside_then_inside(&mut app, &received);
    }
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with genuine default and Velious Bazaar skins"]
fn installed_bazaar_query_grid_covers_effective_dpi_and_scale_transitions() {
    let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let mut failures = Vec::new();
    for skin in ["default", "velious"] {
        for dpi in [1.25, 1.5] {
            let (mut app, received) =
                painted_app_at_dpi(&directory, skin, None, 75, UVec2::new(2400, 1600), dpi);
            if !exercise_paint(&mut app, &received) {
                failures.push((skin, dpi));
            }
        }
    }
    assert!(failures.is_empty(), "installed DPI cases: {failures:?}");
}

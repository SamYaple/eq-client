//! The two authored compass strips follow the player's body, independently of the camera.
use crate::{map::MapMotion, online::OnlineState};
use bevy::prelude::*;

mod tracked;

#[cfg(test)]
pub(crate) use tests::installed_tracked_compass;

/// Keep the passive tracked overlay after the ordinary strip update.
pub(crate) fn register(app: &mut App) {
    app.add_systems(
        Update,
        (draw, tracked::fallback, tracked::draw)
            .chain()
            .in_set(crate::Slot::Fill)
            .after(crate::map::sample_movement)
            .after(crate::map::persist_watches)
            .after(crate::map::control_actions),
    );
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Strip {
    First,
    Second,
}

impl Strip {
    pub(crate) fn for_id(id: Option<&str>) -> Option<Self> {
        match id? {
            "CompassStrip1" => Some(Self::First),
            "CompassStrip2" => Some(Self::Second),
            _ => None,
        }
    }

    fn left(self, heading: f32) -> f32 {
        // Titanium's two 180-pixel strips and fixed pointer (eqgame.exe 0x4f9f9a).
        // The client intentionally omits the Sense Heading error added at 0x4f9fa7.
        const WIDTH: f32 = 180.0;
        let facing = heading.trunc().rem_euclid(512.0);
        let offset = (facing * (WIDTH / 512.0) - 145.0).trunc() + 47.0;
        let first = if offset > 0.0 { offset - WIDTH } else { offset };
        match self {
            Self::First => first,
            Self::Second => first + WIDTH,
        }
    }
}

pub(crate) fn draw(
    online: Res<OnlineState>,
    motion: Res<MapMotion>,
    mut strips: Query<(&Strip, &mut Node, &mut Visibility)>,
) {
    let world = online.world();
    let heading = motion
        .player(world)
        .map(|position| position.heading)
        .filter(|heading| world.connected() && heading.is_finite());
    for (strip, mut node, mut visibility) in &mut strips {
        if let Some(heading) = heading {
            let left = px(strip.left(heading));
            if node.left != left {
                node.left = left;
            }
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

#[derive(Component)]
struct Artwork;

/// How the compass binds its skin: each strip of its picture shows only
/// while the player faces its way.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn client(&self, area: &mut bevy::ecs::system::EntityCommands<'_>) {
        area.insert(tracked::Area);
    }

    fn picture(&self, id: Option<&str>, picture: &mut bevy::ecs::system::EntityCommands<'_>) {
        if let Some(strip) = Strip::for_id(id) {
            picture.insert((Artwork, strip, Visibility::Hidden));
        } else if id == Some("CompassOverlay") {
            picture.insert(Artwork);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls_base::Button;
    use crate::controls_base::Interaction;
    use crate::online::testing as session;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn compass_strip_positions_match_the_cardinals_and_wrap() {
        for (heading, first) in [
            (0.0, -98.0),
            (128.0, -53.0),
            (256.0, -8.0),
            (384.0, -143.0),
            (-128.0, -143.0),
            (512.0, -98.0),
        ] {
            assert_eq!(px(Strip::First.left(heading)), px(first));
            assert_eq!(px(Strip::Second.left(heading)), px(first + 180.0));
        }
    }

    #[test]
    fn compass_tracks_the_rendered_body_between_session_positions() {
        let mut app = crate::testing::app();
        session::admit(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            1,
            session::player(1),
        );
        app.insert_resource(crate::SceneInfo {
            zone_name: "qeytoqrg".into(),
        })
        .add_systems(Update, (crate::map::sample_movement, draw).chain());
        let strip = app.world_mut().spawn((Strip::First, Node::default())).id();
        let body = app
            .world_mut()
            .spawn((crate::Player, Transform::default()))
            .id();
        for (heading, left) in [(256.0, -8.0), (0.0, -98.0)] {
            *app.world_mut().get_mut::<Transform>(body).unwrap() =
                crate::zone::placement(eq_client_core::WorldPosition {
                    heading,
                    ..default()
                });
            app.update();
            assert_eq!(app.world().get::<Node>(strip).unwrap().left, px(left));
        }
    }

    #[test]
    fn compass_tracks_the_player_keeps_the_overlay_fixed_and_hides_without_a_player() {
        let mut app = App::new();
        app.insert_resource(OnlineState::new(true))
            .init_resource::<MapMotion>()
            .add_systems(Update, draw);
        let strip = app.world_mut().spawn((Strip::First, Node::default())).id();
        let camera = app
            .world_mut()
            .spawn((Camera::default(), Transform::default()))
            .id();
        assert_eq!(Strip::for_id(Some("CompassOverlay")), None);
        assert_eq!(Strip::for_id(Some("CompassStrip2")), Some(Strip::Second));
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(strip),
            Some(&Visibility::Hidden)
        );
        let mut player = session::player(1);
        player.position.heading = 128.0;
        session::admit(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            1,
            player,
        );
        for yaw in [0.0, 1.23, -2.1] {
            app.world_mut()
                .get_mut::<Transform>(camera)
                .unwrap()
                .rotation = Quat::from_rotation_y(yaw);
            app.update();
            assert_eq!(app.world().get::<Node>(strip).unwrap().left, px(-53));
            assert_eq!(
                app.world().get::<Visibility>(strip),
                Some(&Visibility::Inherited)
            );
        }
    }

    fn at(x: f32, y: f32, heading: f32) -> eq_client_core::WorldPosition {
        eq_client_core::WorldPosition {
            x,
            y,
            heading,
            ..default()
        }
    }

    #[test]
    fn tracked_bearings_match_cardinals_rotation_north_wrap_and_back() {
        use tracked::{Hint, bearing};
        for heading in [0.0, 512.0, -512.0] {
            for (target, x) in [
                (at(0.0, 10.0, 0.0), 48.5),
                (at(10.0, 0.0, 0.0), 3.5),
                (at(-10.0, 0.0, 0.0), 93.5),
            ] {
                let point = bearing(at(0.0, 0.0, heading), target, 98.0).unwrap();
                assert_eq!(point.hint, Hint::Tick);
                assert!((point.x - x).abs() < 0.0001);
            }
        }
        let west = at(10.0, 0.0, 0.0);
        assert_eq!(bearing(at(0.0, 0.0, 128.0), west, 98.0).unwrap().x, 48.5);
        assert_eq!(
            bearing(at(0.0, 0.0, 0.0), at(0.0, -10.0, 0.0), 98.0)
                .unwrap()
                .hint,
            Hint::Back
        );
        assert!(bearing(at(0.0, 0.0, 0.0), at(0.0, 0.0, 0.0), 98.0).is_none());
        assert!(bearing(at(0.0, 0.0, f32::NAN), west, 98.0).is_none());
        assert!(bearing(at(0.0, 0.0, 0.0), at(f32::INFINITY, 0.0, 0.0), 98.0).is_none());
    }

    #[test]
    fn tracked_arc_edges_distinguish_ticks_from_shortest_turn_hints() {
        use tracked::{Hint, bearing};
        let target = |heading: f32| {
            let direction = eq_client_core::axes::heading_direction(heading);
            at(direction.x * 10.0, direction.y * 10.0, 0.0)
        };
        for (heading, expected) in [
            (130.0, Hint::Tick),
            (136.0, Hint::Left),
            (-136.0, Hint::Tick),
            (-140.0, Hint::Right),
            (255.0, Hint::Left),
            (257.0, Hint::Right),
        ] {
            assert_eq!(
                bearing(at(0.0, 0.0, 0.0), target(heading), 98.0)
                    .unwrap()
                    .hint,
                expected,
                "{heading}"
            );
        }
        for (edge, inner, outer, hint) in [
            (1.0, -0.01, 0.01, Hint::Left),
            (97.0, 0.01, -0.01, Hint::Right),
        ] {
            let boundary = (48.5 - edge) * (512.0 / 180.0);
            let inside = bearing(at(0.0, 0.0, 0.0), target(boundary + inner), 98.0).unwrap();
            let outside = bearing(at(0.0, 0.0, 0.0), target(boundary + outer), 98.0).unwrap();
            assert_eq!(inside.hint, Hint::Tick);
            assert_eq!(outside.hint, hint);
        }
        let point = bearing(at(0.0, 0.0, 511.0), target(1.0), 98.0).unwrap();
        assert_eq!(point.hint, Hint::Tick);
        assert!((point.x - 48.5).abs() < 2.0);
    }

    struct WatchFiles(std::path::PathBuf);

    impl WatchFiles {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "eq-compass-watch-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("map-watches.txt"), "Watched\n").unwrap();
            Self(path)
        }
    }

    impl Drop for WatchFiles {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tracked_app(files: &WatchFiles) -> App {
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .settings_directory = Some(files.0.clone());
        let mut online = OnlineState::new(true);
        session::admit(&mut online, 1, session::player(1));
        let mut live = session::pet(2, 1);
        live.name = "Watched".into();
        live.position = at(0.0, 20.0, 0.0);
        let mut corpse = live.clone();
        corpse.spawn_id = 3;
        corpse.kind = eq_client_core::SpawnKind::NpcCorpse;
        let mut unrelated = live.clone();
        unrelated.spawn_id = 4;
        unrelated.name = "Unrelated".into();
        session::spawns(&mut online, vec![live, corpse, unrelated]);
        app.insert_resource(online);
        app.world_mut()
            .run_system_once(crate::map::persist_watches)
            .unwrap();
        crate::systems::configure_stages(&mut app);
        register(&mut app);
        app.add_systems(
            Update,
            (crate::map::control_actions, crate::options::toggle)
                .chain()
                .in_set(crate::Stage::Input),
        );
        app
    }

    fn markers(app: &mut App) -> Vec<(Entity, u16, Vec2)> {
        let world = app.world_mut();
        world
            .query::<(Entity, &tracked::Marker, &Node)>()
            .iter(world)
            .map(|(entity, marker, node)| {
                let (Val::Px(x), Val::Px(y)) = (node.left, node.top) else {
                    panic!("absolute bearing marker")
                };
                (entity, marker.id, Vec2::new(x, y))
            })
            .collect()
    }

    fn check_tick_paint(world: &World, entity: Entity) {
        let node = world.get::<Node>(entity).unwrap();
        assert_eq!((node.width, node.height), (px(3), px(3)));
        assert_eq!(node.border, UiRect::ZERO);
        assert_eq!(
            world.get::<BackgroundColor>(entity).unwrap().0,
            crate::map::TRACKED_INK
        );
        assert_eq!(
            world.get::<bevy::ui::FocusPolicy>(entity),
            Some(&bevy::ui::FocusPolicy::Pass)
        );
        assert!(world.get::<bevy::picking::Pickable>(entity).is_some());
    }

    fn check_chevron_paint(world: &World, entity: Entity, physical_scale: f32) {
        let root = world.get::<Node>(entity).unwrap();
        assert_eq!((root.width, root.height), (px(3), px(3)));
        assert_eq!(
            root.border,
            UiRect::ZERO,
            "paint layers do not inset the marker"
        );
        let children = world
            .get::<Children>(entity)
            .expect("contrasting chevron layers");
        assert_eq!(children.len(), 2);
        let mut strokes = Vec::new();
        for (index, expected) in [Color::BLACK, crate::map::TRACKED_INK]
            .into_iter()
            .enumerate()
        {
            let child = children[index];
            let node = world.get::<Node>(child).unwrap();
            assert_eq!(
                (node.left, node.top, node.width, node.height),
                (px(0), px(0), px(3), px(3))
            );
            assert_eq!(node.border.left, node.border.bottom);
            assert_eq!((node.border.top, node.border.right), (px(0), px(0)));
            let Val::Px(stroke) = node.border.left else {
                panic!("logical chevron stroke")
            };
            strokes.push(stroke);
            assert_eq!(
                world.get::<BorderColor>(child),
                Some(&BorderColor::all(expected))
            );
            assert_eq!(
                world.get::<BackgroundColor>(child),
                Some(&BackgroundColor(Color::NONE))
            );
            assert_eq!(
                world.get::<bevy::ui::FocusPolicy>(child),
                Some(&bevy::ui::FocusPolicy::Pass)
            );
            assert!(world.get::<bevy::picking::Pickable>(child).is_some());
            assert!(world.get::<Interaction>(child).is_none());
            assert_eq!(
                world.get::<ZIndex>(child),
                Some(&ZIndex(i32::try_from(index).unwrap()))
            );
        }
        assert!(
            strokes[0] > strokes[1] && strokes[0] <= 3.0,
            "dark inner edge stays in the same bounds"
        );
        assert!(
            strokes[1] * physical_scale >= 1.0 - 0.001,
            "colored stroke must retain one physical pixel"
        );
        if physical_scale >= 0.75 {
            assert_eq!(
                strokes[1].to_bits(),
                1.5_f32.to_bits(),
                "retain the existing colored stroke"
            );
        }
    }

    fn watched_positions(app: &mut App, edges: bool) {
        for (id, x) in [(2, 20.0), (3, -20.0)] {
            session::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [eq_client_core::WorldEvent::Position {
                    spawn_id: id,
                    position: if edges {
                        at(x, -20.0, 0.0)
                    } else {
                        at(0.0, 20.0, 0.0)
                    },
                    velocity: [0.0; 3],
                    forward: 0.0,
                    turn: 0.0,
                }],
            );
        }
        app.update();
    }

    #[test]
    fn offscreen_chevrons_keep_contrast_and_a_physical_stroke_without_growing_or_capturing_input() {
        let files = WatchFiles::new();
        let mut app = tracked_app(&files);
        app.world_mut().spawn((
            tracked::Area,
            Node {
                width: px(98),
                height: px(24),
                ..default()
            },
        ));
        watched_positions(&mut app, true);
        for scale in [0.5, 0.75, 1.0, 1.5, 2.0] {
            app.insert_resource(UiScale(scale));
            app.update();
            for (entity, _, _) in markers(&mut app) {
                check_chevron_paint(app.world(), entity, scale);
            }
        }
        // The deterministic directly-behind hint uses the same paint rule.
        session::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [eq_client_core::WorldEvent::Position {
                spawn_id: 2,
                position: at(0.0, -20.0, 0.0),
                velocity: [0.0; 3],
                forward: 0.0,
                turn: 0.0,
            }],
        );
        app.update();
        for (entity, id, _) in markers(&mut app) {
            check_chevron_paint(app.world(), entity, 2.0);
            if id == 2 {
                assert_eq!(
                    app.world().get::<UiTransform>(entity).unwrap().rotation,
                    Rot2::degrees(-45.0)
                );
            }
        }
        let old: Vec<_> = markers(&mut app).into_iter().map(|(e, _, _)| e).collect();
        let children: Vec<_> = old
            .iter()
            .flat_map(|e| {
                app.world()
                    .get::<Children>(*e)
                    .unwrap()
                    .into_iter()
                    .copied()
            })
            .collect();
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .qol
            .set(eq_client_core::qol::Fix::TrackedCompass, false);
        app.update();
        assert!(
            old.into_iter()
                .chain(children)
                .all(|e| app.world().get_entity(e).is_err())
        );
    }

    #[test]
    fn tracked_markers_follow_live_and_corpse_positions_and_clear_on_stop_despawn_and_admission() {
        let files = WatchFiles::new();
        let mut app = tracked_app(&files);
        app.world_mut().spawn((
            tracked::Area,
            Node {
                width: px(98),
                height: px(24),
                ..default()
            },
        ));
        app.update();
        let before = markers(&mut app);
        assert_eq!(before.len(), 2);
        assert_ne!(
            before[0].2.y, before[1].2.y,
            "collinear watches have separate lanes"
        );
        assert!(before.iter().all(|(_, id, _)| [2, 3].contains(id)));
        session::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [eq_client_core::WorldEvent::Despawn(2)],
        );
        app.update();
        assert_eq!(
            markers(&mut app).iter().map(|m| m.1).collect::<Vec<_>>(),
            [3]
        );
        let mut replacement = session::pet(2, 1);
        replacement.name = "Watched".into();
        replacement.position = at(0.0, 20.0, 0.0);
        session::spawns(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            vec![replacement],
        );
        app.update();
        let replacement = markers(&mut app).into_iter().find(|m| m.1 == 2).unwrap();
        assert_ne!(replacement.0, before.iter().find(|m| m.1 == 2).unwrap().0);
        let remove = app
            .world_mut()
            .spawn((crate::map::Control::Remove("Watched".into()), Button))
            .id();
        crate::clicks::testing::click(&mut app, remove);
        assert_eq!(markers(&mut app), Vec::<(Entity, u16, Vec2)>::new());
        app.world_mut()
            .insert_resource(crate::map::WatchState::default());
        app.world_mut()
            .run_system_once(crate::map::persist_watches)
            .unwrap();
        app.update();
        let old = markers(&mut app)[0].0;
        session::admit(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            2,
            session::player(1),
        );
        app.update();
        assert_eq!(markers(&mut app), Vec::<(Entity, u16, Vec2)>::new());
        assert!(app.world().get_entity(old).is_err());
    }

    #[test]
    fn tracked_edge_chevrons_are_passive_and_replace_true_ticks_on_received_movement() {
        let files = WatchFiles::new();
        let mut app = tracked_app(&files);
        let (sender, received) = std::sync::mpsc::sync_channel(8);
        app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
        app.world_mut().spawn((
            tracked::Area,
            Node {
                width: px(98),
                height: px(24),
                ..default()
            },
        ));
        app.update();
        for (entity, _, point) in markers(&mut app) {
            check_tick_paint(app.world(), entity);
            assert_eq!(
                point.x + 1.5,
                48.5,
                "the thicker tick keeps its bearing centre"
            );
        }
        for (id, x) in [(2, 20.0), (3, -20.0)] {
            session::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [eq_client_core::WorldEvent::Position {
                    spawn_id: id,
                    position: at(x, -20.0, 0.0),
                    velocity: [0.0; 3],
                    forward: 0.0,
                    turn: 0.0,
                }],
            );
        }
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<(
            Entity,
            &tracked::Marker,
            &Node,
            &UiTransform,
            &BackgroundColor,
        )>();
        assert_eq!(query.iter(world).count(), 2);
        for (entity, marker, node, transform, background) in query.iter(world) {
            assert_eq!(
                background.0,
                Color::NONE,
                "an edge hint is not a solid tick"
            );
            assert_eq!((node.width, node.height), (px(3), px(3)));
            check_chevron_paint(world, entity, 1.0);
            let bright = world.get::<Children>(entity).unwrap()[1];
            let ink = world.get::<Node>(bright).unwrap();
            assert_eq!(ink.border.left, px(1.5));
            assert_eq!(ink.border.bottom, px(1.5));
            assert_eq!(
                transform.rotation,
                Rot2::degrees(if marker.id == 2 { 45.0 } else { -135.0 })
            );
        }
        assert!(
            received.try_recv().is_err(),
            "presentation sends no command"
        );
    }

    #[test]
    fn tracked_markers_follow_the_rendered_player_and_toggle_without_changing_strips() {
        let files = WatchFiles::new();
        let mut app = tracked_app(&files);
        app.world_mut().spawn((
            tracked::Area,
            Node {
                width: px(98),
                height: px(24),
                ..default()
            },
        ));
        let strip = app.world_mut().spawn((Strip::First, Node::default())).id();
        let player = app
            .world_mut()
            .spawn((crate::Player, Transform::default()))
            .id();
        let zone_name = app
            .world()
            .resource::<OnlineState>()
            .world()
            .zone()
            .to_owned();
        app.insert_resource(crate::SceneInfo { zone_name })
            .add_systems(
                Update,
                crate::map::sample_movement.in_set(crate::Stage::Scene),
            );
        app.update();
        let before = markers(&mut app)[0].2.x;
        *app.world_mut().get_mut::<Transform>(player).unwrap() =
            crate::zone::placement(at(-10.0, 0.0, 128.0));
        app.update();
        assert_ne!(markers(&mut app)[0].2.x, before);
        let strip_left = app.world().get::<Node>(strip).unwrap().left;
        let checkbox = app
            .world_mut()
            .spawn((
                Button,
                crate::options::OptionCheckbox(eq_client_core::options::Toggle::Qol(
                    eq_client_core::qol::Fix::TrackedCompass,
                )),
            ))
            .id();
        crate::clicks::testing::click(&mut app, checkbox);
        assert_eq!(markers(&mut app), Vec::<(Entity, u16, Vec2)>::new());
        assert_eq!(app.world().get::<Node>(strip).unwrap().left, strip_left);
        crate::clicks::testing::click(&mut app, checkbox);
        assert_eq!(markers(&mut app).len(), 2);
        app.insert_resource(OnlineState::new(true));
        app.update();
        assert_eq!(markers(&mut app), Vec::<(Entity, u16, Vec2)>::new());
    }

    #[test]
    fn tracked_fallback_never_creates_a_compass_and_leaves_no_row_when_off_or_unwatched() {
        let files = WatchFiles::new();
        let mut app = tracked_app(&files);
        app.update();
        assert_eq!(markers(&mut app), Vec::<(Entity, u16, Vec2)>::new());
        assert_eq!(
            app.world_mut()
                .query::<&crate::windows::WindowId>()
                .iter(app.world())
                .count(),
            0
        );
        let frame = app
            .world_mut()
            .spawn((crate::windows::WindowId::Compass, Node::default()))
            .id();
        app.update();
        assert_eq!(markers(&mut app).len(), 2);
        for (entity, _, _) in markers(&mut app) {
            check_tick_paint(app.world(), entity);
        }
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .qol
            .set(eq_client_core::qol::Fix::TrackedCompass, false);
        app.update();
        assert!(
            app.world()
                .get::<Children>(frame)
                .is_none_or(Children::is_empty)
        );
        assert_eq!(markers(&mut app), Vec::<(Entity, u16, Vec2)>::new());
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .qol
            .set(eq_client_core::qol::Fix::TrackedCompass, true);
        app.world_mut()
            .insert_resource(crate::map::WatchState::default());
        app.update();
        assert!(
            app.world()
                .get::<Children>(frame)
                .is_none_or(Children::is_empty)
        );
    }

    fn compass_layout(app: &mut App) {
        use bevy::{
            app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin},
            camera::{ComputedCameraValues, RenderTargetInfo},
            ui::{
                ui_layout_system,
                ui_surface::UiSurface,
                update::{propagate_ui_target_cameras, update_clipping_system},
            },
        };
        app.add_plugins(TaskPoolPlugin::default())
            .add_plugins(HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(
                PostUpdate,
            ))
            .add_plugins(HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(
                PostUpdate,
            ))
            .init_resource::<UiSurface>()
            .init_resource::<bevy::text::RemSize>()
            .init_resource::<bevy::text::TextPipeline>()
            .init_resource::<bevy::text::FontCx>()
            .init_resource::<bevy::text::ScaleCx>()
            .add_systems(
                PostUpdate,
                (
                    propagate_ui_target_cameras,
                    crate::skinned::reflow_layout,
                    ui_layout_system,
                    update_clipping_system,
                )
                    .chain(),
            )
            .configure_sets(
                PostUpdate,
                PropagateSet::<ComputedUiTargetCamera>::default()
                    .after(propagate_ui_target_cameras)
                    .before(ui_layout_system),
            )
            .configure_sets(
                PostUpdate,
                PropagateSet::<ComputedUiRenderTargetInfo>::default()
                    .after(propagate_ui_target_cameras)
                    .before(ui_layout_system),
            );
        app.world_mut().spawn((
            Camera2d,
            Camera {
                computed: ComputedCameraValues {
                    target_info: Some(RenderTargetInfo {
                        physical_size: UVec2::new(1000, 900),
                        scale_factor: 1.0,
                    }),
                    ..default()
                },
                ..default()
            },
        ));
    }

    type ArtworkSnapshot = Vec<([Val; 4], bevy::asset::AssetId<Image>, Option<Rect>, Color)>;

    fn artwork(app: &mut App) -> ArtworkSnapshot {
        let world = app.world_mut();
        world
            .query_filtered::<(&Node, &ImageNode), With<Artwork>>()
            .iter(world)
            .map(|(node, image)| {
                (
                    [node.left, node.top, node.width, node.height],
                    image.image.id(),
                    image.rect,
                    image.color,
                )
            })
            .collect()
    }

    fn installed_tick_geometry(app: &mut App, area: Entity, percent: u16) {
        let tracked = markers(app);
        assert_eq!(tracked.len(), 2);
        for (entity, _, _) in tracked {
            let world = app.world();
            check_tick_paint(world, entity);
            let measured = world.get::<ComputedNode>(entity).unwrap().size();
            let expected = Vec2::splat(3.0 * f32::from(percent) / 100.0);
            assert!(
                (measured - expected).abs().max_element() <= 1.0,
                "{percent}: marker {measured:?} vs {expected:?}"
            );
            assert_eq!(world.get::<ChildOf>(entity).unwrap().parent(), area);
            let node = world.get::<Node>(entity).unwrap();
            let (Val::Px(x), Val::Px(y), Val::Px(width), Val::Px(height)) =
                (node.left, node.top, node.width, node.height)
            else {
                panic!("marker geometry")
            };
            assert!(x >= 0.0 && x + width <= 98.0 && y >= 18.0 && y + height <= 24.0);
            assert_eq!(
                world.get::<bevy::ui::FocusPolicy>(entity),
                Some(&bevy::ui::FocusPolicy::Pass)
            );
        }
    }

    /// Called by the existing installed skin-window probe, so the ordinary suite
    /// gains no ignored case. Each installation is supplied explicitly by its caller.
    pub(crate) fn installed_tracked_compass(directory: &std::path::Path) {
        use crate::windows::WindowId;
        let files = WatchFiles::new();
        for skin in ["default", "velious"] {
            let mut app = tracked_app(&files);
            app.world_mut()
                .resource_mut::<crate::ViewerSettings>()
                .0
                .eq_directory = Some(directory.to_owned());
            app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
            let frame = app
                .world_mut()
                .run_system_once(|mut commands: Commands| {
                    crate::windows::frame(&mut commands, WindowId::Compass, Node::default())
                })
                .unwrap();
            app.add_systems(Update, crate::skinned::apply.before(draw));
            compass_layout(&mut app);
            for percent in [75_u16, 100, 150, 75] {
                app.insert_resource(UiScale(f32::from(percent) / 100.0));
                app.world_mut()
                    .resource_mut::<crate::options::OptionsState>()
                    .options
                    .set_level(eq_client_core::options::Level::UiScale, percent);
                app.update();
                app.update();
                assert!(
                    app.world().get::<crate::skinned::Drawn>(frame).is_some(),
                    "{skin}"
                );
                let world = app.world_mut();
                let (area, node, computed) = world
                    .query_filtered::<(Entity, &Node, &ComputedNode), With<tracked::Area>>()
                    .single(world)
                    .unwrap();
                assert_eq!(
                    (node.width, node.height),
                    (px(98), px(24)),
                    "{skin}/{percent}"
                );
                let measured = computed.size();
                let expected = Vec2::new(98.0, 24.0) * (f32::from(percent) / 100.0);
                assert!(
                    (measured - expected).abs().max_element() <= 1.0,
                    "{skin}/{percent}: {measured:?} vs {expected:?}"
                );
                let strips = artwork(&mut app);
                assert_eq!(
                    strips.len(),
                    3,
                    "both strips and the fixed needle must load"
                );
                installed_tick_geometry(&mut app, area, percent);
                watched_positions(&mut app, true);
                for (entity, _, _) in markers(&mut app) {
                    check_chevron_paint(app.world(), entity, f32::from(percent) / 100.0);
                }
                assert_eq!(
                    artwork(&mut app),
                    strips,
                    "edge contrast keeps authored art unchanged"
                );
                watched_positions(&mut app, false);
                app.world_mut()
                    .resource_mut::<crate::options::OptionsState>()
                    .options
                    .qol
                    .set(eq_client_core::qol::Fix::TrackedCompass, false);
                app.update();
                assert_eq!(markers(&mut app), Vec::<(Entity, u16, Vec2)>::new());
                let unchanged = artwork(&mut app);
                assert_eq!(
                    unchanged, strips,
                    "turning ticks off must not rewrite letters"
                );
                app.world_mut()
                    .resource_mut::<crate::options::OptionsState>()
                    .options
                    .qol
                    .set(eq_client_core::qol::Fix::TrackedCompass, true);
            }
        }
    }
}

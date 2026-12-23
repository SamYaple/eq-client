use super::*;
use eq_client_assets::path_style::LoadedFrame;
use eq_client_state::{ViewerConfig, ViewerSettings, options::OptionsState};
use std::time::Duration;

#[path = "../tests/presentation_offscreen.rs"]
mod offscreen;

fn synthetic_style() -> Style {
    Style::parse("[Path]\nShapeSet=Set\nControlSegmentLength=5\nSegmentLength=2\nScaleMin=1\nScaleMax=1\nTwistFactor=0\nTwistSpeed=0\nInitialLength=0\nGrowSpeed=0\nOpaqueStart=0\nOpaqueEnd=10\nFadeStart=100\nFadeEnd=200\nFinishRange=1\n[Set]\nA=\n[A]\nPoints=8").unwrap()
}

fn app() -> App {
    let mut app = App::new();
    register(&mut app);
    send(&mut app, Action::Admission(Some(7)));
    tick(&mut app);
    *app.world_mut().resource_mut::<PlayerSnapshot>() = PlayerSnapshot {
        admission: Some(7),
        feet_raw: Some([0.0; 3]),
        scaled_roffset: Some(1.0),
        skip_floor: Some(true),
    };
    app
}

fn send(app: &mut App, action: Action) {
    app.world_mut().write_message(action);
}
fn tick(app: &mut App) {
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_millis(16));
    app.update();
}

fn ready(app: &mut App, loaded: LoadedStyle) {
    app.world_mut()
        .resource_scope(|world, mut state: Mut<State>| {
            state.attempted = true;
            install_loaded(world, &mut state, loaded, 16);
        });
}

fn fixture(images: bool) -> LoadedStyle {
    LoadedStyle {
        style: synthetic_style(),
        frames: if images {
            vec![LoadedFrame {
                name: "synthetic-test-image".to_owned(),
                pixels: image::RgbaImage::from_pixel(2, 2, image::Rgba([80, 240, 100, 255])),
            }]
        } else {
            vec![]
        },
        failures: vec![],
    }
}

fn geometry(admission: u64) -> Action {
    Action::Geometry {
        admission,
        destination: [40.0, 0.0, 1.0],
        points: vec![[0.0, 0.0, 1.0], [40.0, 0.0, 1.0]],
    }
}

#[test]
fn find_path_ecs_end_while_waiting_or_without_images_suppresses_late_replies() {
    let mut app = app();
    send(&mut app, Action::Request { admission: 7 });
    tick(&mut app);
    assert!(app.world().resource::<Status>().can_end(7));
    send(&mut app, Action::End { admission: 7 });
    send(&mut app, geometry(7));
    send(&mut app, Action::NoPath { admission: 7 });
    tick(&mut app);
    let status = app.world().resource::<Status>();
    assert!(!status.can_end(7) && !status.active(7) && status.locally_ended(7));
    ready(&mut app, fixture(false));
    tick(&mut app);
    assert!(app.world().resource::<Status>().locally_ended(7));
    assert!(!app.world().resource::<Status>().drawable(7));
    send(&mut app, Action::Request { admission: 7 });
    send(&mut app, geometry(7));
    for _ in 0..4 {
        tick(&mut app);
    }
    let status = app.world().resource::<Status>();
    assert!(status.can_end(7) && status.active(7) && !status.drawable(7));
    send(&mut app, Action::End { admission: 7 });
    tick(&mut app);
    assert!(!app.world().resource::<Status>().can_end(7));
}

#[test]
fn find_path_ecs_nopath_keeps_acceptance_but_clears_active_and_waiting() {
    let mut app = app();
    ready(&mut app, fixture(true));
    send(&mut app, Action::Request { admission: 7 });
    send(&mut app, Action::NoPath { admission: 7 });
    tick(&mut app);
    assert!(!app.world().resource::<Status>().can_end(7));
    send(&mut app, geometry(7));
    for _ in 0..4 {
        tick(&mut app);
    }
    let status = app.world().resource::<Status>();
    assert!(status.can_end(7) && status.active(7) && status.drawable(7));
    assert!(!status.can_end(8) && !status.drawable(8));
}

#[test]
fn find_path_ecs_draw_rewrites_one_owned_mesh_and_end_removes_it() {
    let mut app = app();
    ready(&mut app, fixture(true));
    send(&mut app, Action::Request { admission: 7 });
    send(&mut app, geometry(7));
    for _ in 0..4 {
        tick(&mut app);
    }
    let drawn = app.world().resource::<State>().drawn.as_ref().unwrap();
    let entity = drawn.entity;
    let handle = drawn.mesh.clone();
    let material = app
        .world()
        .get::<MeshMaterial3d<StandardMaterial>>(entity)
        .unwrap()
        .0
        .clone();
    let material = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&material)
        .unwrap();
    assert!(material.unlit && !material.fog_enabled && material.cull_mode.is_none());
    assert_eq!(material.alpha_mode, AlphaMode::Add);
    tick(&mut app);
    assert_eq!(
        app.world()
            .resource::<State>()
            .drawn
            .as_ref()
            .unwrap()
            .entity,
        entity
    );
    assert!(
        app.world()
            .resource::<Assets<Mesh>>()
            .get(&handle)
            .unwrap()
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .is_some()
    );
    send(&mut app, Action::End { admission: 7 });
    tick(&mut app);
    assert!(app.world().get_entity(entity).is_err());
    assert!(
        app.world()
            .resource::<Assets<Mesh>>()
            .get(&handle)
            .is_none()
    );
    assert!(!app.world().resource::<Status>().drawable(7));
}

#[test]
fn find_path_ecs_scene_teardown_clears_mesh_material_and_image_ownership() {
    let mut app = app();
    ready(&mut app, fixture(true));
    app.insert_resource(crate::scene::SceneInfo {
        zone_name: "test".to_owned(),
    });
    send(&mut app, Action::Request { admission: 7 });
    send(&mut app, geometry(7));
    for _ in 0..4 {
        tick(&mut app);
    }
    assert!(app.world().resource::<Status>().drawable(7));
    app.world_mut().remove_resource::<crate::scene::SceneInfo>();
    tick(&mut app);
    assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 0);
    assert_eq!(app.world().resource::<Assets<StandardMaterial>>().len(), 0);
    assert_eq!(app.world().resource::<Assets<Image>>().len(), 0);
    assert!(!app.world().resource::<Status>().can_end(7));
}

#[test]
fn find_path_ecs_missing_or_stale_model_hides_the_mesh_without_ending_request() {
    let mut app = app();
    ready(&mut app, fixture(true));
    send(&mut app, Action::Request { admission: 7 });
    send(&mut app, geometry(7));
    for _ in 0..4 {
        tick(&mut app);
    }
    assert!(app.world().resource::<Status>().drawable(7));
    let player = app.world().resource::<PlayerSnapshot>().clone();
    for missing in [
        PlayerSnapshot {
            admission: Some(6),
            ..player.clone()
        },
        PlayerSnapshot {
            feet_raw: None,
            ..player.clone()
        },
        PlayerSnapshot {
            scaled_roffset: None,
            ..player.clone()
        },
        PlayerSnapshot {
            skip_floor: None,
            ..player.clone()
        },
    ] {
        *app.world_mut().resource_mut::<PlayerSnapshot>() = missing;
        tick(&mut app);
        let status = app.world().resource::<Status>();
        assert!(status.can_end(7) && status.active(7) && !status.drawable(7));
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 0);
    }
    *app.world_mut().resource_mut::<PlayerSnapshot>() = player;
    for _ in 0..4 {
        tick(&mut app);
    }
    assert!(app.world().resource::<Status>().drawable(7));
}

#[test]
fn find_path_ecs_stale_scope_unknown_model_and_finish_are_local_only() {
    let mut app = app();
    ready(&mut app, fixture(false));
    send(&mut app, Action::Request { admission: 6 });
    send(&mut app, geometry(6));
    tick(&mut app);
    assert!(!app.world().resource::<Status>().active(7));
    send(&mut app, Action::Request { admission: 7 });
    send(&mut app, geometry(7));
    app.world_mut().resource_mut::<PlayerSnapshot>().skip_floor = None;
    for _ in 0..4 {
        tick(&mut app);
    }
    assert!(app.world().resource::<Status>().can_end(7));
    assert!(!app.world().resource::<Status>().drawable(7));
    app.world_mut().resource_mut::<PlayerSnapshot>().skip_floor = Some(true);
    send(
        &mut app,
        Action::Geometry {
            admission: 7,
            destination: [0.5, 0.0, 1.0],
            points: vec![[0.0, 0.0, 1.0], [0.5, 0.0, 1.0]],
        },
    );
    tick(&mut app);
    assert!(app.world().resource::<Status>().locally_ended(7));
    assert!(!app.world().resource::<Status>().can_end(7));
    send(&mut app, Action::Admission(Some(8)));
    send(&mut app, geometry(7));
    tick(&mut app);
    assert!(!app.world().resource::<Status>().active(8));
}

#[test]
fn find_path_view_alpha_clamps_both_edges_and_uses_native_byte_quantization() {
    let range = Range {
        min: 10.0,
        max: 20.0,
    };
    assert_eq!(view_opacity(5.0, range), 255);
    assert_eq!(view_opacity(10.0, range), 255);
    assert_eq!(view_opacity(15.0, range), 128);
    assert_eq!(view_opacity(20.0, range), 0);
    assert_eq!(view_opacity(25.0, range), 0);
}

fn fog_camera(app: &mut App) -> Entity {
    app.world_mut()
        .spawn((
            crate::camera::OrbitCamera {
                focus: Vec3::ZERO,
                radius: 10.0,
                yaw: 0.0,
                pitch: 0.0,
                pulled: None,
                view: default(),
                look: 0.0,
            },
            GlobalTransform::IDENTITY,
            bevy::pbr::DistanceFog {
                falloff: bevy::pbr::FogFalloff::Linear {
                    start: 20.0,
                    end: 50.0,
                },
                ..default()
            },
        ))
        .id()
}

#[test]
fn find_path_ends_in_the_haze_under_water_whatever_fog_the_day_has_written() {
    let mut app = App::new();
    let camera = fog_camera(&mut app);
    let ends = |app: &mut App| {
        let (_, range) = view_range(app.world_mut(), None).unwrap();
        (range.min, range.max)
    };
    assert_eq!(ends(&mut app), (20.0, 50.0));
    let haze = bevy::pbr::DistanceFog {
        falloff: bevy::pbr::FogFalloff::Linear {
            start: 2.0,
            end: 30.0,
        },
        ..default()
    };
    let worn = crate::water::Haze::over_nothing(haze);
    app.world_mut().entity_mut(camera).insert(worn);
    assert_eq!(ends(&mut app), (2.0, 30.0));
}

#[test]
fn find_path_view_range_off_on_and_zone_loss_never_remember_old_pairs() {
    use eq_client_core::{
        WorldEvent,
        clock::{Fog, ZoneSky},
    };
    use eq_client_state::online::testing as session;
    let mut app = app();
    let mut online = crate::online::OnlineState::new(true);
    session::admit(&mut online, 7, session::player(9));
    let sky = ZoneSky {
        sky: 1,
        time_type: 1,
        fog: [Fog {
            color: [0; 3],
            near: 10.0,
            far: 160.0,
        }; 4],
    };
    session::news(&mut online, [WorldEvent::Sky(sky)]);
    app.insert_resource(online)
        .init_resource::<OptionsState>()
        .insert_resource(ViewerSettings(ViewerConfig::default()))
        .insert_resource(crate::scene::SceneInfo {
            zone_name: "qeytoqrg".to_owned(),
        });
    let camera = fog_camera(&mut app);
    assert_eq!(
        view_range(app.world_mut(), Some(7)).unwrap().1,
        Range {
            min: 20.0,
            max: 50.0
        }
    );
    app.world_mut()
        .entity_mut(camera)
        .remove::<bevy::pbr::DistanceFog>();
    for clear in [false, true, false] {
        app.world_mut()
            .resource_mut::<OptionsState>()
            .options
            .qol
            .set(eq_client_core::qol::Fix::ClearView, clear);
        assert_eq!(
            view_range(app.world_mut(), Some(7)).unwrap().1,
            Range {
                min: 10.0,
                max: 160.0
            }
        );
    }
    app.world_mut()
        .entity_mut(camera)
        .insert(bevy::pbr::DistanceFog {
            falloff: bevy::pbr::FogFalloff::Linear {
                start: 10.0,
                end: 160.0,
            },
            ..default()
        });
    assert_eq!(
        view_range(app.world_mut(), Some(7)).unwrap().1,
        Range {
            min: 10.0,
            max: 160.0
        }
    );
    app.world_mut().remove_resource::<crate::scene::SceneInfo>();
    assert!(view_range(app.world_mut(), Some(7)).is_none());
    app.insert_resource(crate::scene::SceneInfo {
        zone_name: "qeytoqrg".to_owned(),
    });
    session::admit(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        8,
        session::player(9),
    );
    assert!(view_range(app.world_mut(), Some(7)).is_none());
    assert!(view_range(app.world_mut(), Some(8)).is_none());
    let sky = ZoneSky {
        fog: [Fog {
            color: [0; 3],
            near: 30.0,
            far: 90.0,
        }; 4],
        ..sky
    };
    session::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [WorldEvent::Sky(sky)],
    );
    app.world_mut()
        .entity_mut(camera)
        .remove::<bevy::pbr::DistanceFog>();
    assert_eq!(
        view_range(app.world_mut(), Some(8)).unwrap().1,
        Range {
            min: 30.0,
            max: 90.0
        }
    );
}

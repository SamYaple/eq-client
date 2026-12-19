//! A passive warning for an admitted zone whose transport has gone quiet.
//! The receive clock measures processing time. It cannot diagnose which end
//! stalled, or tell us that the server considers the character linkdead.

use super::{FrontEnd, OnlineState};
use crate::{loading::Loading, real_clock::RealClock, theme};
use bevy::{picking::Pickable, prelude::*, ui::FocusPolicy};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
struct Warning {
    elapsed: u64,
    remaining: f32,
    ink: Color,
}

/// Titanium's meter gives the first half second free, then drains over
/// three minutes. Its bar changes at 70% and 40%. Only show the degraded
/// range. A transport with a shorter timeout may never reach red.
fn warning(age: Duration) -> Option<Warning> {
    let counted = age.saturating_sub(Duration::from_millis(500));
    let remaining = 1.0 - counted.as_secs_f32() / 180.0;
    if remaining > 0.7 {
        return None;
    }
    Some(Warning {
        elapsed: age.as_secs(),
        remaining: remaining.max(0.0),
        ink: if remaining > 0.4 {
            Color::srgb(1.0, 1.0, 0.0)
        } else {
            Color::srgb(1.0, 0.0, 0.0)
        },
    })
}

fn reading(front: &FrontEnd, online: &OnlineState, now: Instant) -> Option<Warning> {
    let world = online.world();
    if !online.enabled || !world.connected() {
        return None;
    }
    let worker = &front.session.as_ref()?.worker;
    let clock = worker.transport_freshness()?;
    let shown = warning(clock.age_at(world.session_id(), now)?)?;
    (!worker.closed() && !worker.finished()).then_some(shown)
}

#[derive(Component)]
pub(crate) struct Indicator;

#[derive(Component)]
pub(crate) struct Caption(u64);

#[derive(Component)]
pub(crate) struct Bar;

fn words(seconds: u64) -> String {
    format!("No incoming data for {seconds} s")
}

fn spawn(commands: &mut Commands, shown: Warning) {
    commands
        .spawn((
            Indicator,
            Node {
                position_type: PositionType::Absolute,
                top: percent(6),
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(80),
            FocusPolicy::Pass,
            Pickable::IGNORE,
        ))
        .with_children(|row| {
            row.spawn((
                Node {
                    width: px(220),
                    max_width: percent(100),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(6)),
                    row_gap: px(4),
                    ..default()
                },
                BackgroundColor(theme::SCRIM),
                FocusPolicy::Pass,
                Pickable::IGNORE,
            ))
            .with_children(|panel| {
                panel.spawn((
                    Caption(shown.elapsed),
                    theme::text(words(shown.elapsed), theme::Size::Body, theme::INK_BRIGHT),
                    TextLayout::new(Justify::Center, LineBreak::WordOrCharacter),
                    FocusPolicy::Pass,
                    Pickable::IGNORE,
                ));
                panel.spawn((
                    Bar,
                    Node {
                        width: percent(100.0 * shown.remaining),
                        height: px(4),
                        ..default()
                    },
                    BackgroundColor(shown.ink),
                    FocusPolicy::Pass,
                    Pickable::IGNORE,
                ));
            });
        });
}

/// Read the current worker every frame, even while the gameplay queue is
/// catching up. Never carry a reading into another login or zone.
pub(crate) fn present(
    mut commands: Commands,
    (front, online): (Res<FrontEnd>, Res<OnlineState>),
    real: RealClock,
    loading: Option<Res<Loading>>,
    roots: Query<Entity, With<Indicator>>,
    mut captions: Query<(&mut Caption, &mut Text)>,
    mut bars: Query<(&mut Node, &mut BackgroundColor), With<Bar>>,
) {
    let shown = if loading.is_some_and(|loading| loading.covered()) {
        None
    } else {
        reading(&front, &online, real.now())
    };
    let Some(shown) = shown else {
        for root in &roots {
            commands.entity(root).despawn();
        }
        return;
    };
    if roots.is_empty() {
        spawn(&mut commands, shown);
        return;
    }
    for (mut caption, mut text) in &mut captions {
        if caption.0 != shown.elapsed {
            caption.0 = shown.elapsed;
            text.0 = words(shown.elapsed);
        }
    }
    for (mut bar, mut color) in &mut bars {
        bar.width = percent(100.0 * shown.remaining);
        color.0 = shown.ink;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        login::{Worker, testing::past_login},
        online::testing,
        real_clock::TestNow,
    };
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_core::{TransportFreshness, world::Link};
    use std::sync::{Arc, Mutex};

    #[test]
    fn silence_uses_the_receive_meter_thresholds_and_is_yellow_at_one_minute() {
        let at = |ms| warning(Duration::from_millis(ms));
        for ms in [0, 500, 54_499] {
            assert!(at(ms).is_none());
        }
        let yellow = Color::srgb(1.0, 1.0, 0.0);
        let red = Color::srgb(1.0, 0.0, 0.0);
        assert_eq!(at(54_500).unwrap().ink, yellow);
        let minute = at(60_000).unwrap();
        assert_eq!(minute.ink, yellow);
        assert!((minute.remaining - 0.669_444_4).abs() < 0.000_001);
        assert_eq!(at(108_499).unwrap().ink, yellow);
        assert_eq!(at(108_500).unwrap().ink, red);
        assert!(at(180_500).unwrap().remaining.abs() < f32::EPSILON);
        assert!(at(181_000).unwrap().remaining.abs() < f32::EPSILON);
    }

    struct Observed {
        clock: Arc<Mutex<TransportFreshness>>,
        finished: bool,
        closed: bool,
    }

    impl Worker for Observed {
        fn stop(&self) {}
        fn finished(&self) -> bool {
            self.finished
        }
        fn closed(&self) -> bool {
            self.closed
        }
        fn reason(&self) -> Option<String> {
            None
        }
        fn transport_freshness(&self) -> Option<TransportFreshness> {
            Some(*self.clock.lock().unwrap())
        }
    }

    fn worker(received_at: Instant, session_id: u64) -> Observed {
        Observed {
            clock: Arc::new(Mutex::new(TransportFreshness {
                run_id: 19,
                session_id,
                received_at,
            })),
            finished: false,
            closed: false,
        }
    }

    fn front(worker: Observed) -> FrontEnd {
        let mut front = past_login();
        front.session.as_mut().unwrap().worker = Box::new(worker);
        front
    }

    fn admitted() -> OnlineState {
        let mut state = OnlineState::new(true);
        testing::admit(&mut state, 7, testing::player(3));
        state
    }

    #[test]
    fn silence_requires_a_current_live_worker_and_matching_connected_zone() {
        let received = Instant::now();
        let now = received + Duration::from_secs(57);
        let mut online = admitted();
        let current = front(worker(received, 7));
        assert!(reading(&current, &online, now).is_some());
        assert!(reading(&past_login(), &online, now).is_none());
        assert!(reading(&FrontEnd::default(), &online, now).is_none());
        for other in [
            worker(received, 6),
            worker(now + Duration::from_secs(1), 7),
            Observed {
                closed: true,
                ..worker(received, 7)
            },
            Observed {
                finished: true,
                ..worker(received, 7)
            },
        ] {
            assert!(reading(&front(other), &online, now).is_none());
        }
        testing::link(&mut online, Link::Zoning);
        assert!(reading(&current, &online, now).is_none());
        testing::link(&mut online, Link::Ended);
        assert!(reading(&current, &online, now).is_none());
    }

    #[test]
    fn silence_display_updates_in_place_and_retires_on_recovery_or_replacement() {
        let mut world = World::new();
        let received = Instant::now();
        world.insert_resource(admitted());
        let observed = worker(received, 7);
        let clock = observed.clock.clone();
        world.insert_resource(front(observed));
        let frame = |world: &mut World, seconds| {
            world.insert_resource(TestNow(received + Duration::from_secs(seconds)));
            world.run_system_once(present).unwrap();
        };
        frame(&mut world, 54);
        assert!(world.query::<&Indicator>().iter(&world).next().is_none());
        frame(&mut world, 55);
        let root = world
            .query_filtered::<Entity, With<Indicator>>()
            .single(&world)
            .unwrap();
        assert_eq!(
            world.query::<&Text>().single(&world).unwrap().0,
            "No incoming data for 55 s"
        );
        let mut nodes = world.query_filtered::<(&Pickable, &FocusPolicy), With<Node>>();
        assert_eq!(nodes.iter(&world).count(), 4);
        for (picking, focus) in nodes.iter(&world) {
            assert_eq!(picking, &Pickable::IGNORE);
            assert!(matches!(focus, FocusPolicy::Pass));
        }
        frame(&mut world, 56);
        assert_eq!(
            world
                .query_filtered::<Entity, With<Indicator>>()
                .single(&world)
                .unwrap(),
            root
        );
        assert_eq!(
            world.query::<&Text>().single(&world).unwrap().0,
            "No incoming data for 56 s"
        );
        frame(&mut world, 109);
        assert_eq!(
            world
                .query_filtered::<&BackgroundColor, With<Bar>>()
                .single(&world)
                .unwrap()
                .0,
            Color::srgb(1.0, 0.0, 0.0)
        );
        clock.lock().unwrap().received_at = received + Duration::from_secs(110);
        frame(&mut world, 110);
        assert_eq!(world.query::<&Node>().iter(&world).count(), 0);
        frame(&mut world, 165);
        assert_eq!(world.query::<&Indicator>().iter(&world).count(), 1);
        world.insert_resource(Loading::covering_for_tests());
        frame(&mut world, 166);
        assert_eq!(world.query::<&Node>().iter(&world).count(), 0);
        world.remove_resource::<Loading>();
        frame(&mut world, 167);
        assert_eq!(world.query::<&Indicator>().iter(&world).count(), 1);
        world.insert_resource(past_login());
        frame(&mut world, 168);
        assert_eq!(world.query::<&Node>().iter(&world).count(), 0);
        assert!(world.resource::<OnlineState>().world().connected());
    }
}

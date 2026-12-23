//! Inventory response, starting when Bevy's key or mouse messages are first
//! sampled here. Only a matching dispatch in this update can consume an edge.
//! The last checkpoint observes CPU UI state in Last, before render extraction.

use super::{Frame, Shown, WindowId};
use crate::{
    figures::Figures,
    keys::{Act, KeyMap, Keys},
    real_clock::RealClock,
    script::AuthoredInput,
};
use bevy::{input::keyboard::KeyboardInput, prelude::*, window::PrimaryWindow};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const LIMIT: usize = 100;
const ACTION: Act = Act::Toggle(WindowId::Inventory);

#[derive(Debug, PartialEq)]
struct Sample {
    dispatch: Duration,
    change: Duration,
    layout: Option<Duration>,
}

#[derive(Clone, Copy)]
enum Origin {
    Key(KeyCode),
    Release(Duration),
}

struct Edge {
    origin: Origin,
    observed: Instant,
    before: Option<(Entity, bool)>,
}

pub(super) struct Dispatch {
    edge: Edge,
    at: Instant,
    was_open: bool,
    change: Option<Instant>,
}

impl Dispatch {
    pub(super) fn changed(&mut self, open: bool, clock: &RealClock) {
        if open != self.was_open {
            self.change = Some(clock.now());
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct Trace {
    update: u64,
    edge: Option<Edge>,
    dispatch: Option<Dispatch>,
    recent: VecDeque<Sample>,
    mouse: VecDeque<Sample>,
    down: Option<(Entity, Instant)>,
}

impl Trace {
    pub(super) fn dispatch(
        &mut self,
        keys: &Keys,
        was_open: bool,
        button_clicks: usize,
        clock: &RealClock,
    ) -> Option<&mut Dispatch> {
        let edge = self.edge.take()?;
        // A rebound chord, second fresh binding or script makes the source ambiguous.
        if keys.script_active() {
            return None;
        }
        let matched = match edge.origin {
            Origin::Key(key) => {
                button_clicks == 0
                    && keys.pressed(ACTION)
                    && keys.input.just_pressed(key)
                    && keys.map.keys(ACTION).any(|code| code == key)
                    && !keys
                        .map
                        .keys(ACTION)
                        .any(|code| code != key && keys.input.just_pressed(code))
            }
            Origin::Release(_) => button_clicks == 1 && !keys.pressed(ACTION),
        };
        if !matched {
            return None;
        }
        Some(self.dispatch.insert(Dispatch {
            edge,
            at: clock.now(),
            was_open,
            change: None,
        }))
    }

    fn record(recent: &mut VecDeque<Sample>, sample: Sample) {
        if recent.len() == LIMIT {
            recent.pop_front();
        }
        recent.push_back(sample);
    }

    fn layout_figures(recent: &VecDeque<Sample>) -> Option<Figures> {
        Figures::of(&recent.iter().filter_map(|s| s.layout).collect::<Vec<_>>())
    }

    fn report(&self, origin: Origin, open: bool) {
        let (recent, kind, held) = match origin {
            Origin::Key(_) => (&self.recent, "key_press", None),
            Origin::Release(held) => (&self.mouse, "mouse_release", Some(held)),
        };
        let Some(sample) = recent.back() else {
            return;
        };
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        let ranks = |figures: Figures| {
            serde_json::json!({
                "count": figures.frames, "p50": figures.p50_ms, "p95": figures.p95_ms,
                "p99": figures.p99_ms, "worst": figures.max_ms,
            })
        };
        let summary = |get: fn(&Sample) -> Duration| {
            Figures::of(&recent.iter().map(get).collect::<Vec<_>>()).map(ranks)
        };
        let row = serde_json::json!({
            "source": kind, "hold_ms": held.map(ms), "update": self.update, "hardware_to_client_ms": null, "presentation_ms": null,
            "panel": sample.layout.map(|_| if open { "measured_open" } else { "display_none" }),
            "open": open, "dispatch_ms": ms(sample.dispatch), "change_ms": ms(sample.change),
            "cpu_layout_ms": sample.layout.map(ms),
            "rolling_ms": {
                "dispatch": summary(|s| s.dispatch),
                "change": summary(|s| s.change),
                "cpu_layout": Self::layout_figures(recent).map(ranks),
            }
        });
        info!("Inventory latency from PreUpdate (GPU presentation unknown) {row}");
    }
}

pub(super) fn install(app: &mut App) {
    if std::env::var_os("EQ_INPUT_LATENCY").is_some_and(|flag| flag == "1") {
        enable(app);
    }
}

fn enable(app: &mut App) {
    app.init_resource::<Trace>()
        .add_systems(
            PreUpdate,
            observe
                .in_set(crate::InputPhase::Devices)
                .after(crate::mouse::handedness),
        )
        .add_systems(Last, finish);
}

type Panels<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static WindowId,
        &'static Node,
        &'static ComputedNode,
        &'static InheritedVisibility,
    ),
    With<Frame>,
>;

fn panel(panels: &Panels) -> Option<(Entity, bool)> {
    let (id, _, node, measured, inherited) = panels
        .iter()
        .find(|(_, window, ..)| **window == WindowId::Inventory)?;
    if node.display == Display::None {
        return Some((id, false));
    }
    let size = measured.size();
    (inherited.get() && size.is_finite() && size.min_element() > 0.0).then_some((id, true))
}

fn observe(
    mut trace: ResMut<Trace>,
    (mut events, mut mouse): (
        MessageReader<KeyboardInput>,
        MessageReader<bevy::input::mouse::MouseButtonInput>,
    ),
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    authored: Option<Res<AuthoredInput>>,
    map: Res<KeyMap>,
    panels: Panels,
    clock: RealClock,
) {
    trace.edge = None;
    trace.update = trace.update.saturating_add(1);
    let primary = windows
        .single()
        .ok()
        .filter(|(_, window)| window.focused)
        .map(|(id, _)| id);
    // A release counts only after one left press in the same focused window.
    // Keep the human hold separate from client response after release.
    let mut left = mouse
        .read()
        .filter(|event| event.button == MouseButton::Left);
    let event = left.next();
    if primary.is_none() || left.count() != 0 {
        trace.down = None;
    } else if let Some(event) = event {
        let previous = trace.down.take();
        if Some(event.window) == primary {
            if event.state.is_pressed() {
                trace.down = Some((event.window, clock.now()));
            } else if let Some((window, down)) = previous
                && window == event.window
            {
                let observed = clock.now();
                trace.edge = Some(Edge {
                    origin: Origin::Release(observed.saturating_duration_since(down)),
                    observed,
                    before: panel(&panels),
                });
            }
        }
    }
    // Drain every message even on ambiguity, including last update's script replay.
    let mut edges = events.read_with_id().filter(|(event, id)| {
        event.state.is_pressed()
            && !event.repeat
            && !authored.as_ref().is_some_and(|a| a.typed(*id))
            && map.keys(ACTION).any(|key| key == event.key_code)
    });
    if let Some((event, _)) = edges.next() {
        let observed = clock.now();
        let unique = edges.count() == 0 && Some(event.window) == primary;
        if trace.edge.take().is_none() && unique {
            trace.edge = Some(Edge {
                origin: Origin::Key(event.key_code),
                observed,
                before: panel(&panels),
            });
        }
    }
}

fn finish(mut trace: ResMut<Trace>, panels: Panels, shown: Res<Shown>, clock: RealClock) {
    trace.edge = None;
    let Some(dispatch) = trace.dispatch.take() else {
        return;
    };
    let Some(change) = dispatch.change else {
        return;
    };
    let start = dispatch.edge.observed;
    let open = !dispatch.was_open;
    // Missing, duplicate, replaced, still unmeasured, or superseded panels
    // supply no layout time. Never join to a panel from a later update.
    let layout = dispatch.edge.before.and_then(|(id, before)| {
        (before == dispatch.was_open
            && shown.is_open(WindowId::Inventory) == open
            && panel(&panels) == Some((id, open)))
        .then(|| clock.now().duration_since(start))
    });
    let recent = match dispatch.edge.origin {
        Origin::Key(_) => &mut trace.recent,
        Origin::Release(_) => &mut trace.mouse,
    };
    Trace::record(
        recent,
        Sample {
            dispatch: dispatch.at.duration_since(start),
            change: change.duration_since(start),
            layout,
        },
    );
    trace.report(dispatch.edge.origin, open);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls_base::Button;
    use crate::controls_base::Interaction;
    use crate::{
        inventory::Panel,
        keys::{Act, Chord},
        real_clock::TestNow,
        windows::{Shown, WindowId},
    };
    use bevy::{
        input::{
            ButtonState, InputPlugin, InputSystems,
            keyboard::{Key, KeyboardInput},
        },
        window::PrimaryWindow,
    };
    use std::time::Instant;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn fixture() -> (App, Entity) {
        let mut app = crate::testing::app();
        enable(&mut app);
        app.add_plugins(InputPlugin)
            .insert_resource(TestNow(Instant::now()))
            .add_systems(PreUpdate, crate::keys::presses::capture.after(InputSystems))
            .add_systems(
                Update,
                (
                    |mut time: ResMut<TestNow>| time.0 += MS(7),
                    crate::windows::toggle,
                    crate::inventory::update,
                )
                    .chain(),
            )
            .add_systems(PostUpdate, |mut time: ResMut<TestNow>| time.0 += MS(24));
        // The genuine Inventory presenter sets display before it needs any rows.
        // Supply the measured size and inherited visibility explicitly here.
        let panel = app
            .world_mut()
            .spawn((
                Panel,
                WindowId::Inventory,
                crate::windows::Frame::default(),
                Node {
                    display: Display::None,
                    ..default()
                },
                ComputedNode {
                    size: Vec2::splat(100.0),
                    ..default()
                },
                InheritedVisibility::VISIBLE,
            ))
            .id();
        (app, panel)
    }

    fn key(app: &mut App, key_code: KeyCode, state: ButtonState, repeat: bool) {
        let world = app.world_mut();
        let window = world
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(world)
            .unwrap();
        world.write_message(KeyboardInput {
            key_code,
            logical_key: Key::Character("i".into()),
            text: None,
            repeat,
            state,
            window,
        });
    }

    #[test]
    fn inventory_dispatch_and_cpu_layout_have_separate_controlled_delays() {
        let (mut app, panel) = fixture();
        crate::keys::testing::bind(
            &mut app,
            Act::Toggle(WindowId::Inventory),
            Chord::key(KeyCode::KeyP),
        );
        key(&mut app, KeyCode::KeyP, ButtonState::Pressed, false);
        app.update();
        assert!(app.world().resource::<Shown>().is_open(WindowId::Inventory));
        assert_eq!(
            app.world().get::<Node>(panel).unwrap().display,
            Display::Flex
        );
        let trace = app.world().resource::<Trace>();
        assert_eq!(trace.recent.len(), 1);
        assert_eq!(
            trace.recent[0],
            Sample {
                dispatch: MS(7),
                change: MS(7),
                layout: Some(MS(31))
            }
        );
        key(&mut app, KeyCode::KeyP, ButtonState::Released, false);
        app.update();
        key(&mut app, KeyCode::KeyP, ButtonState::Pressed, false);
        app.update();
        assert_eq!(
            app.world().get::<Node>(panel).unwrap().display,
            Display::None
        );
        let trace = app.world().resource::<Trace>();
        assert_eq!(trace.recent.len(), 2);
        assert_eq!(trace.recent[1].layout, Some(MS(31)));
    }

    #[test]
    fn missing_measurement_is_not_a_zero_or_a_later_frame() {
        let (mut app, panel) = fixture();
        app.world_mut().get_mut::<ComputedNode>(panel).unwrap().size = Vec2::ZERO;
        key(&mut app, KeyCode::KeyI, ButtonState::Pressed, false);
        app.update();
        app.world_mut().get_mut::<ComputedNode>(panel).unwrap().size = Vec2::splat(100.0);
        app.update();
        let trace = app.world().resource::<Trace>();
        assert_eq!(trace.recent.len(), 1);
        assert_eq!(trace.recent[0].layout, None);
        assert!(Trace::layout_figures(&trace.recent).is_none());
    }

    #[test]
    fn repeats_unfocused_and_synthetic_key_state_cannot_supply_a_native_edge() {
        let (mut app, _) = fixture();
        key(&mut app, KeyCode::KeyI, ButtonState::Pressed, true);
        app.update();
        key(&mut app, KeyCode::KeyI, ButtonState::Released, false);
        app.update();
        let world = app.world_mut();
        world
            .query::<&mut Window>()
            .single_mut(world)
            .unwrap()
            .focused = false;
        key(&mut app, KeyCode::KeyI, ButtonState::Pressed, false);
        app.update();
        let world = app.world_mut();
        world
            .query::<&mut Window>()
            .single_mut(world)
            .unwrap()
            .focused = true;
        let open = world.resource::<Shown>().is_open(WindowId::Inventory);
        app.add_systems(
            PreUpdate,
            (|mut keys: ResMut<ButtonInput<KeyCode>>| {
                keys.reset_all();
                keys.press(KeyCode::KeyI);
            })
            .after(InputSystems),
        );
        app.update();
        assert_ne!(
            app.world().resource::<Shown>().is_open(WindowId::Inventory),
            open
        );
        assert!(app.world().resource::<Trace>().recent.is_empty());
    }

    #[test]
    fn ambiguous_and_consumed_edges_leave_real_routing_alone() {
        let (mut app, _) = fixture();
        key(&mut app, KeyCode::KeyI, ButtonState::Pressed, false);
        key(&mut app, KeyCode::KeyI, ButtonState::Released, false);
        key(&mut app, KeyCode::KeyI, ButtonState::Pressed, false);
        app.update();
        assert!(app.world().resource::<Shown>().is_open(WindowId::Inventory));
        key(&mut app, KeyCode::KeyI, ButtonState::Released, false);
        app.update();
        app.world_mut()
            .resource_mut::<eq_client_state::asks::Asks>()
            .ask(crate::windows::Toggled(WindowId::Inventory));
        key(&mut app, KeyCode::KeyI, ButtonState::Pressed, false);
        app.update();
        assert!(!app.world().resource::<Shown>().is_open(WindowId::Inventory));
        key(&mut app, KeyCode::KeyI, ButtonState::Released, false);
        app.update();
        app.add_systems(
            Update,
            (|mut keys: ResMut<ButtonInput<KeyCode>>| {
                keys.clear_just_pressed(KeyCode::KeyI);
            })
            .before(crate::windows::toggle),
        );
        key(&mut app, KeyCode::KeyI, ButtonState::Pressed, false);
        app.update();
        assert!(!app.world().resource::<Shown>().is_open(WindowId::Inventory));
        let trace = app.world().resource::<Trace>();
        assert!(trace.edge.is_none() && trace.dispatch.is_none() && trace.recent.is_empty());
    }

    fn selector() -> (App, Entity) {
        let (mut app, _) = fixture();
        // The shared app already installs the tracker. Order that one instance after input.
        app.configure_sets(PreUpdate, InputSystems.before(crate::clicks::track));
        let entity = app
            .world_mut()
            .spawn((Button, crate::windows::SelectorButton(WindowId::Inventory)))
            .id();
        (app, entity)
    }

    fn left(app: &mut App, selector: Entity, state: ButtonState) {
        let world = app.world_mut();
        let window = world
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(world)
            .unwrap();
        *world.get_mut::<Interaction>(selector).unwrap() = if state.is_pressed() {
            Interaction::Pressed
        } else {
            Interaction::Hovered
        };
        world.write_message(bevy::input::mouse::MouseButtonInput {
            button: MouseButton::Left,
            state,
            window,
        });
    }

    #[test]
    fn mouse_release_excludes_hold_and_keeps_keyboard_statistics_separate() {
        let (mut app, button) = selector();
        left(&mut app, button, ButtonState::Pressed);
        app.update();
        assert!(!app.world().resource::<Shown>().is_open(WindowId::Inventory));
        app.world_mut().resource_mut::<TestNow>().0 += MS(500);
        left(&mut app, button, ButtonState::Released);
        app.update();
        assert!(app.world().resource::<Shown>().is_open(WindowId::Inventory));
        let trace = app.world().resource::<Trace>();
        assert_eq!(trace.mouse.len(), 1);
        assert_eq!(
            trace.mouse[0],
            Sample {
                dispatch: MS(7),
                change: MS(7),
                layout: Some(MS(31))
            }
        );
        assert_eq!(trace.recent.len(), 0);
        key(&mut app, KeyCode::KeyI, ButtonState::Pressed, false);
        app.update();
        let trace = app.world().resource::<Trace>();
        assert_eq!((trace.mouse.len(), trace.recent.len()), (1, 1));
    }

    #[test]
    fn missing_mixed_or_unfocused_mouse_edges_cannot_supply_a_sample() {
        for case in ["unfocused", "mixed", "missed"] {
            let (mut app, button) = selector();
            left(&mut app, button, ButtonState::Pressed);
            app.update();
            if case == "unfocused" {
                let world = app.world_mut();
                world
                    .query_filtered::<&mut Window, With<PrimaryWindow>>()
                    .single_mut(world)
                    .unwrap()
                    .focused = false;
                app.update();
                let world = app.world_mut();
                world
                    .query_filtered::<&mut Window, With<PrimaryWindow>>()
                    .single_mut(world)
                    .unwrap()
                    .focused = true;
            } else if case == "mixed" {
                key(&mut app, KeyCode::KeyI, ButtonState::Pressed, false);
            } else {
                app.world_mut()
                    .resource_mut::<crate::clicks::LeftButton>()
                    .claim(button);
            }
            left(&mut app, button, ButtonState::Released);
            app.update();
            let trace = app.world().resource::<Trace>();
            assert_eq!((trace.mouse.len(), trace.recent.len()), (0, 0), "{case}");
            assert_eq!(
                app.world().resource::<Shown>().is_open(WindowId::Inventory),
                case != "missed"
            );
        }
    }

    #[test]
    fn nearest_ranks_cover_only_the_last_hundred_toggles() {
        let mut trace = Trace::default();
        for delay in (1..=101).rev() {
            Trace::record(
                &mut trace.recent,
                Sample {
                    dispatch: MS(1),
                    change: MS(2),
                    layout: Some(MS(delay + 2)),
                },
            );
        }
        let stats = Trace::layout_figures(&trace.recent).unwrap();
        assert_eq!(stats.frames, LIMIT);
        for (actual, wanted) in [
            (stats.p50_ms, 52.),
            (stats.p95_ms, 97.),
            (stats.p99_ms, 101.),
            (stats.max_ms, 102.),
        ] {
            assert!((actual - wanted).abs() < 1e-9);
        }
    }
}

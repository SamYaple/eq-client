//! What a right-click on the map picks, without a window backend.
use super::*;
use crate::{
    map::{Projection, nearby_bounds},
    online::testing,
    windows::KeepsPress,
};
use bevy::ui::ComputedStackIndex;

const SIZE: Vec2 = Vec2::splat(500.0);
/// Where the character's marker is drawn.
const MARKER: Vec2 = Vec2::new(300.0, 200.0);
/// A bare place on the map.
const BARE: Vec2 = Vec2::new(120.0, 340.0);

/// A window over which the map's canvas lies, with one character's marker.
struct Desk {
    app: App,
    window: Entity,
}

fn surface(app: &mut App, centre: Vec2, size: f32, stack: u32, parts: impl Bundle) {
    app.world_mut().spawn((
        Node::default(),
        InheritedVisibility::VISIBLE,
        ComputedNode {
            size: Vec2::splat(size),
            ..default()
        },
        UiGlobalTransform::from(bevy::math::Affine2::from_translation(centre)),
        ComputedStackIndex(stack),
        parts,
    ));
}

impl Desk {
    fn new(option: bool) -> Self {
        let mut app = crate::testing::app();
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 7, testing::player(1));
        testing::spawns(&mut online, vec![testing::pet(9, 0)]);
        app.insert_resource(online)
            .init_resource::<MapWalk>()
            .insert_resource(MapView {
                admission: Some(7),
                projection: Projection::new(nearby_bounds(Vec2::ZERO), SIZE, 0, Vec2::ZERO),
                ..default()
            })
            .add_systems(Update, pick);
        surface(&mut app, SIZE / 2.0, SIZE.x, 1, MapCanvas);
        surface(
            &mut app,
            MARKER,
            12.0,
            2,
            (crate::controls_base::Button, Marker(9)),
        );
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        let mut desk = Self { app, window };
        desk.option(option);
        desk
    }

    fn option(&mut self, on: bool) {
        self.app
            .world_mut()
            .resource_mut::<OptionsState>()
            .options
            .qol
            .set(Fix::WalkFromMap, on);
    }

    fn frame(&mut self, at: Vec2, button: impl FnOnce(&mut ButtonInput<MouseButton>)) {
        let world = self.app.world_mut();
        world
            .get_mut::<Window>(self.window)
            .unwrap()
            .set_physical_cursor_position(Some(at.as_dvec2()));
        let mut mouse = world.resource_mut::<ButtonInput<MouseButton>>();
        mouse.clear();
        button(&mut mouse);
        self.app.update();
    }

    /// Presses the button at one place, lets it go at another, and says what
    /// was asked for.
    fn click(&mut self, button: MouseButton, from: Vec2, to: Vec2) -> Option<Goal> {
        self.frame(from, |mouse| mouse.press(button));
        self.frame(to, |mouse| mouse.release(button));
        self.app.world_mut().resource_mut::<MapWalk>().asked.take()
    }

    fn right(&mut self, at: Vec2) -> Option<Goal> {
        self.click(MouseButton::Right, at, at)
    }

    /// Whether a button for this is on the map.
    fn shows(&mut self, wanted: Action) -> bool {
        self.app.update();
        self.app.update();
        let world = self.app.world_mut();
        world
            .query::<(&Action, &Node)>()
            .iter(world)
            .any(|(action, node)| *action == wanted && node.display == Display::Flex)
    }
}

#[test]
fn a_right_click_picks_the_map_point_under_it_or_the_character_on_it() {
    let mut desk = Desk::new(true);
    let Some(Goal::Spot(point)) = desk.right(BARE) else {
        panic!("no spot was picked");
    };
    let projection = desk.app.world().resource::<MapView>().projection.unwrap();
    assert!(projection.place(point).distance(BARE) < 0.01);
    assert!(matches!(desk.right(MARKER), Some(Goal::Character(who)) if who.id == 9));
}

#[test]
fn a_left_click_a_right_drag_and_a_covered_press_start_no_walk() {
    let mut desk = Desk::new(true);
    assert_eq!(desk.click(MouseButton::Left, BARE, BARE), None);
    let dragged = BARE + Vec2::new(8.0, 0.0);
    assert_eq!(desk.click(MouseButton::Right, BARE, dragged), None);
    surface(&mut desk.app, BARE, 40.0, 3, KeepsPress);
    assert_eq!(desk.right(BARE), None);
}

#[test]
fn a_right_click_does_nothing_while_the_option_is_off() {
    let mut desk = Desk::new(false);
    assert_eq!(desk.right(BARE), None);
    assert_eq!(desk.right(MARKER), None);
}

#[test]
fn the_walk_buttons_follow_the_option_and_the_walk() {
    let mut desk = Desk::new(false);
    desk.app
        .add_systems(Update, present)
        .world_mut()
        .spawn(button(Action::Pinned, "Walk"));
    assert!(!desk.shows(Action::Pinned));
    desk.option(true);
    assert!(desk.shows(Action::Pinned));
    assert!(!desk.shows(Action::Stop));
    desk.app.insert_resource(MapWalk::preview(&[]));
    assert!(desk.shows(Action::Stop));
    desk.app.world_mut().resource_mut::<MapWalk>().end();
    assert!(!desk.shows(Action::Stop));
}

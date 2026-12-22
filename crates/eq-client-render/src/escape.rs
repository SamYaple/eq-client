//! Routes Escape after earlier input owners. In the world an eligible ordinary
//! window close also permits target clearing on the same press; popup, text,
//! menu and inventory-action owners retain their own decision. A separately
//! bound Close Top Window closes only. Before the world, Escape keeps the
//! existing login and character-selection back/quit behavior.
use super::windows::{Stack, WindowId};
use bevy::prelude::*;

/// What this frame's Escape press does, if anything.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Resource)]
pub(crate) enum Escape {
    /// No Escape this frame, or nothing it applies to.
    #[default]
    Unused,
    /// Cancels a pending hotbar hold or carried shortcut, without an item action.
    Hotbar,
    /// Cancels the inventory action under way, such as a split.
    Inventory,
    /// Dismisses the window context menu.
    ContextMenu,
    /// Closes this window.
    Close(WindowId),
    /// Drops the target.
    Target,
    /// Goes back one screen before the world: from character select or the
    /// login server's list of worlds to the login screen, or from a login
    /// under way to the login screen as it was. It never leaves the game.
    /// That the Mac-era client goes back the same way is inferred (recording
    /// checklist 6.326).
    Back,
    /// Leaves the game from the login screen with nothing logging in, as the
    /// official client's Escape does there (Adam 11-23, recording checklist
    /// 6.601; the Mac-era client's the same, inferred). Only once nothing
    /// else on the screen takes the press: an open window closes first and a
    /// login under way stops first. Its own decision, never `Back`, so the
    /// press that brought character select back to the login screen can't
    /// also quit.
    Quit,
}

/// Whether this routed press also permits target clearing after an ordinary
/// window close. The target consumer retains its independent safety guards.
#[derive(Resource, Default)]
pub(crate) struct TargetClear(pub(crate) bool);

/// The windows' frames, by window.
type Frames<'w, 's> =
    Query<'w, 's, (&'static WindowId, &'static Node), With<super::windows::Frame>>;

/// Decides what this frame's Escape press does. An Escape that cancelled
/// typing belongs to the chat. The login screens hold the keyboard for their
/// boxes, so there Escape is theirs whatever the typing.
pub(super) fn route(
    keys: super::keys::Keys,
    inventory: Res<super::inventory::InventoryState>,
    (stack, frames): (Res<Stack>, Frames),
    (online, front): (Res<super::online::OnlineState>, Res<super::login::FrontEnd>),
    (carry, presses): (
        Option<Res<super::hud::hotbar::carry::Carry>>,
        Option<Res<super::hud::hotbar::carry::Presses>>,
    ),
    (mut escape, mut target_clear): (ResMut<Escape>, ResMut<TargetClear>),
    (menu, context): (
        Res<super::windows::menu::Menu>,
        Option<Res<super::windows::context::ContextMenu>>,
    ),
) {
    use super::login::Screen;
    target_clear.0 = false;
    let screen = front.screen(&online);
    let key = keys.input.just_pressed(KeyCode::Escape);
    if !key && keys.pressed(super::keys::Act::CloseTopWindow) {
        *escape = if menu.open {
            Escape::Close(WindowId::Selector)
        } else {
            frontmost(&stack, &frames).map_or(Escape::Unused, Escape::Close)
        };
        return;
    }
    *escape = match screen {
        _ if !key || keys.escape_claimed() => Escape::Unused,
        Screen::World
            if keys.escape_free()
                && (carry.as_ref().is_some_and(|carry| carry.hotkey().is_some())
                    || presses.as_ref().is_some_and(|presses| presses.pending())) =>
        {
            Escape::Hotbar
        }
        _ if context
            .as_deref()
            .is_some_and(super::windows::context::ContextMenu::is_open) =>
        {
            Escape::ContextMenu
        }
        _ if menu.open => Escape::Close(WindowId::Selector),
        _ if screen != Screen::World
            && frames
                .iter()
                .any(|(id, node)| *id == WindowId::Scripts && node.display != Display::None) =>
        {
            Escape::Close(WindowId::Scripts)
        }
        Screen::Login | Screen::Servers if !front.has_login() => Escape::Unused,
        // A login under way stops; with none, an open window closes, and
        // with none of those Escape quits.
        Screen::Login if front.running() => Escape::Back,
        Screen::Login => frontmost(&stack, &frames).map_or(Escape::Quit, Escape::Close),
        Screen::Servers => Escape::Back,
        _ if !keys.escape_free() => Escape::Unused,
        _ if inventory.action_under_way() => Escape::Inventory,
        _ => match frontmost(&stack, &frames) {
            // A pending corpse request has no Loot frame yet. Cancel it
            // without sending a response to an unrelated server dialog.
            Some(WindowId::ServerDialog)
                if online.world().loot().is_some_and(|loot| !loot.granted) =>
            {
                Escape::Close(WindowId::Loot)
            }
            Some(id) => Escape::Close(id),
            // An opening corpse has no frame until the server grants it.
            // Escape can still cancel that request before clearing the target.
            None if online.world().loot().is_some() => Escape::Close(WindowId::Loot),
            // Character select goes back to the login screen, as its Quit
            // does, until Enter World is asked; a run without a login screen,
            // such as the offline preview, has nowhere to go back to.
            None if screen == Screen::Characters => {
                let entering = online
                    .selection
                    .as_ref()
                    .is_some_and(crate::character_select::Selection::entering);
                if front.has_login() && !entering {
                    Escape::Back
                } else {
                    Escape::Unused
                }
            }
            None if online.world().target().selected.is_some() => Escape::Target,
            None => Escape::Unused,
        },
    };
    target_clear.0 = screen == Screen::World
        && matches!(*escape, Escape::Close(id)
            if id.describe().layer == super::windows::Layer::Floating)
        && online.world().loot().is_none_or(|loot| loot.granted);
}

/// Resolve the server dialog's fixed layer before the movable inspectors
/// and floating windows underneath it.
fn frontmost(stack: &Stack, frames: &Frames) -> Option<WindowId> {
    let open = |id: &WindowId| {
        id.describe().closes_on_escape
            && frames
                .iter()
                .any(|(frame, node)| frame == id && node.display != Display::None)
    };
    if open(&WindowId::ServerDialog) {
        return Some(WindowId::ServerDialog);
    }
    let popups = stack
        .front_to_back()
        .filter(|id| id.describe().layer == super::windows::Layer::Popup);
    popups.chain(stack.front_to_back()).find(open)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = crate::testing::app();
        app.add_systems(Update, route);
        app
    }

    fn press(app: &mut App) -> Escape {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        *app.world().resource::<Escape>()
    }

    fn window(app: &mut App, id: WindowId) -> Entity {
        app.world_mut()
            .spawn((id, Node::default(), super::super::windows::Frame::default()))
            .id()
    }

    #[test]
    fn target_clear_is_only_for_ordinary_world_closes_and_resets_for_explicit_close() {
        for id in [WindowId::Inventory, WindowId::Item, WindowId::ServerDialog] {
            let mut app = app();
            crate::online::testing::admit(
                &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
                1,
                crate::online::testing::player(1),
            );
            window(&mut app, id);
            assert_eq!(press(&mut app), Escape::Close(id));
            assert_eq!(
                app.world().resource::<TargetClear>().0,
                id.describe().layer == super::super::windows::Layer::Floating
            );
            crate::keys::testing::bind(
                &mut app,
                crate::keys::Act::CloseTopWindow,
                crate::keys::Chord::key(KeyCode::KeyK),
            );
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyK);
            app.update();
            assert_eq!(*app.world().resource::<Escape>(), Escape::Close(id));
            assert!(!app.world().resource::<TargetClear>().0);
        }
    }

    #[test]
    fn the_corner_menu_consumes_escape_before_an_open_workbench() {
        let mut app = app();
        window(&mut app, WindowId::Scripts);
        app.world_mut()
            .resource_mut::<super::super::windows::menu::Menu>()
            .open = true;
        assert_eq!(press(&mut app), Escape::Close(WindowId::Selector));
        app.world_mut()
            .resource_mut::<super::super::windows::menu::Menu>()
            .open = false;
        assert_eq!(press(&mut app), Escape::Close(WindowId::Scripts));
    }

    #[test]
    fn escape_closes_the_frontmost_open_window_first_then_the_target() {
        let mut app = app();
        let inventory = window(&mut app, WindowId::Inventory);
        window(&mut app, WindowId::Spellbook);
        window(&mut app, WindowId::Effects);
        app.world_mut()
            .resource_mut::<Stack>()
            .raise(WindowId::Spellbook);
        assert_eq!(press(&mut app), Escape::Close(WindowId::Spellbook));
        app.world_mut()
            .resource_mut::<Stack>()
            .raise(WindowId::Inventory);
        assert_eq!(press(&mut app), Escape::Close(WindowId::Inventory));
        // A closed window is passed over; the effects window never closes.
        app.world_mut().get_mut::<Node>(inventory).unwrap().display = Display::None;
        assert_eq!(press(&mut app), Escape::Close(WindowId::Spellbook));
        // An inspected item sits above the rest and closes first.
        window(&mut app, WindowId::Item);
        assert_eq!(press(&mut app), Escape::Close(WindowId::Item));
    }

    #[test]
    fn escape_uses_the_order_of_overlapping_inspectors() {
        let mut app = app();
        window(&mut app, WindowId::Item);
        window(&mut app, WindowId::PlayerInspection);
        let dialog = window(&mut app, WindowId::ServerDialog);
        assert_eq!(press(&mut app), Escape::Close(WindowId::ServerDialog));
        app.world_mut().get_mut::<Node>(dialog).unwrap().display = Display::None;
        for id in [WindowId::PlayerInspection, WindowId::Item] {
            app.world_mut().resource_mut::<Stack>().raise(id);
            assert_eq!(press(&mut app), Escape::Close(id));
        }
    }

    #[test]
    fn scripts_follow_the_same_escape_order_as_other_world_windows() {
        let mut app = app();
        window(&mut app, WindowId::Scripts);
        window(&mut app, WindowId::Options);
        app.world_mut()
            .resource_mut::<Stack>()
            .raise(WindowId::Options);
        assert_eq!(press(&mut app), Escape::Close(WindowId::Options));
        app.world_mut()
            .resource_mut::<Stack>()
            .raise(WindowId::Scripts);
        assert_eq!(press(&mut app), Escape::Close(WindowId::Scripts));
        window(&mut app, WindowId::Item);
        assert_eq!(press(&mut app), Escape::Close(WindowId::Item));
        app.insert_resource(crate::online::OnlineState::new(true));
        assert_eq!(press(&mut app), Escape::Close(WindowId::Scripts));
    }

    #[test]
    fn a_separately_bound_close_top_closes_only_the_frontmost_window() {
        use crate::keys::{Act, Chord};
        let mut app = app();
        crate::keys::testing::bind(&mut app, Act::CloseTopWindow, Chord::key(KeyCode::KeyK));
        let entity = window(&mut app, WindowId::Options);
        app.world_mut()
            .resource_mut::<Stack>()
            .raise(WindowId::Options);
        let close = |app: &mut App| {
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.reset_all();
            input.press(KeyCode::KeyK);
            app.update();
            *app.world().resource::<Escape>()
        };
        assert_eq!(close(&mut app), Escape::Close(WindowId::Options));
        app.world_mut().despawn(entity);
        let mut online = crate::online::OnlineState::new(true);
        crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
        online.select_target(Some(1));
        app.insert_resource(online);
        assert_eq!(close(&mut app), Escape::Unused);
        assert_eq!(press(&mut app), Escape::Target);
    }

    #[test]
    fn with_no_window_open_escape_drops_the_target() {
        let mut app = app();
        let mut online = crate::online::OnlineState::new(true);
        crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
        online.select_target(Some(1));
        app.insert_resource(online);
        assert_eq!(press(&mut app), Escape::Target);
        app.world_mut()
            .resource_mut::<crate::keys::Typing>()
            .composing = true;
        assert_eq!(press(&mut app), Escape::Unused);
    }

    /// The app with Bevy's text boxes, the chat's routing and this module's.
    fn box_app() -> App {
        let mut app = crate::testing::app();
        crate::online::testing::admit(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            1,
            crate::online::testing::player(1),
        );
        app.add_plugins((
            bevy::input::InputPlugin,
            bevy::input_focus::InputDispatchPlugin,
            bevy::input_focus::InputFocusPlugin,
            bevy::ui_widgets::TextInputPlugin,
        ))
        .add_message::<bevy::window::Ime>()
        .add_message::<bevy::picking::events::PointerRelease>()
        .init_resource::<bevy::picking::events::PointerState>()
        .init_resource::<UiScale>()
        .init_resource::<crate::windows::pointer::Wheel>()
        .add_observer(crate::keys::boxes_keep_escape)
        .add_systems(Update, (crate::chat::input, route).chain());
        app
    }

    /// The box as its window builds it.
    fn built(app: &mut App, build: impl FnOnce(&mut ChildSpawnerCommands)) -> Entity {
        let mut commands = app.world_mut().commands();
        let parent = commands.spawn(Node::default()).with_children(build).id();
        app.world_mut().flush();
        app.world().get::<Children>(parent).unwrap()[0]
    }

    /// The first Escape leaves the box and nothing else; the next is the window's.
    fn the_box_keeps_the_first_escape(mut app: App, field: Entity, id: WindowId) {
        use bevy::input::{ButtonState, keyboard::Key, keyboard::KeyboardInput};
        use bevy::input_focus::{FocusCause, InputFocus};
        window(&mut app, id);
        let primary = app
            .world_mut()
            .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(field, FocusCause::Pressed);
        for expected in [Escape::Unused, Escape::Close(id)] {
            for state in [ButtonState::Pressed, ButtonState::Released] {
                app.world_mut().write_message(KeyboardInput {
                    key_code: KeyCode::Escape,
                    logical_key: Key::Escape,
                    state,
                    text: None,
                    repeat: false,
                    window: primary,
                });
            }
            app.update();
            assert_eq!(*app.world().resource::<Escape>(), expected);
            assert_eq!(app.world().resource::<InputFocus>().get(), None);
            app.update();
            assert_eq!(*app.world().resource::<Escape>(), Escape::Unused);
        }
    }

    #[test]
    fn escape_in_the_script_path_box_leaves_the_window_open() {
        let mut app = box_app();
        let field = crate::script_workbench::path_box(&mut app);
        the_box_keeps_the_first_escape(app, field, WindowId::Scripts);
    }

    #[test]
    fn escape_in_the_inspection_note_leaves_the_window_open() {
        let mut app = box_app();
        app.add_systems(
            Update,
            crate::dialogs::note::focus.before(crate::chat::input),
        );
        let field = built(&mut app, |parent| {
            crate::dialogs::note::field(parent, 1, "Hail");
        });
        the_box_keeps_the_first_escape(app, field, WindowId::PlayerInspection);
    }

    #[test]
    fn escape_in_a_raid_box_leaves_the_window_open() {
        use crate::raid::details::{EditAction, field, focus};
        for action in [EditAction::Motd, EditAction::Note] {
            let mut app = box_app();
            app.init_resource::<crate::raid::RaidChoice>()
                .add_systems(Update, focus.before(crate::chat::input));
            let field = built(&mut app, |parent| {
                field(parent, action, Node::default(), "Box");
            });
            the_box_keeps_the_first_escape(app, field, WindowId::Raid);
        }
    }
}

//! Editing the Keyboard page and keeping assignments per character.
use super::{Act, Chord, KeyMap, Typing, key_name, scan_key};
use crate::keys::Holder;
use crate::profile_files::{CharacterProfile, Store};
use bevy::{input::keyboard::KeyboardInput, prelude::*, window::PrimaryWindow};
use std::{collections::BTreeMap, fmt::Write as _};

/// A primary or alternate key cell in the Keyboard page.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Assignment {
    pub(crate) act: Act,
    pub(crate) slot: usize,
}

/// The cell waiting for a key, and the store for the assignments.
#[derive(Resource, Default)]
pub(crate) struct Bindings {
    pub(crate) active: Option<Assignment>,
    installed: Option<KeyMap>,
    store: Store,
    read_only: bool,
}

impl AsMut<crate::profile_files::Store> for Bindings {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.store
    }
}

#[derive(Component)]
pub(crate) struct ReloadDefaults;

pub(crate) fn reload(
    clicks: crate::clicks::Clicks<ReloadDefaults>,
    mut bindings: ResMut<Bindings>,
    mut map: ResMut<KeyMap>,
) {
    if clicks.iter().next().is_some()
        && let Some(installed) = &bindings.installed
    {
        *map = installed.clone();
        bindings.active = None;
    }
}

impl Bindings {
    pub(crate) fn with_installed(map: KeyMap) -> Self {
        Self {
            installed: Some(map),
            ..default()
        }
    }
}

// These, together with the scan table, cover the ordinary keyboard. Modifier
// keys alone do not bind; they are read as part of the next key's chord.
const EXTRA: [KeyCode; 15] = [
    KeyCode::F13,
    KeyCode::F14,
    KeyCode::F15,
    KeyCode::F16,
    KeyCode::F17,
    KeyCode::F18,
    KeyCode::F19,
    KeyCode::F20,
    KeyCode::F21,
    KeyCode::F22,
    KeyCode::F23,
    KeyCode::F24,
    KeyCode::Pause,
    KeyCode::PrintScreen,
    KeyCode::ScrollLock,
];

fn bindable() -> impl Iterator<Item = KeyCode> {
    (0..=255).filter_map(scan_key).chain(EXTRA)
}

impl Chord {
    fn read(text: &str) -> Option<Self> {
        let mut chord = Self::key(KeyCode::Space);
        let mut parts = text.split('+').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                chord.key = bindable().find(|key| key_name(*key) == part)?;
                return Some(chord);
            }
            match part {
                "Ctrl" => chord.ctrl = true,
                "Shift" => chord.shift = true,
                "Alt" => chord.alt = true,
                _ => return None,
            }
        }
        None
    }
}

impl KeyMap {
    pub(super) fn unbind(&mut self, chord: Chord) {
        for slot in self.0.values_mut().flatten() {
            if *slot == Some(chord) {
                *slot = None;
            }
        }
    }

    fn assign(&mut self, cell: Assignment, chord: Option<Chord>) {
        if let Some(chord) = chord {
            // A chord has one owner, including when it changes hands.
            self.unbind(chord);
        }
        self.0.entry(cell.act).or_default()[cell.slot] = chord;
    }

    fn text(&self) -> String {
        let mut text = String::from("# eq-client keys v2\n");
        for (act, chords) in self.assignments() {
            let [primary, alternate] =
                chords.map(|chord| chord.map_or_else(String::new, Chord::label));
            if alternate.is_empty() {
                writeln!(text, "{act:?} = {primary}").expect("write to String");
            } else {
                writeln!(text, "{act:?} = {primary}, {alternate}").expect("write to String");
            }
        }
        text
    }

    fn read(text: &str, mut defaults: Self) -> Option<Self> {
        let sparse = match text.lines().next() {
            Some("# eq-client keys v2") => true,
            Some("# eq-client keys v1") | None => false,
            Some(header) if header.starts_with("# eq-client keys v") => return None,
            Some(_) => false,
        };
        let mut overrides = BTreeMap::new();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            let act = defaults
                .0
                .keys()
                .find(|act| format!("{act:?}") == name.trim())
                .copied();
            let Some(act) = act else { continue };
            let Some(chords) = read_slots(value, sparse) else {
                continue;
            };
            if sparse {
                overrides.insert(act, chords);
            } else {
                defaults.0.insert(act, [None; 2]);
                for (slot, chord) in chords.into_iter().enumerate() {
                    defaults.assign(Assignment { act, slot }, chord);
                }
            }
        }
        // Saved choices take precedence over the installed seed. A v2 file
        // can also retain a shared chord carried over from the native map.
        for chord in overrides.values().flatten().flatten() {
            defaults.unbind(*chord);
        }
        defaults.0.extend(overrides);
        Some(defaults)
    }
}

fn read_slots(value: &str, sparse: bool) -> Option<[Option<Chord>; 2]> {
    let value = value.trim();
    if value.is_empty() {
        return Some([None; 2]);
    }
    let read = |part: &str| {
        let part = part.trim();
        if sparse && part.is_empty() {
            Some(None)
        } else {
            Chord::read(part).map(Some)
        }
    };
    if let Some((primary, alternate)) = value.split_once(',') {
        Some([read(primary)?, read(alternate)?])
    } else {
        Some([read(value)?, None])
    }
}

fn file_name(profile: Option<&CharacterProfile>) -> String {
    crate::profile_files::name("keys", "keys.txt", profile)
}

/// Loads the current character's keys, and saves edits through the shared
/// atomic settings store, including its retry behavior.
pub(crate) fn persist(
    settings: Res<crate::ViewerSettings>,
    profile: Res<crate::profile_files::Profile>,
    mut bindings: ResMut<Bindings>,
    mut map: ResMut<KeyMap>,
    real: crate::real_clock::RealClock,
) {
    let changed = map.is_changed();
    let state = bindings.bypass_change_detection();
    let now = real.now();
    state.store.retry(now);
    if state.store.loaded && state.store.profile == profile.key() {
        if changed && !state.read_only {
            state
                .store
                .save(file_name(state.store.profile.as_ref()), map.text(), now);
        }
        return;
    }
    if state.store.loaded {
        let name = file_name(state.store.profile.as_ref());
        if !state.read_only {
            state.store.save(name, map.text(), now);
        }
    } else {
        state.store.open(settings.0.settings_directory.as_ref());
    }
    state.store.profile = profile.key();
    state.active = None;
    let text = state
        .store
        .read(&file_name(state.store.profile.as_ref()))
        .or_else(|| state.store.read("keys.txt"))
        .unwrap_or_default();
    let installed = state
        .installed
        .get_or_insert_with(|| KeyMap::for_settings(&settings.0));
    let loaded = KeyMap::read(&text, installed.clone());
    state.read_only = loaded.is_none();
    *map = loaded.unwrap_or_else(|| {
        warn!(
            "Unsupported key file version; using installed bindings and leaving the file untouched"
        );
        installed.clone()
    });
    state.store.loaded_text(map.text());
}

/// Captures before chat and gameplay, so the assigned key cannot also act.
/// Escape cancels, Delete clears, and losing focus or closing Options cancels.
#[allow(clippy::too_many_arguments)]
pub(crate) fn capture(
    clicks: crate::clicks::Clicks<Assignment>,
    mut bindings: ResMut<Bindings>,
    mut map: ResMut<KeyMap>,
    mut typing: ResMut<Typing>,
    mut input: ResMut<ButtonInput<KeyCode>>,
    presses: Res<super::presses::Presses>,
    mut events: Option<ResMut<Messages<KeyboardInput>>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    shown: Res<crate::windows::Shown>,
    mut navigation: Option<ResMut<crate::navigation::NavigationKeys>>,
    mouse: Res<ButtonInput<MouseButton>>,
) {
    let clicked = clicks.iter().next().copied();
    if let Some(cell) = clicked {
        bindings.active = Some(cell);
        typing.composing = false;
        typing.set(Holder::Quantity, false);
    }
    typing.set(Holder::Rebinding, bindings.active.is_some());
    let Some(cell) = bindings.active else { return };
    if let Some(navigation) = &mut navigation {
        **navigation = default();
    }
    if let Some(events) = &mut events {
        events.clear();
    }
    let focused = windows.single().is_ok_and(|window| window.focused);
    let open = shown.displayed(crate::windows::WindowId::Options);
    if !focused
        || !open
        || input.just_pressed(KeyCode::Escape)
        || (clicked.is_none() && mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]))
    {
        bindings.active = None;
        input.reset_all();
    } else if input.just_pressed(KeyCode::Delete) {
        map.assign(cell, None);
        bindings.active = None;
        input.reset_all();
    } else if let Some(key) = bindable().find(|key| input.just_pressed(*key)) {
        let chord = presses.chord(key, &input);
        map.assign(cell, Some(chord));
        bindings.active = None;
        input.reset_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_client_core::qol::Fix;

    #[test]
    fn configurable_qol_settings_have_two_empty_cells_in_every_key_table() {
        use eq_client_assets::ui::InstalledClient;
        for client in [
            InstalledClient::Titanium,
            InstalledClient::EqMac,
            InstalledClient::Rof2,
        ] {
            let mut map = KeyMap::for_client(client);
            for fix in Fix::ALL {
                let act = Act::ToggleQol(fix);
                assert_eq!(map.0.get(&act), fix.is_setting().then_some(&[None; 2]));
                assert_eq!(act.group(), super::super::KeyGroup::Ui);
            }
            let act = Act::ToggleQol(Fix::FreeCamera);
            assert_ne!(act.command(), Act::FreeCamera.command());
            let chords = [Chord::key(KeyCode::F11), Chord::ctrl(KeyCode::KeyK)];
            for (slot, chord) in chords.into_iter().enumerate() {
                map.assign(Assignment { act, slot }, Some(chord));
            }
            let loaded = KeyMap::read(&map.text(), KeyMap::for_client(client)).unwrap();
            assert_eq!(loaded.chords(act), chords);
            assert_eq!(loaded.chords(Act::FreeCamera), []);
        }
    }

    #[test]
    fn a_bound_qol_key_toggles_on_fresh_gameplay_presses_after_capture() {
        use crate::options::{OptionsState, toggle};
        let mut app = crate::testing::app();
        app.add_systems(Update, (capture, toggle).chain());
        app.world_mut()
            .resource_mut::<crate::windows::Shown>()
            .open(crate::windows::WindowId::Options);
        let cell = Assignment {
            act: Act::ToggleQol(Fix::ShowFps),
            slot: 1,
        };
        let button = app.world_mut().spawn((Interaction::None, cell)).id();
        let on = |app: &App| {
            app.world()
                .resource::<OptionsState>()
                .options
                .qol
                .on(Fix::ShowFps)
        };
        let press = |app: &mut App| {
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.reset_all();
            input.press(KeyCode::F12);
            app.update();
        };
        crate::clicks::testing::click(&mut app, button);
        press(&mut app);
        assert_eq!(
            app.world().resource::<KeyMap>().chords(cell.act),
            [Chord::key(KeyCode::F12)]
        );
        assert!(!on(&app));
        press(&mut app);
        assert!(on(&app));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.update();
        assert!(on(&app));
        app.world_mut()
            .resource_mut::<Typing>()
            .set(Holder::Quantity, true);
        press(&mut app);
        assert!(on(&app));
        app.world_mut()
            .resource_mut::<Typing>()
            .set(Holder::Quantity, false);
        let window = {
            let world = app.world_mut();
            world
                .query_filtered::<Entity, With<PrimaryWindow>>()
                .single(world)
                .unwrap()
        };
        app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
        press(&mut app);
        assert!(on(&app));
        app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
        press(&mut app);
        assert!(!on(&app));
    }

    #[test]
    fn qol_shortcuts_respect_unavailable_and_launch_forced_settings() {
        use crate::online::{OnlineState, testing};
        use crate::options::{OptionsState, toggle};
        let mut app = crate::testing::app();
        let mut online = OnlineState::new(true);
        testing::enter_with(&mut online, 1, testing::player(7), None, Vec::new());
        app.insert_resource(online)
            .insert_resource(OptionsState::default().forcing(&[Fix::ShowFps]))
            .add_systems(Update, toggle);
        for (fix, key) in [(Fix::AutoLoot, KeyCode::F11), (Fix::ShowFps, KeyCode::F12)] {
            let before = app.world().resource::<OptionsState>().options.qol.on(fix);
            app.world_mut().resource_mut::<KeyMap>().assign(
                Assignment {
                    act: Act::ToggleQol(fix),
                    slot: 0,
                },
                Some(Chord::key(key)),
            );
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            assert_eq!(
                app.world().resource::<OptionsState>().options.qol.on(fix),
                before
            );
        }
    }

    #[test]
    fn fullscreen_has_an_editable_saved_desktop_binding() {
        for client in [
            eq_client_assets::ui::InstalledClient::Titanium,
            eq_client_assets::ui::InstalledClient::EqMac,
            eq_client_assets::ui::InstalledClient::Rof2,
        ] {
            let mut map = KeyMap::for_client(client);
            assert_eq!(map.label(Act::Fullscreen), "Alt+Enter");
            map.assign(
                Assignment {
                    act: Act::Fullscreen,
                    slot: 0,
                },
                Some(Chord::key(KeyCode::F11)),
            );
            let read = KeyMap::read(&map.text(), KeyMap::for_client(client)).unwrap();
            assert_eq!(read.label(Act::Fullscreen), "F11");
        }
    }

    #[test]
    fn aa_command_default_remap_and_explicit_clear_round_trip() {
        let client = eq_client_assets::ui::InstalledClient::Titanium;
        let act = Act::Toggle(crate::windows::WindowId::AlternateAdvancement);
        let mut map = KeyMap::for_client(client);
        assert_eq!(map.chords(act), [Chord::key(KeyCode::KeyV)]);
        let cell = Assignment { act, slot: 0 };
        map.assign(cell, Some(Chord::key(KeyCode::F6)));
        let mut read = KeyMap::read(&map.text(), KeyMap::for_client(client)).unwrap();
        assert_eq!(read.chords(act), [Chord::key(KeyCode::F6)]);
        assert!(!read.chords(act).contains(&Chord::key(KeyCode::KeyV)));
        read.assign(cell, None);
        let cleared = KeyMap::read(&read.text(), KeyMap::for_client(client)).unwrap();
        assert_eq!(cleared.chords(act), [] as [Chord; 0]);
    }

    fn cell() -> Assignment {
        Assignment {
            act: Act::FreeCamera,
            slot: 0,
        }
    }

    #[test]
    fn edited_keys_round_trip_and_move_conflicting_chords() {
        let mut map = KeyMap::default();
        map.assign(cell(), Some(Chord::key(KeyCode::KeyC)));
        assert_eq!(map.chords(Act::Consider), []);
        map.assign(
            Assignment { slot: 1, ..cell() },
            Some(Chord::ctrl_shift(KeyCode::F11)),
        );
        let text = map.text();
        let loaded = KeyMap::read(&text, KeyMap::default()).unwrap();
        assert_eq!(loaded.text(), text);
        assert_eq!(
            loaded.chords(Act::FreeCamera),
            [Chord::key(KeyCode::KeyC), Chord::ctrl_shift(KeyCode::F11)]
        );
        assert_eq!(loaded.chords(Act::Consider), []);
        let loaded = KeyMap::read(
            "FreeCamera = UnknownKey\nCameraUp = Ctrl+PageUp\nFutureAction = F2",
            loaded,
        )
        .unwrap();
        assert_eq!(loaded.label(Act::FreeCamera), "C");
        assert_eq!(loaded.label(Act::CameraUp), "Ctrl+PageUp");
    }

    #[test]
    fn saved_mac_bindings_override_new_starting_keys_including_cleared_actions() {
        let saved = "Attack = G, Alt+Q\nConsider = K\nDuck = C\nTurnLeft = Q\nStand = \n";
        let defaults = || KeyMap::for_client(eq_client_assets::ui::InstalledClient::EqMac);
        let loaded = KeyMap::read(saved, defaults()).unwrap();
        assert_eq!(
            loaded.chords(Act::Attack),
            [Chord::key(KeyCode::KeyG), Chord::alt(KeyCode::KeyQ)]
        );
        assert_eq!(loaded.chords(Act::Consider), [Chord::key(KeyCode::KeyK)]);
        assert_eq!(loaded.chords(Act::Duck), [Chord::key(KeyCode::KeyC)]);
        assert_eq!(loaded.chords(Act::TurnLeft), [Chord::key(KeyCode::KeyQ)]);
        assert_eq!(loaded.chords(Act::Stand), []);
        let text = loaded.text();
        assert_eq!(KeyMap::read(&text, defaults()).unwrap().text(), text);
    }

    #[test]
    fn saved_custom_keys_and_explicit_native_clears_win_for_each_generation() {
        use eq_client_assets::ui::InstalledClient;
        for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
            let loaded = KeyMap::read(
                "Attack = \nDuck = Z\nTrade = U\nUse = \nSitStand = \n",
                KeyMap::for_client(client),
            )
            .unwrap();
            assert_eq!(loaded.chords(Act::Attack), []);
            assert_eq!(loaded.chords(Act::Use), []);
            assert_eq!(loaded.chords(Act::SitStand), []);
            assert_eq!(loaded.chords(Act::Duck), [Chord::key(KeyCode::KeyZ)]);
            assert_eq!(loaded.chords(Act::Trade), [Chord::key(KeyCode::KeyU)]);
            assert_eq!(
                KeyMap::read(&loaded.text(), KeyMap::for_client(client))
                    .unwrap()
                    .text(),
                loaded.text()
            );
        }
    }

    #[test]
    fn sparse_installed_slots_and_duplicates_survive_save_and_yield_to_profile_edits() {
        let mut installed = KeyMap::default();
        let chord = Some(Chord::key(KeyCode::KeyW));
        installed.0.insert(Act::Forward, [None, chord]);
        installed.0.insert(Act::TurnLeft, [chord, None]);
        let text = installed.text();
        assert!(text.contains("Forward = , W"));
        let restored = KeyMap::read(&text, KeyMap::default()).unwrap();
        assert_eq!(restored.0, installed.0);

        let profile =
            KeyMap::read("# eq-client keys v1\nForward =\nTurnLeft = A\n", installed).unwrap();
        assert_eq!(profile.chords(Act::Forward), [] as [Chord; 0]);
        assert_eq!(profile.chords(Act::TurnLeft), [Chord::key(KeyCode::KeyA)]);
        let mut changed = restored;
        changed.assign(cell(), chord);
        assert_eq!(changed.0[&Act::Forward], [None, None]);
        assert_eq!(changed.0[&Act::TurnLeft], [None, None]);
    }

    #[test]
    fn an_unknown_key_file_version_remains_untouched_after_an_edit() {
        let directory =
            std::env::temp_dir().join(format!("eq-client-unknown-key-file-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let file = directory.join("keys.txt");
        let future = "# eq-client keys v99\nFreeCamera = C\n";
        std::fs::write(&file, future).unwrap();
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .settings_directory = Some(directory.clone());
        app.add_systems(Update, persist);
        app.update();
        assert_eq!(app.world().resource::<KeyMap>().label(Act::FreeCamera), "");
        app.world_mut()
            .resource_mut::<KeyMap>()
            .assign(cell(), Some(Chord::key(KeyCode::F9)));
        app.update();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), future);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn a_clicked_assignment_captures_a_chord_without_gameplay_then_can_cancel_or_clear() {
        let mut app = crate::testing::app();
        app.add_systems(Update, capture);
        app.world_mut()
            .resource_mut::<crate::windows::Shown>()
            .open(crate::windows::WindowId::Options);
        let button = app.world_mut().spawn((Interaction::None, cell())).id();
        crate::clicks::testing::click(&mut app, button);
        assert_eq!(app.world().resource::<Bindings>().active, Some(cell()));
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ControlLeft);
        }
        app.update();
        assert_eq!(app.world().resource::<Bindings>().active, Some(cell()));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyK);
        app.update();
        assert_eq!(
            app.world().resource::<KeyMap>().label(Act::FreeCamera),
            "Ctrl+K"
        );
        assert!(app.world().resource::<Typing>().has(Holder::Rebinding));
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyK)
        );
        app.update();
        assert!(!app.world().resource::<Typing>().has(Holder::Rebinding));
        crate::clicks::testing::click(&mut app, button);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert_eq!(
            app.world().resource::<KeyMap>().label(Act::FreeCamera),
            "Ctrl+K"
        );
        assert!(app.world().resource::<Bindings>().active.is_none());
        crate::clicks::testing::click(&mut app, button);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Delete);
        app.update();
        assert_eq!(app.world().resource::<KeyMap>().chords(Act::FreeCamera), []);
    }

    #[test]
    fn a_complete_native_chord_is_assigned_with_its_original_modifiers() {
        let mut app = crate::testing::app();
        app.add_message::<KeyboardInput>()
            .add_systems(Update, (super::super::presses::capture, capture).chain());
        app.world_mut()
            .resource_mut::<crate::windows::Shown>()
            .open(crate::windows::WindowId::Options);
        app.world_mut().resource_mut::<Bindings>().active = Some(cell());
        app.world_mut()
            .write_message_batch(super::super::presses::tests::chord_events(
                KeyCode::KeyK,
                "k",
            ));
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyK);
            keys.release(KeyCode::KeyK);
        }
        app.update();
        assert_eq!(
            app.world().resource::<KeyMap>().label(Act::FreeCamera),
            "Ctrl+K"
        );
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::KeyK)
        );
        assert!(app.world().resource::<Typing>().has(Holder::Rebinding));
    }

    #[test]
    fn bindings_are_saved_for_each_character_and_loaded_on_restart() {
        let directory =
            std::env::temp_dir().join(format!("eq-client-camera-keys-{}", std::process::id()));
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .settings_directory = Some(directory.clone());
        app.add_systems(Update, (crate::profile_files::follow, persist).chain());
        let enter = |app: &mut App, name: &str| {
            let mut online = crate::online::OnlineState::new(true);
            crate::online::testing::news(
                &mut online,
                [eq_client_core::WorldEvent::WorldName {
                    short_name: "ExampleWorld".into(),
                }],
            );
            let mut player = crate::online::testing::player(7);
            player.name = name.into();
            crate::online::testing::admit(&mut online, 1, player);
            app.insert_resource(online);
            app.update();
        };
        enter(&mut app, "Example");
        app.world_mut()
            .resource_mut::<KeyMap>()
            .assign(cell(), Some(Chord::alt(KeyCode::F8)));
        app.update();
        assert!(
            std::fs::read_to_string(directory.join("keys-ExampleWorld-Example.txt"))
                .unwrap()
                .contains("FreeCamera = Alt+F8")
        );
        enter(&mut app, "Another");
        assert_eq!(app.world().resource::<KeyMap>().label(Act::FreeCamera), "");
        app.insert_resource(Bindings::default());
        enter(&mut app, "Example");
        assert_eq!(
            app.world().resource::<KeyMap>().label(Act::FreeCamera),
            "Alt+F8"
        );
        std::fs::remove_file(directory.join("keys-ExampleWorld-Example.txt")).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}

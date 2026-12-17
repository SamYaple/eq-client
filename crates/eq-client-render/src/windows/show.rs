//! Which windows the player left showing, kept between runs. The official
//! client keeps a "Show" with each window's settings for the character: its
//! window loader reads it (eqgame.exe 0x5a2660), its saver writes what is on
//! screen (0x5a1cd0), and at UI load every window saved as showing is shown
//! again (0x43ba81). A window with nothing saved starts as its constructor
//! says. So each character on each world has their own file here; a
//! character with none starts as the official client last left their
//! windows, or else from the client's defaults.
//!
//! The official client saves on the player's own show and close: the
//! window's key, its selector button, its close box, Escape, and the pet
//! window's opening and closing with a pet. A window it closes itself, as
//! all are on zoning, keeps what was saved and shows again at the next UI
//! load. Here those windows stay through zoning, so every change is the
//! player's and is saved.
use super::{Shown, WindowId};
use crate::profile_files::{CharacterProfile, Store as Files};
use bevy::prelude::*;
use std::{collections::BTreeMap, fmt::Write as _, time::Instant};

const HEADER: &str = "# eq-client shown windows v1";
/// The file prefix the choices are saved under.
const FILE: &str = "shown";

/// The windows whose showing is kept, in the registry's order.
fn kept() -> impl Iterator<Item = WindowId> {
    WindowId::ALL
        .into_iter()
        .filter(|id| id.describe().keeps_show)
}

#[derive(Resource, Default)]
pub(crate) struct ShownFiles(Files);

impl AsMut<crate::profile_files::Store> for ShownFiles {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.0
    }
}

/// Loads the windows the character playing left showing, and saves each
/// change of theirs. Nothing is read or written before a character plays,
/// and a character's file is first written when they change a window.
pub(super) fn persist(
    settings: Res<crate::ViewerSettings>,
    profile: Res<crate::profile_files::Profile>,
    mut shown: ResMut<Shown>,
    mut files: ResMut<ShownFiles>,
    real: crate::real_clock::RealClock,
) {
    let store = &mut files.0;
    let now = real.now();
    store.retry(now);
    if store.loaded && store.profile.as_ref() == profile.key_ref() {
        if shown.is_changed() {
            save(store, &shown, now);
        }
        return;
    }
    if store.loaded {
        save(store, &shown, now);
    } else {
        store.open(settings.0.settings_directory.as_ref());
    }
    store.profile = profile.key();
    let Some(playing) = &store.profile else {
        store.loaded_text(String::new());
        return;
    };
    let saved = match store.read_result(&name(playing)) {
        Ok(text) => text,
        Err(error) => {
            warn!("Could not read the character's shown windows: {error}");
            None
        }
    };
    let saved = saved.as_deref().map_or_else(
        || {
            settings
                .0
                .official_settings()
                .map(|official| {
                    installed(&official.window_shows(&playing.character, &playing.world))
                })
                .unwrap_or_default()
        },
        decode,
    );
    // The last character's choices are not this one's: a window with
    // nothing saved starts as the client opens it.
    let defaults = Shown::default();
    for id in kept() {
        let showing = saved
            .get(&id)
            .copied()
            .unwrap_or_else(|| defaults.chosen(id));
        if shown.chosen(id) != showing {
            shown.choose(id, showing);
        }
    }
    store.loaded_text(encode(&shown));
}

/// Writes the choices to the profile's file when they changed.
fn save(store: &mut Files, shown: &Shown, now: Instant) {
    let Some(profile) = &store.profile else {
        return;
    };
    store.save(name(profile), encode(shown), now);
}

fn name(profile: &CharacterProfile) -> String {
    crate::profile_files::exact_name(FILE, profile)
}

/// One line per kept window: `shown` or `hidden`, a tab and the window's key.
fn encode(shown: &Shown) -> String {
    let mut text = format!("{HEADER}\n");
    for id in kept() {
        let state = if shown.chosen(id) { "shown" } else { "hidden" };
        let _ = writeln!(text, "{state}\t{}", id.key());
    }
    text
}

/// Reads [`encode`]'s lines, skipping any it cannot understand and any
/// window whose showing is not kept.
fn decode(text: &str) -> BTreeMap<WindowId, bool> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let (state, key) = line.split_once('\t')?;
            let showing = match state {
                "shown" => true,
                "hidden" => false,
                _ => return None,
            };
            let id = WindowId::saved_under(key).filter(|id| id.describe().keeps_show)?;
            Some((id, showing))
        })
        .collect()
}

/// The kept windows the official client saved a `Show` for, by the name of
/// each window's section in the character's UI file.
fn installed(shows: &[(String, bool)]) -> BTreeMap<WindowId, bool> {
    kept()
        .filter_map(|id| {
            let section = id.section()?;
            let (_, showing) = shows
                .iter()
                .find(|(window, _)| window.eq_ignore_ascii_case(&section))?;
            Some((id, *showing))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::{OnlineState, testing};

    /// A settings directory of the test's own, removed when it ends.
    struct Directory(std::path::PathBuf);

    impl Directory {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "eq-shown-windows-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn files(&self) -> usize {
            std::fs::read_dir(&self.0).unwrap().count()
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A client run that keeps its settings in the directory, with no
    /// character yet.
    fn app(directory: &Directory) -> App {
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .settings_directory = Some(directory.0.clone());
        app.init_resource::<ShownFiles>()
            .add_systems(Update, (crate::profile_files::follow, persist).chain());
        app
    }

    fn play(app: &mut App, session: u64, name: &str) {
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.name = name.into();
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::WorldName {
                short_name: "ExampleWorld".into(),
            }],
        );
        testing::admit(&mut online, session, player);
        app.insert_resource(online);
        app.update();
    }

    fn choose(app: &mut App, id: WindowId, showing: bool) {
        app.world_mut().resource_mut::<Shown>().choose(id, showing);
        app.update();
    }

    fn chosen(app: &App, id: WindowId) -> bool {
        app.world().resource::<Shown>().chosen(id)
    }

    #[test]
    fn the_kept_windows_are_the_ones_read_from_the_program() {
        assert_eq!(
            kept().collect::<Vec<_>>(),
            [
                WindowId::Target,
                WindowId::Player,
                WindowId::Spells,
                WindowId::Actions,
                WindowId::Effects,
                WindowId::ShortEffects,
                WindowId::ActionsWindow,
                WindowId::PetInfo,
                WindowId::Group,
                WindowId::Raid,
                WindowId::CombatAbilities,
                WindowId::Map,
                // Kept, as the map's (mask 0xfffffdff, read eq-3cc).
                WindowId::MapToolbar,
                // Kept, mask 0xfffffdff (read eq-fdr).
                WindowId::Story,
                // Kept, mask 0xfffffdff (read eq-1dl).
                WindowId::Help,
                // Kept, mask 0xfffffdff (read eq-0c4).
                WindowId::MusicPlayer,
                // Kept as the other toggled HUD windows are; the compass
                // constructor's mask at eqgame.exe 0x5a3670 is not read yet.
                WindowId::Compass,
            ]
        );
    }

    #[test]
    fn a_character_with_nothing_saved_starts_from_the_defaults() {
        let directory = Directory::new();
        let mut app = app(&directory);
        play(&mut app, 1, "First");
        // The pet, raid, map, map toolbar, story, help, music player and combat abilities windows start
        // hidden, as
        // the official client builds them; the rest start shown.
        let hidden = [
            WindowId::PetInfo,
            WindowId::Raid,
            WindowId::CombatAbilities,
            WindowId::Map,
            WindowId::MapToolbar,
            WindowId::Story,
            WindowId::Help,
            WindowId::MusicPlayer,
        ];
        for id in kept() {
            assert_eq!(chosen(&app, id), !hidden.contains(&id), "{id:?}");
        }
        // Nothing is written until the player changes a window.
        assert_eq!(directory.files(), 0);
    }

    #[test]
    fn each_character_finds_their_windows_as_they_left_them() {
        let directory = Directory::new();
        {
            let mut app = app(&directory);
            play(&mut app, 1, "First");
            choose(&mut app, WindowId::Group, false);
            choose(&mut app, WindowId::Player, false);
            choose(&mut app, WindowId::PetInfo, true);
            // Another character starts from the defaults, not from these.
            play(&mut app, 2, "Second");
            assert!(chosen(&app, WindowId::Group));
            assert!(chosen(&app, WindowId::Player));
            assert!(!chosen(&app, WindowId::PetInfo));
            choose(&mut app, WindowId::Target, false);
            // The first finds their own again in the same run.
            play(&mut app, 3, "First");
            assert!(!chosen(&app, WindowId::Group));
            assert!(chosen(&app, WindowId::Target));
        }
        // And in the next run.
        assert_eq!(directory.files(), 2);
        let mut app = app(&directory);
        play(&mut app, 1, "First");
        assert!(!chosen(&app, WindowId::Group));
        assert!(!chosen(&app, WindowId::Player));
        assert!(chosen(&app, WindowId::PetInfo));
        assert!(chosen(&app, WindowId::Target));
        play(&mut app, 2, "Second");
        assert!(chosen(&app, WindowId::Group));
        assert!(!chosen(&app, WindowId::Target));
    }

    #[test]
    fn the_official_clients_show_seeds_the_kept_windows_it_names() {
        let saved = installed(&[
            ("GroupWindow".into(), false),
            ("petinfowindow".into(), true),
            ("InventoryWindow".into(), false),
            ("NoSuchWindow".into(), true),
            ("RaidWindow".into(), true),
            ("MapViewWnd".into(), true),
            ("CombatAbilityWnd".into(), true),
            ("ActionsWindow".into(), false),
        ]);
        assert_eq!(
            saved,
            BTreeMap::from([
                (WindowId::ActionsWindow, false),
                (WindowId::PetInfo, true),
                (WindowId::Group, false),
                (WindowId::Raid, true),
                (WindowId::CombatAbilities, true),
                (WindowId::Map, true),
            ])
        );
    }

    #[test]
    fn lines_it_cannot_understand_and_windows_not_kept_are_skipped() {
        let saved = decode(&format!(
            "{HEADER}\nhidden\t{}\nshown\t{}\nopen\t{}\nhidden\tno-such-window\nnonsense\n",
            WindowId::Group.key(),
            WindowId::Inventory.key(),
            WindowId::Target.key(),
        ));
        assert_eq!(saved, BTreeMap::from([(WindowId::Group, false)]));
    }

    #[test]
    fn what_is_written_reads_back() {
        let mut shown = Shown::default();
        shown.choose(WindowId::Effects, false);
        shown.choose(WindowId::Spells, false);
        let saved = decode(&encode(&shown));
        assert_eq!(saved.len(), kept().count());
        for id in kept() {
            assert_eq!(saved[&id], shown.chosen(id), "{id:?}");
        }
    }
}

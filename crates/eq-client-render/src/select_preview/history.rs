//! Private last-known positions and looks for selection scenes, never gameplay
//! placement.
use crate::{
    ViewerSettings, character_select::Selection, login::FrontEnd, online::OnlineState,
    profile_files,
};
use bevy::prelude::*;
use eq_client_core::{PlayerState, WorldPosition, outfit::Appearance};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    time::{Duration, Instant},
};

const FILE_BYTES: usize = 4096;
const SAVE_INTERVAL: Duration = Duration::from_secs(1);
// Well beyond supported zone bounds; also excludes finite corrupt values that
// would overflow scene/camera calculations. Zero is a legitimate world point.
const COORDINATE_LIMIT: f32 = 1_000_000.0;

/// The folder of every record, in the settings directory.
const FOLDER: &str = "select-locations-v1";
/// Names the records of the characters last played, one for each login profile
/// and world, the latest first.
const LAST_PLAYED: &str = "last-played.txt";

/// The login profile, the world and the character, by their exact names.
type Key = (String, String, String);

/// A look as its record holds it: race and gender; materials; tints; then the
/// face, hair style and color, beard and its color.
type LookRecord = ([u32; 2], [u32; 9], [Option<[u8; 3]>; 9], [u8; 5]);

/// How a character looked: what it takes to draw it without its server, in
/// the numbers of its spawn record. A temporary form, such as an illusion, is
/// not its look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SavedLook {
    race: u32,
    gender: u32,
    /// Per texture slot: an armor material, or a held item's model number.
    materials: [u32; 9],
    tints: [Option<[u8; 3]>; 9],
    face: u8,
    hair_style: u8,
    hair_color: u8,
    beard: u8,
    beard_color: u8,
}

impl SavedLook {
    const fn of(player: &PlayerState) -> Self {
        let Appearance {
            materials,
            tints,
            face,
            hair_style,
            hair_color,
            beard,
            beard_color,
            ..
        } = player.appearance;
        Self {
            race: player.race,
            gender: player.gender,
            materials,
            tints,
            face,
            hair_style,
            hair_color,
            beard,
            beard_color,
        }
    }

    const fn record(&self) -> LookRecord {
        let features = [
            self.face,
            self.hair_style,
            self.hair_color,
            self.beard,
            self.beard_color,
        ];
        (
            [self.race, self.gender],
            self.materials,
            self.tints,
            features,
        )
    }

    const fn read(([race, gender], materials, tints, features): LookRecord) -> Self {
        let [face, hair_style, hair_color, beard, beard_color] = features;
        Self {
            race,
            gender,
            materials,
            tints,
            face,
            hair_style,
            hair_color,
            beard,
            beard_color,
        }
    }

    /// What dresses a character in it.
    fn worn(self) -> super::Look {
        super::Look {
            race: self.race,
            appearance: Appearance {
                materials: self.materials,
                tints: self.tints,
                face: self.face,
                hair_style: self.hair_style,
                hair_color: self.hair_color,
                beard: self.beard,
                beard_color: self.beard_color,
                ..Appearance::default()
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Location {
    zone: String,
    /// EQ coordinates at the feet, independent of the actor's current size.
    position: WorldPosition,
    /// None in a record from before looks were saved.
    look: Option<SavedLook>,
}

struct Known {
    store: profile_files::Store,
    file: String,
    location: Option<Location>,
    dirty: bool,
    saved: Option<Instant>,
}

impl Known {
    fn flush(&mut self, now: Instant) {
        if self.dirty
            && let Some(location) = &self.location
        {
            self.store.save(self.file.clone(), encode(location), now);
            self.saved = Some(now);
            self.dirty = false;
        }
        self.store.retry(now);
    }
}

/// The character last played, where it was last seen and how it looked.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LastPlayed {
    /// Its world and name.
    pub profile: profile_files::CharacterProfile,
    /// The zone's short name.
    pub zone: String,
    /// Its feet, in the server's coordinates.
    pub position: WorldPosition,
    pub gender: u32,
    pub look: super::Look,
}

/// Exact profile records remain separate, including pending atomic writes.
#[derive(Resource, Default)]
pub(crate) struct History {
    known: BTreeMap<Key, Known>,
    active: Option<Key>,
    /// Holds [`LAST_PLAYED`].
    last_played: profile_files::Store,
}

/// The file naming the characters last played. [`History::stores`] has the
/// characters' own.
impl AsMut<profile_files::Store> for History {
    fn as_mut(&mut self) -> &mut profile_files::Store {
        &mut self.last_played
    }
}

impl History {
    #[cfg(test)]
    pub(crate) fn open_empty_profile(&mut self, profile: &profile_files::CharacterProfile) {
        assert!(self.position(None, "account", profile, "zone").is_none());
    }

    /// Includes the stores for previously selected characters.
    pub(crate) fn stores(&mut self) -> impl Iterator<Item = &mut profile_files::Store> {
        self.known.values_mut().map(|entry| &mut entry.store)
    }

    fn known(&mut self, root: Option<&std::path::PathBuf>, key: &Key) -> &mut Known {
        self.known.entry(key.clone()).or_insert_with(|| {
            let profile = profile_files::CharacterProfile {
                world: key.1.clone(),
                character: key.2.clone(),
            };
            let file = profile_files::exact_name("last-location", &profile);
            let directory = root.map(|root| {
                let mut directory = root.join(FOLDER);
                // Exact bytes, split into ordinary path components. No sanitizer
                // collisions, process-dependent hashes, or account-wide fallback.
                let mut hex = String::new();
                for byte in key.0.bytes() {
                    let _ = write!(hex, "{byte:02x}");
                }
                for part in hex.as_bytes().chunks(96) {
                    directory.push(std::str::from_utf8(part).expect("hex is ASCII"));
                }
                directory
            });
            let mut store = profile_files::Store::default();
            store.open(directory.as_ref());
            store.protect_existing_size(FILE_BYTES);
            let read = store.load_bounded(&file, FILE_BYTES);
            let location = read.ok().flatten().and_then(|text| decode(&text));
            store.loaded_text(location.as_ref().map_or_else(String::new, encode));
            Known {
                store,
                file,
                location,
                dirty: false,
                saved: None,
            }
        })
    }

    /// Last-known feet; no other login profile, server, character or zone is used.
    pub(super) fn position(
        &mut self,
        root: Option<&std::path::PathBuf>,
        scope: &str,
        profile: &profile_files::CharacterProfile,
        zone: &str,
    ) -> Option<WorldPosition> {
        if scope.is_empty() {
            return None;
        }
        let key = (
            scope.to_owned(),
            profile.world.clone(),
            profile.character.clone(),
        );
        self.known(root, &key)
            .location
            .as_ref()
            .filter(|location| location.zone == zone)
            .map(|location| location.position)
    }

    fn observe(
        &mut self,
        root: Option<&std::path::PathBuf>,
        next: Option<(Key, Location)>,
        now: Instant,
    ) {
        let key = next.as_ref().map(|(key, _)| key);
        if self.active.as_ref() != key {
            if let Some(previous) = self.active.take().and_then(|key| self.known.get_mut(&key)) {
                previous.flush(now);
            }
            self.active = key.cloned();
            if let Some(key) = key {
                self.played(root, key, now);
            }
        }
        if let Some((key, location)) = next {
            let known = self.known(root, &key);
            if known.location.as_ref() != Some(&location) {
                known.location = Some(location);
                known.dirty = true;
            }
            if known
                .saved
                .is_none_or(|at| now.saturating_duration_since(at) >= SAVE_INTERVAL)
            {
                known.flush(now);
            }
        }
        for store in self.stores() {
            store.retry(now);
        }
        self.last_played.retry(now);
    }

    /// Notes whose record is the last one played, on its login profile and
    /// world and of them all. The oldest go when the file is full.
    fn played(&mut self, root: Option<&std::path::PathBuf>, key: &Key, now: Instant) {
        let mut keys = self.latest(root);
        keys.retain(|(scope, world, _)| (scope, world) != (&key.0, &key.1));
        keys.insert(0, key.clone());
        let mut text = encode_latest(&keys);
        while text.len() > FILE_BYTES && keys.len() > 1 {
            keys.pop();
            text = encode_latest(&keys);
        }
        self.last_played_store(root)
            .save(LAST_PLAYED.to_owned(), text, now);
    }

    fn last_played_store(
        &mut self,
        root: Option<&std::path::PathBuf>,
    ) -> &mut profile_files::Store {
        let store = &mut self.last_played;
        if !store.loaded {
            store.open(root.map(|root| root.join(FOLDER)).as_ref());
            store.protect_existing_size(FILE_BYTES);
        }
        store
    }

    /// The character last played on each login profile and world, the latest
    /// first; none where the file is missing or unreadable.
    fn latest(&mut self, root: Option<&std::path::PathBuf>) -> Vec<Key> {
        self.last_played_store(root)
            .load_bounded(LAST_PLAYED, FILE_BYTES)
            .ok()
            .flatten()
            .map_or_else(Vec::new, |text| decode_latest(&text))
    }

    /// The name of the character last played on this login profile and world.
    fn last_played_on(
        &mut self,
        root: Option<&std::path::PathBuf>,
        scope: &str,
        world: &str,
    ) -> Option<String> {
        self.latest(root)
            .into_iter()
            .find(|key| key.0 == scope && key.1 == world)
            .map(|(_, _, character)| character)
    }

    /// Settles a waiting list, once its world is named.
    fn start_list(
        &mut self,
        root: Option<&std::path::PathBuf>,
        front: &FrontEnd,
        online: &mut OnlineState,
    ) {
        let (Some(scope), Some(world)) = (front.location_scope(), online.world().world_name())
        else {
            return;
        };
        let name = self.last_played_on(root, scope, world);
        if let Some(selection) = online.selection.as_mut() {
            selection.start_on(name.as_deref());
        }
    }

    /// The character last played on any login profile. None before one has
    /// played, or where its record or its look is missing or unreadable.
    pub(crate) fn last_played(&mut self, root: Option<&std::path::PathBuf>) -> Option<LastPlayed> {
        let key = self.latest(root).into_iter().next()?;
        let Location {
            zone,
            position,
            look: Some(look),
        } = self.known(root, &key).location.clone()?
        else {
            return None;
        };
        let (_, world, character) = key;
        Some(LastPlayed {
            profile: profile_files::CharacterProfile { world, character },
            zone,
            position,
            gender: look.gender,
            look: look.worn(),
        })
    }
}

/// Version 1 named one character, version 2 names one for each login profile
/// and world.
fn encode_latest(keys: &[Key]) -> String {
    serde_json::to_string(&(2, keys)).expect("names are JSON")
}

fn decode_latest(text: &str) -> Vec<Key> {
    if let Ok((2, keys)) = serde_json::from_str::<(u8, Vec<Key>)>(text) {
        return keys;
    }
    match serde_json::from_str::<(u8, Key)>(text) {
        Ok((1, key)) => vec![key],
        _ => Vec::new(),
    }
}

fn valid(location: &Location) -> bool {
    eq_client_core::zones::long_name(&location.zone).is_some()
        && [
            location.position.x,
            location.position.y,
            location.position.z,
        ]
        .into_iter()
        .all(|value| value.is_finite() && value.abs() <= COORDINATE_LIMIT)
        && location.position.heading.is_finite()
        && (0.0..512.0).contains(&location.position.heading)
}

/// Version 1 has no look, version 2 ends with one.
fn encode(location: &Location) -> String {
    let p = location.position;
    let place = [p.x, p.y, p.z, p.heading];
    match &location.look {
        None => serde_json::to_string(&(1, &location.zone, place)),
        Some(look) => serde_json::to_string(&(2, &location.zone, place, look.record())),
    }
    .expect("a valid location is JSON")
}

fn decode(text: &str) -> Option<Location> {
    type Place = [f32; 4];
    let (zone, place, look) = match serde_json::from_str::<(u8, String, Place)>(text) {
        Ok((1, zone, place)) => (zone, place, None),
        Ok(_) => return None,
        Err(_) => match serde_json::from_str::<(u8, String, Place, LookRecord)>(text) {
            Ok((2, zone, place, look)) => (zone, place, Some(SavedLook::read(look))),
            _ => return None,
        },
    };
    let [x, y, z, heading] = place;
    let location = Location {
        zone,
        position: WorldPosition { x, y, z, heading },
        look,
    };
    valid(&location).then_some(location)
}

/// Read the current admission's actual session position, never the scene's
/// default origin, a selection model, or a delayed interpolation from another
/// admission. Project feet by the admitted body's own size rule. Accepted local
/// movement is last-known client state, not a server ACK.
fn current(
    online: &OnlineState,
    front: &FrontEnd,
    scene: Option<&crate::SceneInfo>,
) -> Option<(Key, Location)> {
    let world = online.world();
    if !online.enabled
        || !world.in_world()
        || online.scene_loading()
        || front.screen(online) != crate::login::Screen::World
        || scene.is_none_or(|scene| scene.zone_name != world.zone())
        || online.server_placement().is_none()
    {
        return None;
    }
    let profile = profile_files::playing(world)?;
    let key = (
        front
            .location_scope()
            .filter(|scope| !scope.is_empty())?
            .to_owned(),
        profile.world,
        profile.character,
    );
    let player = world.player()?;
    let mut position = player.position;
    position.z -= eq_client_core::z_offset(player.race, player.size);
    let location = Location {
        zone: world.zone().to_owned(),
        position,
        look: Some(SavedLook::of(player)),
    };
    valid(&location).then_some((key, location))
}

/// Coalesce moving samples, flush the last observation on camp, zoning or a
/// profile change, and retry failed saves through the ordinary settings store.
pub(crate) fn remember(
    settings: Res<ViewerSettings>,
    online: Res<OnlineState>,
    front: Res<FrontEnd>,
    scene: Option<Res<crate::SceneInfo>>,
    mut history: ResMut<History>,
    real: crate::real_clock::RealClock,
) {
    history.observe(
        settings.0.settings_directory.as_ref(),
        current(&online, &front, scene.as_deref()),
        real.now(),
    );
}

/// Highlights the character last played on this login profile and world when
/// the world's list arrives, before the preview loads anyone's zone. The
/// list can arrive before the world's name, and then waits for it.
///
/// The official client highlights a saved place in the list, one for all
/// servers and accounts, or the first where that slot is empty (from the
/// program, 0x4520e5 and 0x4f1a03). It saves the place on Enter World
/// (0x4aa52b). A character's name for each login profile and world is this
/// client's (labelled departure `last-character-by-world`).
pub(crate) fn start_on_last_played(
    settings: Res<ViewerSettings>,
    front: Res<FrontEnd>,
    mut online: ResMut<OnlineState>,
    mut history: ResMut<History>,
) {
    // Touch the shared state only for a list that waits.
    if online.selection.as_ref().is_some_and(Selection::unsettled) {
        let root = settings.0.settings_directory.as_ref();
        history.start_list(root, &front, &mut online);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::testing;
    use eq_client_core::{movement::MotionAnswer, stamp::Admitted};

    fn profile(world: &str, character: &str) -> profile_files::CharacterProfile {
        profile_files::CharacterProfile {
            world: world.into(),
            character: character.into(),
        }
    }

    fn point(zone: &str, x: f32) -> Location {
        Location {
            zone: zone.into(),
            position: WorldPosition {
                x,
                y: 12.0,
                z: 6.0,
                heading: 128.0,
            },
            look: None,
        }
    }

    fn dressed() -> SavedLook {
        SavedLook {
            race: 4,
            gender: 1,
            materials: [1, 2, 0, 3, 0, 2, 1, 10, 200],
            tints: [
                None,
                Some([10, 20, 30]),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            ],
            face: 3,
            beard_color: 5,
            ..SavedLook::default()
        }
    }

    fn key(scope: &str, world: &str, character: &str) -> Key {
        (scope.into(), world.into(), character.into())
    }

    fn listed(slot: u8, name: &str) -> eq_client_core::CharacterChoice {
        eq_client_core::CharacterChoice {
            slot,
            name: name.into(),
            level: None,
            zone_id: None,
            look: None,
        }
    }

    fn folder() -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "select-history-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn exact_profile_and_zone_reuse_survives_restart_without_shared_fallback() {
        let root = folder();
        let now = Instant::now();
        let location = point("qeynos", 80.0);
        let mut history = History::default();
        history.observe(
            Some(&root),
            Some((key("endpoint/account", "World", "One"), location.clone())),
            now,
        );
        drop(history);
        let mut restarted = History::default();
        assert_eq!(
            restarted.position(
                Some(&root),
                "endpoint/account",
                &profile("World", "One"),
                "qeynos"
            ),
            Some(location.position)
        );
        for (scope, world, character, zone) in [
            ("endpoint/account", "World", "One", "erudnint"),
            ("endpoint/account", "World", "Two", "qeynos"),
            ("endpoint/account", "world", "One", "qeynos"),
            ("endpoint/other-account", "World", "One", "qeynos"),
            ("other-endpoint/account", "World", "One", "qeynos"),
        ] {
            assert!(
                restarted
                    .position(Some(&root), scope, &profile(world, character), zone)
                    .is_none()
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sanitized_name_collisions_and_multiple_dirty_profiles_remain_separate() {
        let root = folder();
        let mut history = History::default();
        let now = Instant::now();
        for (scope, world, character, x) in [
            ("a/b", "W/a", "One", 1.0),
            ("a_b", "W/a", "One", 2.0),
            ("a/b", "W_a", "One", 3.0),
            ("a/b", "W/a", "one", 4.0),
        ] {
            history.observe(
                Some(&root),
                Some((key(scope, world, character), point("qeynos", x))),
                now,
            );
        }
        let mut restarted = History::default();
        for (scope, world, character, x) in [
            ("a/b", "W/a", "One", 1.0),
            ("a_b", "W/a", "One", 2.0),
            ("a/b", "W_a", "One", 3.0),
            ("a/b", "W/a", "one", 4.0),
        ] {
            assert_eq!(
                restarted
                    .position(Some(&root), scope, &profile(world, character), "qeynos")
                    .unwrap()
                    .x,
                x
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn camp_or_transfer_flushes_the_latest_sample_before_the_save_interval() {
        let root = folder();
        let mut history = History::default();
        let now = Instant::now();
        let identity = key("scope", "World", "One");
        history.observe(
            Some(&root),
            Some((identity.clone(), point("qeynos", 1.0))),
            now,
        );
        history.observe(
            Some(&root),
            Some((identity, point("qeynos", 9.0))),
            now + SAVE_INTERVAL / 2,
        );
        history.observe(Some(&root), None, now + SAVE_INTERVAL / 2);
        let mut restarted = History::default();
        assert_eq!(
            restarted
                .position(Some(&root), "scope", &profile("World", "One"), "qeynos")
                .unwrap()
                .x,
            9.0
        );
        // A new zone replaces this character's last zone; it cannot revive an
        // older location when the server's list names a different one.
        history.observe(
            Some(&root),
            Some((key("scope", "World", "One"), point("erudnint", 20.0))),
            now + SAVE_INTERVAL,
        );
        assert!(
            history
                .position(Some(&root), "scope", &profile("World", "One"), "qeynos")
                .is_none()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_look_survives_restart_and_changes_with_the_gear_worn() {
        let root = folder();
        let now = Instant::now();
        let identity = key("scope", "World", "One");
        let worn = |look| Location {
            look: Some(look),
            ..point("qeynos", 1.0)
        };
        let bare = SavedLook {
            materials: [0; 9],
            ..dressed()
        };
        for look in [bare, dressed()] {
            let mut history = History::default();
            history.observe(Some(&root), Some((identity.clone(), worn(look))), now);
            // Standing still in other gear is a change to save too.
            let mut restarted = History::default();
            let known = restarted.known(Some(&root), &identity);
            assert_eq!(known.location, Some(worn(look)));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_record_from_before_looks_keeps_its_place() {
        let location = decode("[1,\"qeynos\",[1,12,6,128]]").unwrap();
        assert_eq!(location, point("qeynos", 1.0));
        assert_eq!(encode(&location), "[1,\"qeynos\",[1.0,12.0,6.0,128.0]]");
    }

    #[test]
    fn the_character_last_played_is_noted_once_for_each_that_enters() {
        let root = folder();
        let now = Instant::now();
        let mut history = History::default();
        for (character, x) in [("One", 1.0), ("Two", 2.0), ("Two", 3.0)] {
            history.observe(
                Some(&root),
                Some((key("scope", "World", character), point("qeynos", x))),
                now,
            );
        }
        // Leaving the world forgets nobody.
        history.observe(Some(&root), None, now);
        let noted = std::fs::read_to_string(root.join(FOLDER).join(LAST_PLAYED)).unwrap();
        assert_eq!(noted, "[2,[[\"scope\",\"World\",\"Two\"]]]");
        assert_eq!(history.stores().count(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_character_last_played_is_read_back_after_restart() {
        let root = folder();
        let played = |history: &mut History| history.last_played(Some(&root));
        assert_eq!(played(&mut History::default()), None);
        let worn = Location {
            look: Some(dressed()),
            ..point("qeynos", 1.0)
        };
        for (character, location) in [("One", point("ecommons", 2.0)), ("Two", worn)] {
            let entry = (key("scope", "World", character), location);
            History::default().observe(Some(&root), Some(entry), Instant::now());
        }
        let read = played(&mut History::default()).unwrap();
        assert_eq!((read.zone.as_str(), read.gender), ("qeynos", 1));
        assert_eq!(read.position, point("qeynos", 1.0).position);
        assert_eq!(read.look.race, 4);
        assert_eq!(read.look.appearance.materials, dressed().materials);
        assert_eq!(read.look.appearance.tints, dressed().tints);
        assert_eq!(read.look.appearance.face, 3);

        let file = root.join(FOLDER).join(LAST_PLAYED);
        for text in [
            "",
            "not json",
            "[1,[\"scope\",\"World\"]]",
            "[2,[\"scope\",\"World\",\"Two\"]]",
            "[2,[]]",
            "[3,[[\"scope\",\"World\",\"Two\"]]]",
            // Nobody's record, then one from before looks were saved.
            "[1,[\"scope\",\"World\",\"Nobody\"]]",
            "[1,[\"scope\",\"World\",\"One\"]]",
        ] {
            std::fs::write(&file, text).unwrap();
            assert_eq!(played(&mut History::default()), None, "{text}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn each_login_profile_and_world_keeps_its_own_character_last_played() {
        let root = folder();
        let now = Instant::now();
        let mut history = History::default();
        for (scope, world, character) in [
            ("a", "World", "One"),
            ("a", "Other", "Two"),
            ("b", "World", "Three"),
            ("a", "World", "Four"),
        ] {
            let entry = (key(scope, world, character), point("qeynos", 1.0));
            history.observe(Some(&root), Some(entry), now);
        }
        let mut restarted = History::default();
        for (scope, world, character) in [
            ("a", "World", Some("Four")),
            ("a", "Other", Some("Two")),
            ("b", "World", Some("Three")),
            ("b", "Other", None),
            ("a", "world", None),
        ] {
            let last = restarted.last_played_on(Some(&root), scope, world);
            assert_eq!(last.as_deref(), character, "{scope} {world}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_file_from_before_one_character_for_each_world_is_still_read() {
        let root = folder();
        let folder = root.join(FOLDER);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(LAST_PLAYED);
        std::fs::write(&file, "[1,[\"scope\",\"World\",\"One\"]]").unwrap();
        let mut history = History::default();
        let last =
            |history: &mut History, world| history.last_played_on(Some(&root), "scope", world);
        assert_eq!(last(&mut history, "World").as_deref(), Some("One"));
        let entry = (key("scope", "Other", "Two"), point("qeynos", 1.0));
        history.observe(Some(&root), Some(entry), Instant::now());
        assert_eq!(last(&mut history, "World").as_deref(), Some("One"));
        assert_eq!(last(&mut history, "Other").as_deref(), Some("Two"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_full_file_drops_the_worlds_played_longest_ago() {
        let root = folder();
        let now = Instant::now();
        let mut history = History::default();
        let world = |number: usize| format!("{number}-{}", "w".repeat(200));
        for number in 0..40 {
            let entry = (key("scope", &world(number), "One"), point("qeynos", 1.0));
            history.observe(Some(&root), Some(entry), now);
        }
        let text = std::fs::read_to_string(root.join(FOLDER).join(LAST_PLAYED)).unwrap();
        assert!(text.len() <= FILE_BYTES);
        let mut last = |number| history.last_played_on(Some(&root), "scope", &world(number));
        assert_eq!(last(39).as_deref(), Some("One"));
        assert_eq!(last(0), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_list_starts_on_the_character_last_played_once_its_world_is_named() {
        let root = folder();
        let mut history = History::default();
        let played = (key("scope", "World", "Two"), point("qeynos", 1.0));
        history.observe(Some(&root), Some(played), Instant::now());
        let front = crate::login::testing::scoped("scope");
        let mut online = OnlineState::new(true);
        let mut started = |online: &mut OnlineState| {
            history.start_list(Some(&root), &front, online);
            online.selection.as_ref().unwrap().chosen()
        };
        let list = |id, names: &[&str]| {
            let entries = (0..).zip(names).map(|(slot, name)| listed(slot, name));
            Some(Selection::new(id, entries.collect()))
        };
        online.selection = list(1, &["One", "Two"]);
        assert_eq!(started(&mut online), Some(0));
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::WorldName {
                short_name: "World".into(),
            }],
        );
        assert_eq!(started(&mut online), Some(1));
        // The player's own choice stays.
        online.selection.as_mut().unwrap().highlight(0);
        assert_eq!(started(&mut online), Some(0));
        // The next list starts on the character again, and one without that
        // character on its first.
        online.selection = list(2, &["One", "Two"]);
        assert_eq!(started(&mut online), Some(1));
        online.selection = list(3, &["One", "Three"]);
        assert_eq!(started(&mut online), Some(0));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn corrupt_future_unknown_or_nonfinite_history_is_not_a_preview_position() {
        for text in [
            "",
            "not json",
            "[2,\"qeynos\",[1,2,3,4]]",
            "[2,\"qeynos\",[1,2,3,4],[1]]",
            "[3,\"qeynos\",[1,2,3,4]]",
            "[1,\"unknown-zone\",[1,2,3,4]]",
            "[1,\"qeynos\",[1e38,2,3,4]]",
            "[1,\"qeynos\",[1,2,3,NaN]]",
            "[1,\"qeynos\",[1,2,3,512]]",
        ] {
            assert!(decode(text).is_none(), "{text}");
        }
        assert!(decode("[1,\"qeynos\",[0,0,0,0]]").is_some());
        let look = serde_json::to_string(&dressed().record()).unwrap();
        assert!(decode(&format!("[2,\"qeynos\",[0,0,0,0],{look}]")).is_some());
        for version in [1, 3] {
            let text = format!("[{version},\"qeynos\",[0,0,0,0],{look}]");
            assert!(decode(&text).is_none(), "{text}");
        }
        let mut location = point("qeynos", f32::NAN);
        assert!(!valid(&location));
        location.position.x = 1.0;
        location.position.heading = f32::INFINITY;
        assert!(!valid(&location));
    }

    #[test]
    fn only_the_received_current_admission_can_supply_a_location() {
        let mut online = OnlineState::new(true);
        let front = crate::login::testing::scoped("scope");
        let scene = crate::SceneInfo {
            zone_name: "qeytoqrg".into(),
        };
        assert!(current(&online, &front, Some(&scene)).is_none());
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::WorldName {
                short_name: "World".into(),
            }],
        );
        let mut player = testing::player(7);
        player.position = point("qeytoqrg", 50.0).position;
        player.appearance.materials = dressed().materials;
        testing::admit(&mut online, 1, player.clone());
        let (_, location) = current(&online, &front, Some(&scene)).unwrap();
        assert_eq!(location.position.x, 50.0);
        let look = location.look.unwrap();
        assert_eq!((look.race, look.gender), (player.race, player.gender));
        assert_eq!(look.materials, dressed().materials);
        assert!(current(&online, &front, None).is_none());
        assert!(current(&online, &FrontEnd::default(), Some(&scene)).is_none());
        let other_scene = crate::SceneInfo {
            zone_name: "erudnint".into(),
        };
        assert!(current(&online, &front, Some(&other_scene)).is_none());
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::ZoneTransfer(
                eq_client_core::ZoneOffer {
                    zone_id: 24,
                    instance_id: 0,
                    position: WorldPosition::default(),
                    reason: 0,
                    to_bind: false,
                    solicited: true,
                },
            )],
        );
        assert!(current(&online, &front, Some(&scene)).is_none());
        // An obsolete correction cannot furnish the next admission's pose.
        testing::admit(&mut online, 2, player);
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::MotionAnswer(Admitted {
                session_id: 1,
                event: MotionAnswer::Sent {
                    created: Instant::now(),
                    position: WorldPosition::default(),
                    refused: None,
                },
            })],
        );
        assert_eq!(
            current(&online, &front, Some(&scene)).unwrap().1.position.x,
            50.0
        );
        testing::place_axis(&mut online, |p| p.x = 90.0);
        assert_eq!(
            current(&online, &front, Some(&scene)).unwrap().1.position.x,
            90.0
        );
        testing::connect(&mut online, false);
        assert!(current(&online, &front, Some(&scene)).is_none());
    }

    #[test]
    fn feet_height_is_stable_when_the_admitted_actor_size_changes() {
        let mut online = OnlineState::new(true);
        let front = crate::login::testing::scoped("scope");
        let scene = crate::SceneInfo {
            zone_name: "qeytoqrg".into(),
        };
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::WorldName {
                short_name: "World".into(),
            }],
        );
        for (admission, size) in [(1, 6.0), (2, 12.0)] {
            let mut player = testing::player(7);
            player.size = size;
            player.position.z = 8.0 + eq_client_core::z_offset(player.race, size);
            testing::admit(&mut online, admission, player);
            let feet = current(&online, &front, Some(&scene)).unwrap().1.position.z;
            assert!((feet - 8.0).abs() < 1e-5, "feet height {feet}");
        }
    }
}

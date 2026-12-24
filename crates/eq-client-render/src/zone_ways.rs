//! Keeps what the client knows of the ways between zones: the lines the server
//! lists in each zone visited, saved for each world, and what the installed
//! maps say of the zones not seen yet. That also finds which zones are installed.
use crate::{
    online::OnlineState,
    profile_files::{CharacterProfile, FileKind, Store},
};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use eq_client_assets::{maps::ZoneMap, regions::ZoneLine};
use eq_client_core::{
    atlas::{self, Atlas},
    zones,
};
use std::collections::BTreeSet;

/// One file for each world: every character on it finds the same zones.
const FILES: FileKind = FileKind::new("zone-ways").versioned("# zone ways v1");

/// The ways between zones, for a walk that crosses them.
#[derive(Resource, Default)]
pub(crate) struct ZoneWays {
    pub(crate) atlas: Atlas,
    store: Store,
    /// The admission, and its count of the lines listed, last taken in.
    seen: Option<(u64, u64)>,
    maps: Maps,
}

/// The labels of the installed maps, read once a walk first needs them.
#[derive(Default)]
enum Maps {
    #[default]
    Unread,
    Wanted,
    Reading(Task<(Atlas, BTreeSet<u16>)>),
    Read,
}

impl AsMut<Store> for ZoneWays {
    fn as_mut(&mut self) -> &mut Store {
        &mut self.store
    }
}

impl ZoneWays {
    /// Whether the installed maps' labels are in the atlas; asks for them
    /// where they aren't.
    pub(crate) fn maps_read(&mut self) -> bool {
        if matches!(self.maps, Maps::Unread) {
            self.maps = Maps::Wanted;
        }
        matches!(self.maps, Maps::Read)
    }

    /// For a test: an atlas that nothing more is read for.
    #[cfg(test)]
    pub(crate) fn holding(atlas: Atlas) -> Self {
        Self {
            atlas,
            maps: Maps::Read,
            ..default()
        }
    }
}

/// The zones the lines of the zone the player is in lead to, once its scene and
/// the server's list are here.
pub(crate) fn leads(online: &OnlineState) -> Option<BTreeSet<u16>> {
    let world = online.world();
    if online.scene_loading() || world.player().is_none() {
        return None;
    }
    let listed = world.zone_line_zones();
    let leads: BTreeSet<u16> = online
        .regions
        .zone_lines()
        .filter_map(|line| match line {
            ZoneLine::Reference(reference) => listed.get(&reference).copied(),
            ZoneLine::Absolute { zone_id, .. } => Some(zone_id),
        })
        .collect();
    (!listed.is_empty() || !leads.is_empty()).then_some(leads)
}

/// Loads the world's file, and takes in and saves what the server lists.
fn follow(
    settings: Res<crate::ViewerSettings>,
    online: Res<OnlineState>,
    mut ways: ResMut<ZoneWays>,
    real: crate::real_clock::RealClock,
) {
    let world = online.world();
    let ZoneWays {
        atlas, store, seen, ..
    } = ways.bypass_change_detection();
    let Some(profile) = world.world_name().map(|name| CharacterProfile {
        world: name.to_owned(),
        character: String::new(),
    }) else {
        return;
    };
    if store.loaded && store.profile.as_ref() != Some(&profile) {
        // Another world has other lines.
        store.save_own(&FILES, Some(text(atlas)), real.now());
        atlas.forget();
        *seen = None;
    }
    let found = store.follow(
        &FILES,
        (settings.0.settings_directory.as_ref(), Some(&profile)),
        real.now(),
        false,
        || None,
    );
    if let Some(kept) = found {
        let mut file = Atlas::default();
        if let Some(kept) = kept.text() {
            file.read(&kept);
            atlas.read(&kept);
        }
        store.loaded_text(text(&file));
        // What the server listed before the file was read is saved below.
        *seen = None;
    }
    let Some(now) = world
        .session_id()
        .map(|session| (session, world.zone_line_zones_revision()))
    else {
        return;
    };
    if *seen != Some(now)
        && let Some(zone) = world.zone_number()
        && let Some(leads) = leads(&online)
    {
        *seen = Some(now);
        atlas.tell(zone, leads);
        store.save_own(&FILES, Some(text(atlas)), real.now());
    }
}

fn text(atlas: &Atlas) -> String {
    format!("# zone ways v1\n{}", atlas.text())
}

/// Reads the installed maps off the frame, once a walk needs them.
fn read_maps(settings: Res<crate::ViewerSettings>, mut ways: ResMut<ZoneWays>) {
    let ZoneWays { atlas, maps, .. } = ways.bypass_change_detection();
    match maps {
        Maps::Unread | Maps::Read => (),
        Maps::Wanted => {
            let Some(directory) = settings.0.eq_directory.clone() else {
                *maps = Maps::Read;
                return;
            };
            let packs = settings.0.map_packs.clone();
            *maps = Maps::Reading(AsyncComputeTaskPool::get().spawn(async move {
                // What each label names is worked out here too: a label is
                // held against every zone's name.
                let mut read = Atlas::default();
                let mut installed = BTreeSet::new();
                for number in atlas::zones_named() {
                    let Some(zone) = zones::short_name(u32::from(number)) else {
                        continue;
                    };
                    if eq_client_assets::has_zone(&directory, zone) {
                        installed.insert(number);
                    }
                    if let Ok(Some(map)) = ZoneMap::load_with_packs(&directory, zone, &packs) {
                        read.label(number, map.labels.iter().map(|label| label.text.as_str()));
                    }
                }
                (read, installed)
            }));
        }
        Maps::Reading(task) => {
            if let Some((read, zones)) = block_on(poll_once(task)) {
                atlas.take_labels(read, zones);
                info!("Read the installed maps for the ways between zones");
                *maps = Maps::Read;
            }
        }
    }
}

pub(crate) fn install(app: &mut App) {
    app.init_resource::<ZoneWays>().add_systems(
        Update,
        (follow, read_maps).chain().in_set(crate::Stage::Scene),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::testing;
    use eq_client_assets::regions::ZoneRegions;
    use eq_client_core::{WorldEvent, ZoningAnswer, stamp::Admitted};
    use std::path::Path;

    fn app(directory: &Path) -> App {
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .settings_directory = Some(directory.to_owned());
        app.init_resource::<ZoneWays>().add_systems(Update, follow);
        app
    }

    /// Enters `world` in the Qeynos Hills, whose line 3 leads to `leads`.
    fn enter(app: &mut App, session_id: u64, world: &str, leads: &str) {
        let mut online = OnlineState::new(true);
        let named = WorldEvent::WorldName {
            short_name: world.into(),
        };
        testing::news(&mut online, [named]);
        testing::admit(&mut online, session_id, testing::player(7));
        online.regions = ZoneRegions::test_zone_line_slab(8.0, 12.0, ZoneLine::Reference(3));
        testing::news(
            &mut online,
            [WorldEvent::ZoningAnswer(Admitted {
                session_id,
                event: ZoningAnswer::LineZones {
                    pads: eq_network_game::zoning::PadLines::default(),
                    zones: [(3, number(leads)), (4, number("qeynos"))].into(),
                },
            })],
        );
        app.insert_resource(online);
        app.update();
    }

    fn number(zone: &str) -> u16 {
        zones::number(zone).unwrap()
    }

    #[test]
    fn what_a_worlds_server_lists_is_there_the_next_time_and_not_on_another_world() {
        let directory = crate::profile_files::Scratch::new();
        let knows = |app: &App, zone: &str| {
            let atlas = &app.world().resource::<ZoneWays>().atlas;
            atlas
                .way(number("qeytoqrg"), number(zone), &BTreeSet::new())
                .is_some()
        };
        let mut first = app(&directory.0);
        enter(&mut first, 1, "ExampleWorld", "qey2hh1");
        assert!(knows(&first, "qey2hh1"));
        // The server names line 4 too, but the zone has no such line.
        assert!(!knows(&first, "qeynos"));
        enter(&mut first, 2, "AnotherWorld", "blackburrow");
        assert!(knows(&first, "blackburrow") && !knows(&first, "qey2hh1"));
        drop(first);

        let mut later = app(&directory.0);
        later.insert_resource({
            let mut online = OnlineState::new(true);
            let named = WorldEvent::WorldName {
                short_name: "ExampleWorld".into(),
            };
            testing::news(&mut online, [named]);
            online
        });
        later.update();
        assert!(knows(&later, "qey2hh1") && !knows(&later, "blackburrow"));
    }

    #[test]
    fn the_installed_maps_are_read_once_a_walk_asks() {
        let directory = crate::profile_files::Scratch::new();
        std::fs::create_dir(directory.0.join("maps")).unwrap();
        std::fs::write(
            directory.0.join("maps/qeytoqrg.txt"),
            "P 1.0, 2.0, 3.0, 0, 0, 0, 3, to_West_Karana\n",
        )
        .unwrap();
        std::fs::write(directory.0.join("qey2hh1.s3d"), b"").unwrap();
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(directory.0.clone());
        app.init_resource::<ZoneWays>()
            .add_systems(Update, read_maps);
        app.update();
        let way = |app: &App| {
            let atlas = &app.world().resource::<ZoneWays>().atlas;
            atlas.way(number("qeytoqrg"), number("qey2hh1"), &BTreeSet::new())
        };
        assert!(matches!(
            app.world().resource::<ZoneWays>().maps,
            Maps::Unread
        ));
        assert!(!app.world_mut().resource_mut::<ZoneWays>().maps_read());
        let began = std::time::Instant::now();
        while !app.world_mut().resource_mut::<ZoneWays>().maps_read() {
            assert!(began.elapsed() < std::time::Duration::from_secs(30));
            assert_eq!(way(&app), None);
            app.update();
            std::thread::yield_now();
        }
        assert_eq!(way(&app), Some(vec![number("qey2hh1")]));
        let atlas = &app.world().resource::<ZoneWays>().atlas;
        assert!(atlas.installed(number("qey2hh1")) && !atlas.installed(number("qeytoqrg")));
    }
}

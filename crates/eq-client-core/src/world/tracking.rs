//! Tracking's window and following as the Titanium program keeps them (read
//! R14 section 2, R15a): a press opens the window and empties it until the
//! server's list comes; Track follows an entry and closes the window; the
//! session's lines say where the followed spawn lies and when following
//! ends. The zone keeps all of it, so leaving the zone ends it silently, as
//! the program's zoning does.
use super::{Changes, ClientWorld, Notice};
use crate::combat::ConColor;
use crate::tracking::{Tracked, TrackingUpdate};

/// The track window and what is followed, for the zone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackWindow {
    /// Whether the window is open.
    pub open: bool,
    /// The server's last list, in its order; empty from a press until it
    /// comes.
    pub entries: Vec<Tracked>,
    /// The entry chosen, kept across a refresh while it is listed.
    pub selected: Option<u16>,
    /// The spawn followed, from Track until following ends.
    pub following: Option<u16>,
    /// Changes whenever the list or the choice does, so the window draws
    /// its rows again only then.
    pub revision: u64,
}

/// An entry's colour in the track window by the program's own rule (read R14
/// section 2, R49-30 d), from the level difference d, theirs less yours:
/// green below the green threshold T (three quarters of your level, rounded
/// down, up to 60; your level less 15 above it) when d is under -3, blue for
/// any other d under 0, white at 0, yellow under 3, and red beyond. A green
/// entry near the edge is light blue instead: with e = theirs - T, less 1 for
/// each of your level under 55, under 41 and under 31, light blue when e is
/// above -6 and your level above 7 (0x566fe6). Consider's colours follow
/// their own rule; the two are not one rule.
#[must_use]
pub fn track_color(yours: u8, theirs: u8) -> ConColor {
    let difference = i16::from(theirs) - i16::from(yours);
    let threshold = if yours <= 60 {
        i16::from(yours) * 3 / 4
    } else {
        i16::from(yours) - 15
    };
    match difference {
        _ if i16::from(theirs) < threshold && difference < -3 => {
            let edge = i16::from(theirs)
                - threshold
                - [55, 41, 31]
                    .into_iter()
                    .map(|level| i16::from(yours < level))
                    .sum::<i16>();
            if edge > -6 && yours > 7 {
                ConColor::LightBlue
            } else {
                ConColor::Green
            }
        }
        ..0 => ConColor::Blue,
        0 => ConColor::White,
        1..3 => ConColor::Yellow,
        _ => ConColor::Red,
    }
}

/// The Tracking skill (53).
const TRACKING_SKILL: u32 = 53;

/// The most entries the Mac-era program's list holds (TAKP read 10c).
const EQMAC_MOST_TRACKED: usize = 1000;

/// The races the Mac-era program leaves off its list (TAKP read 10c):
/// 0x8f, 0x8d, 0x48, 0x49, 0x72 and 0x8e.
const EQMAC_UNTRACKED_RACES: [u32; 6] = [0x8f, 0x8d, 0x48, 0x49, 0x72, 0x8e];

/// How far the Mac-era program tracks (TAKP read 10c), in units, from the
/// Tracking skill and the zone header's time type (`OP_NewZone` +424,
/// [0x79892c]; read 10f): zone types 1, 2 and 5 take skill × 10 + 500,
/// others skill / 2 + 500 (whole units); above 100, (skill − 100) × 10 or
/// × 4 is added. The read gives the above-100 term as added to the same
/// formula, which is how it is taken here.
#[must_use]
pub fn eqmac_track_range(skill: u32, time_type: u8) -> f32 {
    let above = skill.saturating_sub(100);
    let range = if matches!(time_type, 1 | 2 | 5) {
        skill * 10 + 500 + above * 10
    } else {
        skill / 2 + 500 + above * 4
    };
    #[expect(
        clippy::cast_precision_loss,
        reason = "a skill's range is far below f32's exact integers"
    )]
    let range = range as f32;
    range
}

/// A line's arguments with the spawn named first as players see names; the
/// rest, such as a side word's string number, as the session gave them.
fn shown(arguments: &[String]) -> Vec<String> {
    let mut shown = arguments.to_vec();
    match shown.first_mut() {
        Some(name) => *name = crate::entities::display_name(name),
        None => shown.push(String::new()),
    }
    shown
}

impl ClientWorld {
    /// The track window and what is followed.
    #[must_use]
    pub fn track_window(&self) -> &TrackWindow {
        &self.zone.tracking
    }

    /// Chooses an entry of the window, or none.
    pub fn select_tracked(&mut self, spawn_id: Option<u16>) {
        let tracking = &mut self.zone.tracking;
        let selected =
            spawn_id.filter(|id| tracking.entries.iter().any(|entry| entry.spawn_id == *id));
        if tracking.selected != selected {
            tracking.selected = selected;
            tracking.revision += 1;
        }
    }

    /// Closes the window, as its close button or `/stoptracking` does.
    pub fn close_track_window(&mut self) {
        self.zone.tracking.open = false;
    }

    /// The press reached the server: the window opens. On Titanium it is
    /// emptied until the server's list comes; the Mac-era program builds its
    /// list itself (TAKP read 10c), and no Mac server sends one.
    pub(super) fn tracking_pressed(&mut self) {
        let built = if crate::generations::dialect(self.generation).builds_track_list {
            Some(self.eqmac_track_list())
        } else {
            None
        };
        let tracking = &mut self.zone.tracking;
        tracking.open = true;
        if let Some(entries) = built {
            let listed = |id: &u16| entries.iter().any(|entry| entry.spawn_id == *id);
            tracking.selected = tracking.selected.filter(listed);
            tracking.entries = entries;
        } else {
            tracking.entries.clear();
        }
        tracking.revision += 1;
    }

    /// The Mac-era program's list on a press (TAKP read 10c, 0x4bdf2f): the
    /// player's group members in the zone first, at any range, then every
    /// other spawn within [`eqmac_track_range`] but the player, corpses, the
    /// untracked races and invisible spawns, up to 1000 entries.
    ///
    /// Inferred, and labelled: the distance (0x4b1f80, unread) is taken as
    /// the straight line between the two places; the program's visibility
    /// test 0x4afa90 as the spawn's invisible flag; the spawn list's order as
    /// the spawn IDs' (the window sorts, which is unread). The program also
    /// skips a spawn whose actor +0x198 is set, which is unread and not
    /// modelled.
    fn eqmac_track_list(&self) -> Vec<Tracked> {
        let Some(player) = self.player.as_ref() else {
            return Vec::new();
        };
        let skill = super::character::skill_value(player, TRACKING_SKILL).unwrap_or_default();
        // Before a zone header has told the time type, the smaller range
        // (a type outside 1, 2 and 5), never the larger: the program's own
        // default of 1 comes with a header this session would have read.
        let time_type = self.zone.sky.map_or(0, |sky| sky.time_type);
        let range = eqmac_track_range(skill, time_type);
        let own = player.position;
        let distance = |at: crate::WorldPosition| {
            ((at.x - own.x).powi(2) + (at.y - own.y).powi(2) + (at.z - own.z).powi(2)).sqrt()
        };
        let mut listed: Vec<Tracked> = self
            .group()
            .into_iter()
            .flat_map(|group| &group.members)
            .filter_map(|name| {
                self.zone
                    .spawns
                    .iter()
                    .find(|(id, spawn)| {
                        **id != player.spawn_id
                            && spawn.state.kind == crate::SpawnKind::Player
                            && spawn.state.name.eq_ignore_ascii_case(name)
                    })
                    .map(|(id, spawn)| Tracked {
                        spawn_id: *id,
                        distance: distance(spawn.state.position),
                    })
            })
            .take(5)
            .collect();
        let grouped = listed.len();
        for (id, spawn) in &self.zone.spawns {
            if listed.len() >= EQMAC_MOST_TRACKED {
                break;
            }
            let state = &spawn.state;
            if *id == player.spawn_id
                || !matches!(state.kind, crate::SpawnKind::Player | crate::SpawnKind::Npc)
                || EQMAC_UNTRACKED_RACES.contains(&state.race)
                || state.invisible
                || listed[..grouped].iter().any(|entry| entry.spawn_id == *id)
            {
                continue;
            }
            let away = distance(state.position);
            if away <= range {
                listed.push(Tracked {
                    spawn_id: *id,
                    distance: away,
                });
            }
        }
        listed
    }

    /// What the session said of tracking.
    pub(super) fn tracking_news(&mut self, update: &TrackingUpdate, changes: &mut Changes) {
        let tracking = &mut self.zone.tracking;
        match update {
            TrackingUpdate::Listed(entries) => {
                tracking.entries.clone_from(entries);
                let listed = |id: &u16| entries.iter().any(|entry| entry.spawn_id == *id);
                tracking.selected = tracking.selected.filter(listed);
                tracking.revision += 1;
            }
            TrackingUpdate::Following {
                spawn_id,
                string_id,
                arguments,
            } => {
                tracking.following = Some(*spawn_id);
                tracking.open = false;
                let arguments = shown(arguments);
                let said = format!("Tracking: following {}", arguments[0]);
                changes.notices.push(Notice::ProgramLine {
                    string_id: *string_id,
                    arguments,
                    lines: Vec::new(),
                    said,
                });
            }
            TrackingUpdate::Bearing {
                string_id,
                arguments,
            } => {
                let arguments = shown(arguments);
                let band = crate::tracking::lines::BEARINGS
                    .iter()
                    .position(|line| line == string_id)
                    .unwrap_or_default();
                let lies = [
                    "straight ahead",
                    "ahead to one side",
                    "to one side",
                    "behind to one side",
                    "straight behind",
                ][band];
                let said = format!("Tracking: {} {lies}", arguments[0]);
                // The side word, where the band has one, is a line of its
                // own that the bearing names by its words.
                let words = (arguments.len() > 1).then_some(1).into_iter().collect();
                changes.notices.push(Notice::ProgramLine {
                    string_id: *string_id,
                    arguments,
                    lines: words,
                    said,
                });
            }
            TrackingUpdate::Ended { string_id } => {
                tracking.following = None;
                if let Some(string_id) = string_id {
                    let said = if *string_id == crate::tracking::lines::EXPIRED {
                        "Tracking ended: time limit"
                    } else {
                        "Tracking ended: target gone"
                    };
                    changes.notices.push(Notice::ProgramLine {
                        string_id: *string_id,
                        arguments: Vec::new(),
                        lines: Vec::new(),
                        said: said.to_owned(),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracking_lines_use_the_display_name_without_changing_the_followed_spawn_or_side() {
        use crate::tracking::lines;
        let mut world = ClientWorld::default();
        let mut changes = Changes::default();
        let raw = String::from("#Galrun_Starforge00");
        world.tracking_news(
            &TrackingUpdate::Following {
                spawn_id: 42,
                string_id: lines::FOLLOWING,
                arguments: vec![raw.clone()],
            },
            &mut changes,
        );
        let side = lines::SIDES[0].to_string();
        world.tracking_news(
            &TrackingUpdate::Bearing {
                string_id: lines::BEARINGS[1],
                arguments: vec![raw, side.clone()],
            },
            &mut changes,
        );
        assert_eq!(world.track_window().following, Some(42));
        assert_eq!(
            changes.notices,
            [
                Notice::ProgramLine {
                    string_id: lines::FOLLOWING,
                    arguments: vec!["Galrun Starforge".into()],
                    lines: vec![],
                    said: "Tracking: following Galrun Starforge".into()
                },
                Notice::ProgramLine {
                    string_id: lines::BEARINGS[1],
                    arguments: vec!["Galrun Starforge".into(), side],
                    lines: vec![1],
                    said: "Tracking: Galrun Starforge ahead to one side".into()
                },
            ]
        );
        changes.notices.clear();
        world.tracking_news(
            &TrackingUpdate::Ended {
                string_id: Some(lines::EXPIRED),
            },
            &mut changes,
        );
        assert_eq!(world.track_window().following, None);
        assert!(matches!(
            changes.notices.as_slice(),
            [Notice::ProgramLine {
                string_id: lines::EXPIRED,
                ..
            }]
        ));
        changes.notices.clear();
        world.tracking_news(&TrackingUpdate::Ended { string_id: None }, &mut changes);
        assert_eq!(changes.notices, []);
    }

    #[test]
    fn the_track_colours_follow_the_programs_level_rule() {
        // Level 20: the green threshold is 15, and the edge takes 3 off.
        assert_eq!(track_color(20, 12), ConColor::Green);
        assert_eq!(track_color(20, 13), ConColor::LightBlue);
        assert_eq!(track_color(20, 14), ConColor::LightBlue);
        assert_eq!(track_color(20, 15), ConColor::Blue);
        assert_eq!(track_color(20, 19), ConColor::Blue);
        assert_eq!(track_color(20, 20), ConColor::White);
        assert_eq!(track_color(20, 22), ConColor::Yellow);
        assert_eq!(track_color(20, 23), ConColor::Red);
        // A level-30 Ranger: T = 22, light blue from 20.
        assert_eq!(track_color(30, 19), ConColor::Green);
        assert_eq!(track_color(30, 20), ConColor::LightBlue);
        assert_eq!(track_color(30, 21), ConColor::LightBlue);
        assert_eq!(track_color(30, 22), ConColor::Blue);
        // Level 40 takes 2 off, level 50 takes 1.
        assert_eq!(track_color(40, 26), ConColor::Green);
        assert_eq!(track_color(40, 27), ConColor::LightBlue);
        assert_eq!(track_color(50, 32), ConColor::Green);
        assert_eq!(track_color(50, 33), ConColor::LightBlue);
        // Low levels: d must also be under -3, and light blue needs a level
        // above 7.
        assert_eq!(track_color(4, 1), ConColor::Blue);
        assert_eq!(track_color(7, 3), ConColor::Green);
        assert_eq!(track_color(8, 3), ConColor::Green);
        assert_eq!(track_color(8, 4), ConColor::LightBlue);
        // Above 60 the threshold is the level less 15, with nothing off.
        assert_eq!(track_color(65, 44), ConColor::Green);
        assert_eq!(track_color(65, 45), ConColor::LightBlue);
        assert_eq!(track_color(65, 49), ConColor::LightBlue);
        assert_eq!(track_color(65, 50), ConColor::Blue);
    }
}

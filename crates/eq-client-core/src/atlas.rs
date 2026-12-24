//! Which zones lead to which, for a way from one zone to another.
//!
//! The server lists the lines of the zone the player is in and no others. So
//! what it has said of each zone visited is kept, and the zones not seen yet
//! are filled in from the labels of the installed maps ("to North Karana") and
//! from the ways into them that are known. A zone the server has told of is
//! taken at its word, so a wrong guess costs a new way and nothing more.
//!
//! Some maps also name what no walk leads to: the ports of a ship, or where
//! books and portals go. Many say so in a note, "(boat)". Where they don't,
//! the other zone's map tells: a line one can walk has the two zones side by
//! side, so both maps name it, unless the other one can't be asked. A map that
//! names a way the other zone's own map leaves out is believed only where the
//! other one agrees.
use crate::zones;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

/// What a crossing the server told of costs, one a map names, and one that is
/// only the way back over either: a sure way comes first unless a guess saves
/// most of it.
const TOLD: u32 = 4;
const LABELLED: u32 = 5;
const BACK: u32 = 6;
/// The highest number [`zones`] names is well under this.
const NUMBERS: u32 = 1024;
/// The words a label or a zone's name says nothing by.
const FILLER: [&str; 5] = ["the", "of", "to", "a", "and"];
/// The words by which a label's note, as in "(boat)" or "(click statue)", says
/// that no walk leads there. Other notes say where the way is.
const RIDES: [&str; 11] = [
    "blimp",
    "boat",
    "click",
    "instance",
    "portal",
    "pull",
    "raid",
    "say",
    "teleport",
    "touch",
    "translocator",
];
/// The fewest letters that stand for a longer word: "commons" and
/// "commonlands" share as many.
const STEM: usize = 5;

/// What is known of the ways between the zones of one world.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Atlas {
    /// The zones each zone visited leads to, as the server last listed them.
    told: BTreeMap<u16, BTreeSet<u16>>,
    /// What each zone's installed map says of the ways out of it.
    labelled: BTreeMap<u16, Labels>,
    /// The zones the installation has, once known: no way leads through others.
    installed: Option<BTreeSet<u16>>,
}

/// What one map's labels say of the ways out of its zone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Labels {
    /// The zones that each label may mean, with how many words of the zone's
    /// name the label leaves out.
    ways: BTreeSet<Vec<(usize, u16)>>,
    /// The zones a label says are reached by other means than a walk. A plain
    /// label for one of them marks where its ship lands.
    rides: BTreeSet<u16>,
    /// Whether another label names a way too, but no zone known by that name.
    unread: bool,
}

/// What is known, from a zone's own side, of a way to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Says {
    Yes,
    No,
    /// Its map names no ways, or one that can't be read.
    Nothing,
}

impl Atlas {
    /// The server's own list of the zones `zone` leads to. An empty one says
    /// nothing: the player got in, so there is a way that was not made out.
    pub fn tell(&mut self, zone: u16, leads: impl IntoIterator<Item = u16>) {
        let leads: BTreeSet<u16> = leads.into_iter().filter(|to| *to != zone).collect();
        if !leads.is_empty() {
            self.told.insert(zone, leads);
        }
    }

    /// Drops what the server told, for another world's; the maps hold for all.
    pub fn forget(&mut self) {
        self.told.clear();
    }

    /// The labels of the installed map of `zone`.
    pub fn label<'a>(&mut self, zone: u16, labels: impl IntoIterator<Item = &'a str>) {
        for label in labels {
            let Some(name) = way_named(label) else {
                continue;
            };
            let known = self.labelled.entry(zone).or_default();
            let (name, note) = name.split_once('(').unwrap_or((name, ""));
            if split(note)
                .iter()
                .any(|word| RIDES.contains(&word.as_str()))
            {
                let zones = name.split('&').flat_map(labelled);
                known.rides.extend(zones.map(|(_, to)| to));
                continue;
            }
            let mut means = labelled(name);
            if means.is_empty() {
                known.unread = true;
            }
            means.retain(|(_, to)| *to != zone);
            if !means.is_empty() {
                known.ways.insert(means);
            }
        }
    }

    /// Takes over the maps' labels that `read` was given, and which zones are
    /// installed.
    pub fn take_labels(&mut self, read: Self, installed: BTreeSet<u16>) {
        self.labelled = read.labelled;
        self.installed = Some(installed);
    }

    /// Whether the installation has this zone. Any it might have counts until
    /// [`Self::take_labels`].
    #[must_use]
    pub fn installed(&self, zone: u16) -> bool {
        self.installed
            .as_ref()
            .is_none_or(|zones| zones.contains(&zone))
    }

    /// What the server has told, a zone to a line, for a later run to
    /// [`Self::read`].
    #[must_use]
    pub fn text(&self) -> String {
        let name = |zone: &u16| {
            zones::short_name(u32::from(*zone)).map_or_else(|| zone.to_string(), str::to_owned)
        };
        self.told.iter().fold(String::new(), |text, (zone, leads)| {
            let leads: Vec<String> = leads.iter().map(name).collect();
            text + &format!("{}: {}\n", name(zone), leads.join(" "))
        })
    }

    /// Takes in a kept [`Self::text`]. What the server told since stays, and a
    /// line that is no zone's is passed over.
    pub fn read(&mut self, text: &str) {
        let number = |name: &str| name.parse().ok().or_else(|| zones::number(name));
        for line in text.lines() {
            if let Some((zone, leads)) = line.split_once(':')
                && let Some(zone) = number(zone.trim())
                && !self.told.contains_key(&zone)
            {
                self.tell(zone, leads.split_whitespace().filter_map(number));
            }
        }
    }

    /// The zones to go through from `from` to `to`, `to` last, taking none of
    /// the crossings in `shut`. Empty where they are the same zone, and None
    /// where no known way leads there.
    #[must_use]
    pub fn way(&self, from: u16, to: u16, shut: &BTreeSet<(u16, u16)>) -> Option<Vec<u16>> {
        self.ways(from, shut).to(to)
    }

    /// The best ways from `from` to every zone a known way leads to, taking
    /// none of the crossings in `shut`.
    #[must_use]
    pub fn ways(&self, from: u16, shut: &BTreeSet<(u16, u16)>) -> Ways {
        let lines = self.lines();
        let mut best: BTreeMap<u16, (u32, u16)> = BTreeMap::from([(from, (0, from))]);
        let mut next = BinaryHeap::from([Reverse((0, from))]);
        while let Some(Reverse((cost, zone))) = next.pop() {
            if best[&zone].0 < cost {
                continue;
            }
            for (lead, crossing) in self.leads(zone, &lines) {
                let cost = cost + crossing;
                if !shut.contains(&(zone, lead)) && best.get(&lead).is_none_or(|b| cost < b.0) {
                    best.insert(lead, (cost, zone));
                    next.push(Reverse((cost, lead)));
                }
            }
        }
        Ways { best }
    }

    /// What `zone`'s own side says of a way to `other`.
    fn says(&self, zone: u16, other: u16) -> Says {
        if let Some(told) = self.told.get(&zone) {
            return if told.contains(&other) {
                Says::Yes
            } else {
                Says::No
            };
        }
        match self.labelled.get(&zone) {
            None => Says::Nothing,
            Some(own) if own.rides.contains(&other) => Says::No,
            Some(own) if own.ways.iter().flatten().any(|(_, to)| *to == other) => Says::Yes,
            Some(own) if own.unread => Says::Nothing,
            Some(_) => Says::No,
        }
    }

    /// The lines out of each zone that the server told of or a map is believed
    /// on.
    fn lines(&self) -> BTreeMap<u16, BTreeSet<u16>> {
        let mut lines = self.told.clone();
        for (zone, own) in &self.labelled {
            if self.told.contains_key(zone) {
                continue;
            }
            let mut agreed = BTreeSet::new();
            let mut unsaid = BTreeSet::new();
            let mut denied = false;
            for means in &own.ways {
                let here = means
                    .iter()
                    .filter(|(_, to)| self.installed(*to) && !own.rides.contains(to));
                let said = |to: u16| self.says(to, *zone);
                // A name that zones share means the one that leads back.
                let back = here.clone().filter(|(_, to)| said(*to) == Says::Yes);
                if back.clone().next().is_some() {
                    agreed.extend(back.map(|(_, to)| *to));
                    continue;
                }
                // Else the ones it fits best.
                let least = here.clone().map(|(left_out, _)| *left_out).min();
                let best = here.filter(|(left_out, _)| Some(*left_out) == least);
                let (open, not): (Vec<u16>, Vec<u16>) = best
                    .map(|(_, to)| *to)
                    .partition(|to| said(*to) == Says::Nothing);
                denied |= open.is_empty() && !not.is_empty();
                unsaid.extend(open);
            }
            if !denied {
                agreed.append(&mut unsaid);
            }
            lines.insert(*zone, agreed);
        }
        lines
    }

    /// The zones `zone` is known or thought to lead to, with what each
    /// crossing costs.
    fn leads(&self, zone: u16, lines: &BTreeMap<u16, BTreeSet<u16>>) -> BTreeMap<u16, u32> {
        let own = lines.get(&zone).into_iter().flatten();
        let mut leads: BTreeMap<u16, u32> = if self.told.contains_key(&zone) {
            own.map(|to| (*to, TOLD)).collect()
        } else {
            // Most lines have one back beside where they land.
            lines
                .iter()
                .filter(|(from, leads)| {
                    leads.contains(&zone) && self.says(zone, **from) == Says::Nothing
                })
                .map(|(from, _)| (*from, BACK))
                .chain(own.map(|to| (*to, LABELLED)))
                .collect()
        };
        leads.retain(|to, _| self.installed(*to));
        leads
    }
}

/// The best ways from one zone to the others, as [`Atlas::ways`] finds them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ways {
    /// What the way to each zone costs, and the zone before it on that way:
    /// itself for the zone they all begin in.
    best: BTreeMap<u16, (u32, u16)>,
}

impl Ways {
    /// The zones to go through to `zone`, itself last. Empty for the zone the
    /// ways begin in, and None where no known way leads there.
    #[must_use]
    pub fn to(&self, zone: u16) -> Option<Vec<u16>> {
        let before = |zone: &u16| self.best.get(zone).map(|(_, before)| *before);
        before(&zone)?;
        let back = |zone: &u16| before(zone).filter(|before| before != zone);
        let mut way: Vec<u16> = std::iter::successors(Some(zone), back).collect();
        way.pop();
        way.reverse();
        Some(way)
    }

    /// Whether a known way leads to `zone`, or they begin in it.
    #[must_use]
    pub fn reach(&self, zone: u16) -> bool {
        self.best.contains_key(&zone)
    }
}

/// Every zone a number names, by number.
pub fn zones_named() -> impl Iterator<Item = u16> {
    (0..NUMBERS)
        .filter(|number| zones::short_name(*number).is_some())
        .filter_map(|number| u16::try_from(number).ok())
}

/// A zone's name as players know it, or its number where no table names it.
#[must_use]
pub fn name(zone: u16) -> String {
    let short = zones::short_name(u32::from(zone));
    short.map_or_else(
        || format!("zone {zone}"),
        |short| zones::long_name(short).unwrap_or(short).to_owned(),
    )
}

/// Whether what a player typed so far may name this zone: each word begins
/// one of its name's words or is another form of it ("north karana" for "The
/// Northern Plains of Karana"), or all of it begins the zone's short name.
#[must_use]
pub fn may_name(typed: &str, zone: u16) -> bool {
    let typed = split(typed);
    let short = zones::short_name(u32::from(zone)).unwrap_or_default();
    let name = split(&name(zone));
    short.starts_with(&typed.concat())
        || typed
            .iter()
            .filter(|word| !FILLER.contains(&word.as_str()))
            .all(|word| {
                name.iter().any(|other| {
                    other.starts_with(word.as_str()) || same(plain(word), plain(other))
                })
            })
}

/// The name after "to" in a map's label, if it names a way at all.
fn way_named(label: &str) -> Option<&str> {
    label
        .split_at_checked(3)
        .filter(|(to, _)| to.eq_ignore_ascii_case("to_") || to.eq_ignore_ascii_case("to "))
        .map(|(_, name)| name)
        .filter(|name| !words(name).is_empty())
}

/// The zones the name of a way may mean, with how many words of each one's own
/// name it leaves out: none for one that names something else, and more than
/// one where it says too little to tell a zone from others.
fn labelled(name: &str) -> Vec<(usize, u16)> {
    if let Some(number) = zones::number(name.trim()) {
        return vec![(0, number)];
    }
    let named = words(name);
    zones_named()
        .filter_map(|number| {
            let zone = words(&self::name(number));
            let fits = named
                .iter()
                .all(|word| zone.iter().any(|other| same(word, other)));
            fits.then(|| (zone.len().saturating_sub(named.len()), number))
        })
        .collect()
}

/// The words of a zone's name that tell it from others.
fn words(name: &str) -> Vec<String> {
    split(name)
        .iter()
        .map(|word| plain(word).to_owned())
        .filter(|word| !FILLER.contains(&word.as_str()))
        .collect()
}

/// The words of a name, in small letters.
fn split(name: &str) -> Vec<String> {
    name.replace(['\'', '`'], "")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// "north" for "northern", and so on: names use both.
fn plain(word: &str) -> &str {
    match word.strip_suffix("ern") {
        Some(way @ ("north" | "south" | "east" | "west")) => way,
        _ => word,
    }
}

/// Whether two words of names are one: the same but for an "s", or both begin
/// with the same long stem.
fn same(one: &str, other: &str) -> bool {
    one.trim_end_matches('s') == other.trim_end_matches('s')
        || one
            .get(..STEM)
            .zip(other.get(..STEM))
            .is_some_and(|(one, other)| one == other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(zone: &str) -> u16 {
        zones::number(zone).unwrap()
    }

    /// The zones a label fits best.
    fn meant(label: &str) -> Vec<u16> {
        let means = way_named(label).map(labelled).unwrap_or_default();
        let least = means.iter().map(|(left_out, _)| *left_out).min();
        let best = means
            .iter()
            .filter(|(left_out, _)| Some(*left_out) == least);
        best.map(|(_, zone)| *zone).collect()
    }

    #[test]
    fn a_label_names_its_zone_by_what_tells_it_from_others() {
        for (label, zone) in [
            ("to_West_Karana", "qey2hh1"),
            ("to_North_Karana", "northkarana"),
            ("to_Greater_Faydark", "gfaydark"),
            ("To The Lesser Faydark", "lfaydark"),
            ("to_Ak'Anon", "akanon"),
            ("to_East_Commons", "ecommons"),
            ("to_Burning_Woods", "burningwood"),
            ("to_Neriak_Foreign_Quarter", "neriaka"),
            ("to_gukbottom", "gukbottom"),
        ] {
            assert!(
                meant(label).contains(&number(zone)),
                "{label}: {:?}",
                meant(label)
            );
            assert!(meant(label).len() <= 2, "{label}: {:?}", meant(label));
        }
        for label in [
            "Orc_Camp",
            "to_",
            "to_the",
            "top_of_the_hill",
            "to_the_docks",
            "",
        ] {
            assert_eq!(meant(label), [], "{label}");
        }
    }

    #[test]
    fn a_way_goes_by_what_the_server_told_over_what_a_map_says() {
        let mut atlas = Atlas::default();
        assert_eq!(atlas.way(1, 1, &BTreeSet::new()), Some(vec![]));
        assert_eq!(atlas.way(1, 2, &BTreeSet::new()), None);
        for (zone, to) in [(1, 5), (5, 4)] {
            let ways = BTreeSet::from([vec![(0, to)]]);
            let labels = Labels {
                ways,
                unread: true,
                ..Labels::default()
            };
            atlas.labelled.insert(zone, labels);
        }
        atlas.told = BTreeMap::from([(2, BTreeSet::from([1, 3])), (3, BTreeSet::from([4]))]);
        let way =
            |atlas: &Atlas, shut: &[(u16, u16)]| atlas.way(1, 4, &shut.iter().copied().collect());
        // By the maps, and by the way back into the zone a line came from.
        assert_eq!(way(&atlas, &[]), Some(vec![5, 4]));
        assert_eq!(way(&atlas, &[(1, 5)]), Some(vec![2, 3, 4]));
        assert_eq!(way(&atlas, &[(1, 5), (3, 4)]), None);
        // The server's list is all there is to a zone once it has given it.
        atlas.tell(1, [2, 1]);
        assert_eq!(way(&atlas, &[]), Some(vec![2, 3, 4]));
        atlas.tell(3, [2]);
        assert_eq!(way(&atlas, &[]), None);
        // Another world's server says other things; the maps are the same.
        atlas.forget();
        assert_eq!(way(&atlas, &[]), Some(vec![5, 4]));
    }

    /// What the installed maps say of some zones, as the maps write it, with
    /// nothing told by a server.
    fn maps(labels: &[(&str, &[&str])]) -> Atlas {
        let mut atlas = Atlas::default();
        for (zone, labels) in labels {
            atlas.label(number(zone), labels.iter().copied());
        }
        atlas
    }

    /// The zones of the best way, by their short names.
    fn through(atlas: &Atlas, from: &str, to: &str) -> Option<Vec<&'static str>> {
        let way = atlas.way(number(from), number(to), &BTreeSet::new())?;
        Some(
            way.iter()
                .map(|zone| zones::short_name(u32::from(*zone)).unwrap())
                .collect(),
        )
    }

    /// Two lands, and a harbour between them whose map also names the ports
    /// and portals that lead there. The Eastern Plains' map names no ways, and
    /// one of Highpass Hold's gives its wood another name.
    const LANDS: [(&str, &[&str]); 11] = [
        ("everfrost", &["to_Blackburrow", "to_Halas"]),
        ("halas", &["to_Everfrost_Peaks"]),
        ("qeytoqrg", &["to_West_Karana", "to_Blackburrow"]),
        ("qey2hh1", &["to_Qeynos_Hills", "to_North_Karana"]),
        ("northkarana", &["to_West_Karana", "to_East_Karana"]),
        ("highpass", &["to_Kithicor_Woods", "to_East_Karana"]),
        ("kithicor", &["to_Highpass_Hold", "to_West_Commonlands"]),
        ("commons", &["to_Kithicor_Forest"]),
        ("erudnext", &["to_Toxxulia_Forest", "to_Erudin_Docks"]),
        (
            "timorous",
            &["to_Halas", "to_Erudin", "to_East_Karana", "to_Butcherblock"],
        ),
        ("lakerathe", &["to_The_Arena"]),
    ];

    #[test]
    fn a_port_or_portal_that_only_one_map_names_is_no_way_to_walk() {
        let mut atlas = maps(&LANDS);
        assert_eq!(through(&atlas, "qeytoqrg", "timorous"), None);
        assert_eq!(through(&atlas, "qeytoqrg", "erudnext"), None);
        assert_eq!(through(&atlas, "timorous", "halas"), None);
        assert_eq!(
            through(&atlas, "halas", "commons").unwrap(),
            [
                "everfrost",
                "blackburrow",
                "qeytoqrg",
                "qey2hh1",
                "northkarana",
                "eastkarana",
                "highpass",
                "kithicor",
                "commons"
            ]
        );
        // Nor is there one back over a line that the zone's own map leaves out.
        atlas.tell(number("timorous"), [number("halas")]);
        assert_eq!(through(&atlas, "timorous", "halas").unwrap().len(), 1);
        assert_eq!(through(&atlas, "halas", "timorous"), None);
    }

    #[test]
    fn a_ship_or_book_that_a_map_notes_is_no_way_to_walk() {
        let atlas = maps(&[
            (
                "qeynos",
                &["to_Erud`s_Crossing_(Translocator_Sedina)", "to_Aquaduct"],
            ),
            (
                "erudsxing",
                &[
                    "to_Erudin",
                    "to_South_Qeynos",
                    "to_Erudin_&_Freeport_(boat)",
                ],
            ),
            (
                "butcher",
                &["to_Timorous_Deep", "to_Timorous_Deep_(Translocator_Gethia)"],
            ),
            ("everfrost", &["to_The_Plane_of_Knowledge_(Click_Book)"]),
            ("qcat", &["to_South_Qeynos_(Docks)"]),
        ]);
        for (from, to, walked) in [
            ("qeynos", "erudsxing", false),
            ("erudsxing", "qeynos", false),
            ("erudsxing", "erudnext", false),
            ("erudnext", "erudsxing", false),
            ("butcher", "timorous", false),
            ("everfrost", "poknowledge", false),
            // This note says where the way is, not how to take it.
            ("qcat", "qeynos", true),
            ("qeynos", "qcat", true),
        ] {
            let way = through(&atlas, from, to);
            assert_eq!(way.is_some(), walked, "{from} to {to}: {way:?}");
        }
    }

    #[test]
    fn a_name_that_zones_share_means_the_one_that_leads_back() {
        let mut atlas = maps(&LANDS);
        // Another zone is called the Arena too, and neither one's map is read.
        assert!(through(&atlas, "lakerathe", "arena").is_some());
        let other = meant("to_The_Arena")
            .into_iter()
            .find(|zone| *zone != number("arena"))
            .unwrap();
        let reach = |atlas: &Atlas| {
            let ways = atlas.ways(number("lakerathe"), &BTreeSet::new());
            [number("arena"), other].map(|zone| ways.reach(zone))
        };
        assert_eq!(reach(&atlas), [true, true]);
        atlas.label(number("arena"), ["to_Lake_Rathetear"]);
        assert_eq!(reach(&atlas), [true, false]);
        // Any of Neriak's quarters, but only one has the way back.
        let neriak = maps(&[
            ("nektulos", &["To_Neriak"]),
            ("neriaka", &["to_Nektulos_Forest", "to_Neriak_Commons"]),
            ("neriakb", &["to_Neriak_Foreign_Quarter"]),
        ]);
        let ways = neriak.ways(number("nektulos"), &BTreeSet::new());
        assert_eq!(ways.to(number("neriaka")).unwrap().len(), 1);
        assert_eq!(ways.to(number("neriakb")).unwrap().len(), 2);
        // A server that lists no way out of a zone leaves it to the map.
        atlas.tell(number("arena"), []);
        atlas.read("arena: \n");
        assert!(through(&atlas, "arena", "lakerathe").is_some());
    }

    #[test]
    fn no_way_leads_through_a_zone_that_is_not_installed() {
        let mut atlas = Atlas::default();
        let installed = ["halas", "blackburrow", "qeytoqrg"].map(number);
        atlas.take_labels(maps(&LANDS), installed.into());
        assert_eq!(through(&atlas, "halas", "qeytoqrg"), None);
        assert_eq!(through(&atlas, "blackburrow", "everfrost"), None);
        assert_eq!(
            through(&atlas, "blackburrow", "qeytoqrg"),
            Some(vec!["qeytoqrg"])
        );
        assert!(atlas.installed(number("halas")) && !atlas.installed(number("everfrost")));
    }

    #[test]
    fn one_search_finds_the_way_to_every_zone_there_is_one_to() {
        let mut atlas = Atlas::default();
        atlas.tell(1, [2, 3]);
        atlas.tell(2, [4]);
        atlas.tell(5, [6]);
        let ways = atlas.ways(1, &BTreeSet::new());
        for (zone, way) in [
            (1, Some(vec![])),
            (3, Some(vec![3])),
            (4, Some(vec![2, 4])),
            (5, None),
            (6, None),
        ] {
            assert_eq!(ways.to(zone), way, "{zone}");
            assert_eq!(ways.reach(zone), way.is_some(), "{zone}");
        }
        assert!(!atlas.ways(1, &BTreeSet::from([(1, 2)])).reach(4));
    }

    #[test]
    fn a_zone_is_found_by_the_words_players_use_for_it() {
        for (typed, zone) in [
            ("", "qeynos"),
            ("west free", "freportw"),
            ("The West Freeport", "freportw"),
            ("north karana", "northkarana"),
            ("northern pl", "northkarana"),
            ("east commons", "ecommons"),
            ("akanon", "akanon"),
            ("Ak'A", "akanon"),
            ("gfay", "gfaydark"),
            ("freportw", "freportw"),
        ] {
            assert!(may_name(typed, number(zone)), "{typed}: {zone}");
        }
        for (typed, zone) in [
            ("west free", "freporte"),
            ("east karana", "northkarana"),
            ("reeport", "freportw"),
            ("faydark x", "gfaydark"),
        ] {
            assert!(!may_name(typed, number(zone)), "{typed}: {zone}");
        }
    }

    #[test]
    fn what_the_server_told_is_kept_for_a_later_run() {
        let mut atlas = Atlas::default();
        atlas.tell(number("qeynos"), [number("qeynos2"), number("qcat")]);
        atlas.tell(number("qcat"), []);
        // A zone no table names keeps its number.
        atlas.tell(number("qeynos2"), [900]);
        let text = atlas.text();
        assert_eq!(text, "qeynos: qeynos2 qcat\nqeynos2: 900\n");
        let mut later = Atlas::default();
        later.tell(number("qcat"), [number("qeynos")]);
        later.read(&format!("# zones\nno zone\nnowhere: qeynos\n{text}"));
        assert_eq!(
            later.told,
            BTreeMap::from([
                (number("qcat"), BTreeSet::from([number("qeynos")])),
                (number("qeynos2"), BTreeSet::from([900])),
                (
                    number("qeynos"),
                    BTreeSet::from([number("qeynos2"), number("qcat")])
                ),
            ])
        );
    }
}

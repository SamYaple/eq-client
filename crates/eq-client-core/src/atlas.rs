//! Which zones lead to which, for a way from one zone to another.
//!
//! The server lists the lines of the zone the player is in and no others. So
//! what it has said of each zone visited is kept, and the zones not seen yet
//! are filled in from the labels of the installed maps ("to North Karana") and
//! from the ways into them that are known. A zone the server has told of is
//! taken at its word, so a wrong guess costs a new way and nothing more.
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
/// The fewest letters that stand for a longer word: "commons" and
/// "commonlands" share as many.
const STEM: usize = 5;

/// What is known of the ways between the zones of one world.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Atlas {
    /// The zones each zone visited leads to, as the server last listed them.
    told: BTreeMap<u16, BTreeSet<u16>>,
    /// The zones each zone's installed map names a way to.
    labelled: BTreeMap<u16, BTreeSet<u16>>,
}

impl Atlas {
    /// The server's own list of the zones `zone` leads to.
    pub fn tell(&mut self, zone: u16, leads: impl IntoIterator<Item = u16>) {
        let leads = leads.into_iter().filter(|to| *to != zone).collect();
        self.told.insert(zone, leads);
    }

    /// Drops what the server told, for another world's; the maps hold for all.
    pub fn forget(&mut self) {
        self.told.clear();
    }

    /// The labels of the installed map of `zone`.
    pub fn label<'a>(&mut self, zone: u16, labels: impl IntoIterator<Item = &'a str>) {
        let leads = labels
            .into_iter()
            .flat_map(labelled)
            .filter(|to| *to != zone);
        self.labelled.entry(zone).or_default().extend(leads);
    }

    /// Takes over the maps' labels that `read` was given.
    pub fn take_labels(&mut self, read: Self) {
        self.labelled = read.labelled;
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
            {
                let leads = leads.split_whitespace().filter_map(number).collect();
                self.told.entry(zone).or_insert(leads);
            }
        }
    }

    /// The zones to go through from `from` to `to`, `to` last, taking none of
    /// the crossings in `shut`. Empty where they are the same zone, and None
    /// where no known way leads there.
    #[must_use]
    pub fn way(&self, from: u16, to: u16, shut: &BTreeSet<(u16, u16)>) -> Option<Vec<u16>> {
        let mut best: BTreeMap<u16, (u32, u16)> = BTreeMap::from([(from, (0, from))]);
        let mut next = BinaryHeap::from([Reverse((0, from))]);
        while let Some(Reverse((cost, zone))) = next.pop() {
            if zone == to {
                let back = |zone: &u16| Some(best[zone].1).filter(|before| before != zone);
                let mut way: Vec<u16> = std::iter::successors(Some(to), back).collect();
                way.pop();
                way.reverse();
                return Some(way);
            }
            if best[&zone].0 < cost {
                continue;
            }
            for (lead, crossing) in self.leads(zone) {
                let cost = cost + crossing;
                if !shut.contains(&(zone, lead)) && best.get(&lead).is_none_or(|b| cost < b.0) {
                    best.insert(lead, (cost, zone));
                    next.push(Reverse((cost, lead)));
                }
            }
        }
        None
    }

    /// The zones `zone` is known or thought to lead to, with what each
    /// crossing costs.
    fn leads(&self, zone: u16) -> BTreeMap<u16, u32> {
        if let Some(told) = self.told.get(&zone) {
            return told.iter().map(|to| (*to, TOLD)).collect();
        }
        // Most lines have one back beside where they land.
        let back = self
            .told
            .iter()
            .chain(&self.labelled)
            .filter(|(_, leads)| leads.contains(&zone))
            .map(|(from, _)| (*from, BACK));
        let labelled = self.labelled.get(&zone).into_iter().flatten();
        back.chain(labelled.map(|to| (*to, LABELLED))).collect()
    }
}

/// The zones a map's label says a way leads to: none for a label that names
/// something else, and more than one where a name says too little to tell a
/// zone from its remake.
#[must_use]
pub fn labelled(label: &str) -> Vec<u16> {
    let Some(name) = label
        .split_at_checked(3)
        .filter(|(to, _)| to.eq_ignore_ascii_case("to_") || to.eq_ignore_ascii_case("to "))
        .map(|(_, name)| name)
    else {
        return Vec::new();
    };
    if let Some(number) = zones::number(name.trim()) {
        return vec![number];
    }
    let named = words(name);
    if named.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(usize, u16)> = Vec::new();
    for number in 0..NUMBERS {
        let Some(long) = zones::short_name(number).and_then(zones::long_name) else {
            continue;
        };
        let zone = words(long);
        let matches = named
            .iter()
            .all(|word| zone.iter().any(|other| same(word, other)));
        if matches && let Ok(number) = u16::try_from(number) {
            found.push((zone.len(), number));
        }
    }
    // The name with the fewest words the label leaves out.
    let least = found.iter().map(|(words, _)| *words).min();
    found
        .into_iter()
        .filter(|(words, _)| Some(*words) == least)
        .map(|(_, number)| number)
        .collect()
}

/// The words of a zone's name that tell it from others.
fn words(name: &str) -> Vec<String> {
    name.replace(['\'', '`'], "")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .map(|word| match word.strip_suffix("ern") {
            Some(way @ ("north" | "south" | "east" | "west")) => way.to_owned(),
            _ => word,
        })
        .filter(|word| !word.is_empty() && !FILLER.contains(&word.as_str()))
        .collect()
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
                labelled(label).contains(&number(zone)),
                "{label}: {:?}",
                labelled(label)
            );
            assert!(labelled(label).len() <= 2, "{label}: {:?}", labelled(label));
        }
        for label in [
            "Orc_Camp",
            "to_",
            "to_the",
            "top_of_the_hill",
            "to_the_docks",
            "",
        ] {
            assert_eq!(labelled(label), [], "{label}");
        }
    }

    #[test]
    fn a_way_goes_by_what_the_server_told_over_what_a_map_says() {
        let mut atlas = Atlas::default();
        atlas.label(1, []);
        assert_eq!(atlas.way(1, 1, &BTreeSet::new()), Some(vec![]));
        assert_eq!(atlas.way(1, 2, &BTreeSet::new()), None);
        atlas.labelled = BTreeMap::from([(1, BTreeSet::from([5])), (5, BTreeSet::from([4]))]);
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
        atlas.tell(3, []);
        assert_eq!(way(&atlas, &[]), None);
        // Another world's server says other things; the maps are the same.
        atlas.forget();
        assert_eq!(way(&atlas, &[]), Some(vec![5, 4]));
    }

    #[test]
    fn what_the_server_told_is_kept_for_a_later_run() {
        let mut atlas = Atlas::default();
        atlas.tell(number("qeynos"), [number("qeynos2"), number("qcat")]);
        atlas.tell(number("qcat"), []);
        // A zone no table names keeps its number.
        atlas.tell(number("qeynos2"), [900]);
        let text = atlas.text();
        assert_eq!(text, "qeynos: qeynos2 qcat\nqeynos2: 900\nqcat: \n");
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

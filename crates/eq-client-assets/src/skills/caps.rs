//! The most of a skill each class counts at each level, by the installed
//! program's own table: a server may allow more, as `EQEmu` does.
use std::path::Path;

/// Where the Titanium program keeps the caps: a number for each level from 1
/// to 70, for each skill, for each class (0x44a47b).
const TABLE: u32 = 0x0069_1dcc;
const CLASSES: usize = 16;
const SKILLS: usize = 100;
const LEVELS: usize = 70;
const NUMBER: usize = 4;

/// The installed Titanium program's caps, read from its eqgame.exe.
#[derive(Clone, Debug)]
pub struct SkillCaps(Vec<u16>);

impl SkillCaps {
    /// None where the program doesn't hold plausible ones there: another
    /// client, or another build.
    #[must_use]
    pub fn read(eq_directory: &Path) -> Option<Self> {
        Self::from_pe(&std::fs::read(eq_directory.join("eqgame.exe")).ok()?)
    }

    fn from_pe(bytes: &[u8]) -> Option<Self> {
        // The program counts classes from 1 and levels from 1.
        let first = u32::try_from((SKILLS * LEVELS + 1) * NUMBER).ok()?;
        let length = CLASSES * SKILLS * LEVELS * NUMBER;
        let caps = crate::pe::data(bytes, TABLE + first, length)?
            .as_chunks::<NUMBER>()
            .0
            .iter()
            .map(|cap| u16::try_from(u32::from_le_bytes(*cap)).ok())
            .collect::<Option<_>>()?;
        Self::plausible(caps)
    }

    fn plausible(caps: Vec<u16>) -> Option<Self> {
        let rows = caps.as_chunks::<LEVELS>().0;
        (rows.iter().all(|row| row.is_sorted()) && caps.iter().any(|cap| *cap > 0))
            .then_some(Self(caps))
    }

    /// The cap of `skill` for a class at a level, None outside the table.
    #[must_use]
    pub fn cap(&self, class: u32, skill: u32, level: u8) -> Option<u16> {
        let place = |value: u32, first: u32, count: usize| {
            let place = usize::try_from(value.checked_sub(first)?).ok()?;
            (place < count).then_some(place)
        };
        let class = place(class, 1, CLASSES)?;
        let skill = place(skill, 0, SKILLS)?;
        let level = place(u32::from(level), 1, LEVELS)?;
        self.0
            .get((class * SKILLS + skill) * LEVELS + level)
            .copied()
    }

    /// Caps by a rule of a class, a skill and a level.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn testing(cap: impl Fn(u32, u32, u8) -> u16) -> Self {
        let cap = &cap;
        Self(
            (1..=16)
                .flat_map(|class| {
                    (0..100)
                        .flat_map(move |skill| (1..=70).map(move |level| cap(class, skill, level)))
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_caps_are_read_from_the_program_and_checked() {
        let rule =
            |class, skill, level| u16::try_from(class * 3 + skill * 2).unwrap() + u16::from(level);
        let table: Vec<u8> = SkillCaps::testing(rule)
            .0
            .iter()
            .flat_map(|cap| u32::from(*cap).to_le_bytes())
            .collect();
        // Class 1's first level, by the program's own sum.
        let rva = 0x0009_1dcc + (100 * 70 + 1) * 4;
        let image = |table: &[u8]| crate::pe::tests::image(rva, table);
        let caps = SkillCaps::from_pe(&image(&table)).unwrap();
        for (class, skill, level) in [(1, 0, 1), (9, 28, 21), (9, 28, 70), (16, 99, 70)] {
            assert_eq!(
                caps.cap(class, skill, level),
                Some(rule(class, skill, level)),
                "{class} {skill} {level}"
            );
        }
        for (class, skill, level) in [(0, 0, 1), (17, 0, 1), (1, 100, 1), (1, 0, 0), (1, 0, 71)] {
            assert_eq!(caps.cap(class, skill, level), None);
        }
        // Numbers that fall with the level, too large ones, none at all and a
        // file cut short mean this isn't the table.
        for value in [0_u32, 70_000] {
            let mut wrong = table.clone();
            wrong[8..12].copy_from_slice(&value.to_le_bytes());
            assert!(SkillCaps::from_pe(&image(&wrong)).is_none(), "{value}");
        }
        assert!(SkillCaps::from_pe(&image(&vec![0; table.len()])).is_none());
        assert!(SkillCaps::from_pe(&image(&table[4..])).is_none());
    }
}

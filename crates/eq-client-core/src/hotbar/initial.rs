//! Initial bindings are independent of learned skill values and manual ability choices.
use super::{Binding, Hotbar, PAGES, Pages, SLOTS};

impl Pages {
    /// Whether this program has a verified character-specific first-run rule.
    #[must_use]
    pub const fn uses_character_defaults(dialect: crate::GameDialect) -> bool {
        crate::generations::dialect(dialect).seeds_character_hotbar
    }

    /// A new character's bindings once its profile identity is available.
    /// Existing saved or imported pages must take precedence. Other programs
    /// retain this client's general defaults; their first-run rules are unread.
    #[must_use]
    pub fn for_character(
        dialect: crate::GameDialect,
        class: Option<u8>,
        race: u32,
    ) -> Option<Self> {
        if !Self::uses_character_defaults(dialect) {
            return Some(Self::default());
        }
        let class = class.filter(|class| (1..=16).contains(class))?;
        if race == 0 {
            return None;
        }
        let mut pages = Self([Hotbar([None; SLOTS]); PAGES]);
        let first = &mut pages.0[0].0;
        first[0] = Some(Binding::Attack);
        first[8] = Some(Binding::Sit);
        first[9] = Some(Binding::Find);
        for &(slot, code) in class_buttons(class) {
            first[slot - 1] = Binding::official(code);
        }
        // Racial entries overwrite the class's slot, rather than choosing a free one.
        for &(slot, code) in race_buttons(race) {
            first[slot - 1] = Binding::official(code);
        }
        Some(pages)
    }
}

fn class_buttons(class: u8) -> &'static [(usize, &'static str)] {
    match class {
        1 => &[(2, "J10"), (3, "J73"), (4, "J30"), (6, "B1")],
        3 => &[(2, "J10"), (3, "J73"), (5, "J107"), (6, "B1")],
        4 => &[(3, "J73"), (4, "J53"), (6, "B1")],
        5 => &[(2, "J10"), (3, "J73"), (5, "J105"), (6, "B1")],
        7 => &[(3, "J30"), (5, "J32"), (6, "B1")],
        8 => &[(2, "J10"), (3, "H0"), (4, "H1"), (5, "J73")],
        9 => &[(6, "B1"), (7, "J42")],
        15 => &[(6, "B1")],
        16 => &[(4, "J30"), (6, "B1")],
        // The original's window shortcut in slot 6 has no supported binding.
        2 | 6 | 10..=14 => &[(3, "H0"), (4, "H1"), (5, "H2")],
        _ => &[],
    }
}

fn race_buttons(race: u32) -> &'static [(usize, &'static str)] {
    match race {
        4 | 128 => &[(7, "J27")],
        6 => &[(7, "J29")],
        11 => &[(7, "J42"), (8, "J29")],
        130 => &[(7, "J42")],
        _ => &[],
    }
}

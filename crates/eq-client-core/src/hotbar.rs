//! A hotbar page's ten slots and what each is bound to. [`Pages`] keeps all
//! ten pages of the first bar. A file keeps them per
//! character, one `slot_<n> = <binding>` line each, so a file from an older
//! client still reads. A character with no file of their own starts from
//! the official client's hotbuttons where this client knows their kinds, or
//! else from the client's defaults.
use crate::disciplines::Discipline;
use crate::{abilities::Ability, inventory::InventorySlot, knights::KnightAbility};
use std::fmt::Write as _;
mod initial;
mod pages;
pub use pages::{HEADER as PAGES_HEADER, PAGES, Pages};

/// The first line of a hotbar file.
pub const HEADER: &str = "# eq-client hotbar v1";

/// How many slots the hotbar has.
pub const SLOTS: usize = 10;

/// What a slot does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    /// Casts the spell in this gem, from 0.
    Gem(u8),
    /// Uses the item in this slot, while it is still this item.
    Item {
        /// Where the item is carried.
        slot: InventorySlot,
        /// The item's ID.
        id: u32,
    },
    /// Sits down.
    Sit,
    /// Stands up.
    Stand,
    /// Uses this ability.
    Ability(Ability),
    /// Uses the knight class ability.
    KnightAbility(KnightAbility),
    /// Uses the discipline with this spell, as the Combat Abilities
    /// window's hotbuttons do (Titanium 0x51415b, read R48 c).
    Discipline(u32),
    /// Turns melee auto-attack on or off, as the Actions window's Melee
    /// Attack does.
    Attack,
    /// Fires or throws once, as the Actions window's Ranged Attack does.
    RangedAttack,
    /// The original Find window shortcut, retained visibly but unavailable.
    Find,
    /// Camps, as the Actions window's Camp does.
    Camp,
    /// Invites the target into the player's group.
    Invite,
    /// Follows a targeted group member or NPC on foot.
    Follow,
    /// Accepts the group invitation currently waiting for the player.
    AcceptGroup,
    /// Leaves the group, or disbands it as its leader, which with an
    /// invitation waiting declines it.
    Disband,
    /// Runs the named social with this ID in the current character profile.
    Social(u32),
    /// A saved script file in this character's hotbar file registry.
    Script(u32),
}

impl Binding {
    /// A supported native shortcut code; unknown kinds stay unsupported.
    fn official(code: &str) -> Option<Self> {
        if let Some(gem) = code.strip_prefix('H') {
            gem.parse::<u8>().ok().filter(|gem| *gem < 8).map(Self::Gem)
        } else if let Some(skill) = code.strip_prefix('J') {
            match skill.parse().ok()? {
                105 => Some(Self::KnightAbility(KnightAbility::HarmTouch)),
                107 => Some(Self::KnightAbility(KnightAbility::LayOnHands)),
                skill => Ability::from_skill(skill).map(Self::Ability),
            }
        } else {
            match code {
                "B0" => Some(Self::Attack),
                "B1" => Some(Self::RangedAttack),
                "G4" => Some(Self::Sit),
                "G12" => Some(Self::Find),
                _ => None,
            }
        }
    }

    /// The words a file keeps it as.
    fn words(self) -> String {
        match self {
            Self::Gem(gem) => format!("gem {}", u16::from(gem) + 1),
            Self::Item { slot, id } => format!("item {} {id}", slot.0),
            Self::Sit => "sit".to_owned(),
            Self::Stand => "stand".to_owned(),
            Self::Ability(ability) => format!("ability {}", ability.skill()),
            Self::KnightAbility(ability) => format!("knight {}", ability.key()),
            Self::Discipline(spell) => format!("discipline {spell}"),
            Self::Attack => "attack".to_owned(),
            Self::RangedAttack => "ranged".to_owned(),
            Self::Find => "find".to_owned(),
            Self::Camp => "camp".to_owned(),
            Self::Invite => "invite".to_owned(),
            Self::Follow => "follow".to_owned(),
            Self::AcceptGroup => "acceptgroup".to_owned(),
            Self::Disband => "disband".to_owned(),
            Self::Social(id) => format!("social {id}"),
            Self::Script(id) => format!("script {id}"),
        }
    }

    /// The binding a file's words say; None for words it cannot read.
    fn parse(words: &str) -> Option<Self> {
        let parts: Vec<&str> = words.split_whitespace().collect();
        Some(match parts[..] {
            ["gem", gem] => {
                Self::Gem(gem.parse::<u8>().ok().filter(|gem| (1..=8).contains(gem))? - 1)
            }
            ["item", slot, id] => Self::Item {
                slot: InventorySlot(slot.parse().ok()?),
                id: id.parse().ok()?,
            },
            ["sit"] => Self::Sit,
            ["stand"] => Self::Stand,
            ["ability", skill] => Self::Ability(Ability::from_skill(skill.parse().ok()?)?),
            ["knight", name] => Self::KnightAbility(KnightAbility::named(name)?),
            // A spell, or the name an older file kept a Warrior's two by.
            ["discipline", spell] => Self::Discipline(
                spell
                    .parse::<u32>()
                    .ok()
                    .or_else(|| Discipline::named(spell).map(Discipline::spell))
                    .filter(|spell| *spell != 0)?,
            ),
            ["attack"] => Self::Attack,
            ["ranged"] => Self::RangedAttack,
            ["find"] => Self::Find,
            ["camp"] => Self::Camp,
            ["invite"] => Self::Invite,
            ["follow"] => Self::Follow,
            ["acceptgroup"] => Self::AcceptGroup,
            ["disband"] => Self::Disband,
            ["social", id] => Self::Social(id.parse::<u32>().ok().filter(|id| *id != 0)?),
            ["script", id] => Self::Script(id.parse::<u32>().ok().filter(|id| *id != 0)?),
            _ => return None,
        })
    }
}

/// The hotbar's slots, from the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotbar(pub [Option<Binding>; SLOTS]);

impl Default for Hotbar {
    /// The client's defaults: the eight gems, then sit and stand.
    fn default() -> Self {
        Self(std::array::from_fn(|index| {
            Some(match index {
                8 => Binding::Sit,
                9 => Binding::Stand,
                _ => Binding::Gem(u8::try_from(index).unwrap_or_default()),
            })
        }))
    }
}

impl Hotbar {
    /// The slots a file's text holds, over these defaults: `none` empties a
    /// slot, and a line it cannot read keeps the default.
    #[must_use]
    pub fn read(text: &str, defaults: Self) -> Self {
        let mut hotbar = defaults;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let Some(index) = key
                .trim()
                .strip_prefix("slot_")
                .and_then(|number| number.parse::<usize>().ok())
                .and_then(|number| number.checked_sub(1))
                .filter(|index| *index < SLOTS)
            else {
                continue;
            };
            let value = value.trim();
            if value == "none" {
                hotbar.0[index] = None;
            } else if let Some(binding) = Binding::parse(value) {
                hotbar.0[index] = Some(binding);
            }
        }
        hotbar
    }

    /// The text a file keeps: the header, then every slot.
    #[must_use]
    pub fn text(&self) -> String {
        let mut text = format!("{HEADER}\n");
        for (index, binding) in self.0.iter().enumerate() {
            let words = binding.map_or_else(|| "none".to_owned(), Binding::words);
            // Writing to a String cannot fail.
            let _ = writeln!(text, "slot_{} = {words}", index + 1);
        }
        text
    }

    /// The official client's first page of hotbuttons, by button from 1,
    /// as far as this client knows their kinds: gems, direct skills and
    /// knight abilities, melee/ranged attack, Sit and unavailable Find.
    /// Other codes leave their slots empty. None when no entries were supplied.
    /// Socials require the character-specific resolver in [`Pages`].
    #[must_use]
    pub fn official(buttons: &[(u8, String)]) -> Option<Self> {
        if buttons.is_empty() {
            return None;
        }
        let mut hotbar = Self([None; SLOTS]);
        for (button, code) in buttons {
            let Some(index) = usize::from(*button)
                .checked_sub(1)
                .filter(|index| *index < SLOTS)
            else {
                continue;
            };
            // The ini is read lossily, so a code may start with any character.
            hotbar.0[index] = Binding::official(code);
        }
        Some(hotbar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hotbar_keeps_to_its_file_and_old_files_still_read() {
        let mut hotbar = Hotbar::default();
        hotbar.0[2] = None;
        hotbar.0[3] = Some(Binding::Ability(Ability::Kick));
        hotbar.0[5] = Some(Binding::RangedAttack);
        hotbar.0[6] = Some(Binding::KnightAbility(KnightAbility::LayOnHands));
        hotbar.0[7] = Some(Binding::Discipline(Discipline::Defensive.spell()));
        hotbar.0[8] = Some(Binding::Social(42));
        hotbar.0[4] = Some(Binding::Item {
            slot: InventorySlot(23),
            id: 13027,
        });
        let text = hotbar.text();
        assert!(text.starts_with(HEADER));
        assert!(text.contains("slot_3 = none\n"));
        assert!(text.contains("slot_4 = ability 30\n"));
        assert!(text.contains("slot_5 = item 23 13027\n"));
        assert!(text.contains("slot_6 = ranged\n"));
        assert!(text.contains("slot_7 = knight layonhands\n"));
        assert!(text.contains("slot_8 = discipline 4499\n"));
        assert!(text.contains("slot_9 = social 42\n"));
        assert!(text.contains("slot_1 = gem 1\n") && text.contains("slot_10 = stand\n"));
        assert_eq!(Hotbar::read(&text, Hotbar::default()), hotbar);
        // An older file's Warrior discipline by name reads as its spell.
        let older = text.replace("discipline 4499", "discipline defensive");
        assert_eq!(Hotbar::read(&older, Hotbar::default()), hotbar);
        // Unknown slots, kinds and numbers keep the defaults.
        let odd =
            "slot_0 = sit\nslot_11 = sit\nslot_2 = gem 9\nslot_6 = ability 999\nslot_7 = dance\n";
        assert_eq!(Hotbar::read(odd, Hotbar::default()), Hotbar::default());
    }

    #[test]
    fn the_actions_windows_buttons_keep_to_a_file_by_name() {
        let mut hotbar = Hotbar([None; SLOTS]);
        let kinds = [
            Binding::Attack,
            Binding::Camp,
            Binding::Invite,
            Binding::Follow,
            Binding::Disband,
            Binding::AcceptGroup,
        ];
        for (slot, binding) in hotbar.0.iter_mut().zip(kinds) {
            *slot = Some(binding);
        }
        let text = hotbar.text();
        for line in [
            "slot_1 = attack\n",
            "slot_2 = camp\n",
            "slot_3 = invite\n",
            "slot_4 = follow\n",
            "slot_5 = disband\n",
            "slot_6 = acceptgroup\n",
        ] {
            assert!(text.contains(line), "{text}");
        }
        assert_eq!(Hotbar::read(&text, Hotbar::default()), hotbar);
    }

    #[test]
    fn the_official_hotbuttons_seed_the_kinds_this_client_knows() {
        let buttons = [
            (1, "H0".to_owned()),
            (2, "H7".to_owned()),
            (3, "J29".to_owned()),
            (4, "E12".to_owned()),
            (5, "H8".to_owned()),
            (11, "H1".to_owned()),
        ];
        let hotbar = Hotbar::official(&buttons).unwrap();
        assert_eq!(hotbar.0[0], Some(Binding::Gem(0)));
        assert_eq!(hotbar.0[1], Some(Binding::Gem(7)));
        assert_eq!(hotbar.0[2], Some(Binding::Ability(Ability::Hide)));
        // A social, a ninth gem and an empty button leave their slots empty.
        assert_eq!(hotbar.0[3..], [None; 7]);
        assert_eq!(Hotbar::official(&[]), None);
    }

    #[test]
    fn a_corrupt_hotbutton_leaves_its_slot_empty() {
        // A byte the ini reader replaced with U+FFFD, other characters that
        // are more than one byte long, and an empty code.
        let buttons = [
            (1, "\u{FFFD}1".to_owned()),
            (2, "é2".to_owned()),
            (3, "H\u{FFFD}".to_owned()),
            (4, "J€".to_owned()),
            (5, String::new()),
            (6, "H3".to_owned()),
        ];
        let hotbar = Hotbar::official(&buttons).unwrap();
        assert_eq!(hotbar.0[..5], [None; 5]);
        assert_eq!(hotbar.0[5], Some(Binding::Gem(3)));
    }
}

//! What the EQ menu lists, in the original's order and under its names, with
//! the windows only this client has beside them. The one list of its rows:
//! the menu draws them, and a script finds its way to a window by them.
use super::super::WindowId;

/// A row's picture: its cell in the skin's `A_MenuIcons`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Picture {
    Gate = 0,
    Book = 1,
    Wrench = 2,
    Bag = 3,
    Warrior = 5,
    Skills = 6,
    Scroll = 7,
    Spell = 8,
    People = 9,
    Globe = 10,
    /// The last cell, which the original's own menu shows nowhere.
    Eq = 11,
}

/// A row that opens a submenu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Navigation,
    Players,
    Actions,
    Character,
    /// The windows of this client alone.
    Tools,
}

/// A window's row: the window and its name in the menu.
pub(super) type Entry = (WindowId, &'static str);

/// A row of the menu itself.
#[derive(Clone, Copy, Debug)]
pub(super) enum Row {
    Group(Group),
    Window(Picture, Entry),
    /// The line across the menu.
    Line,
    /// Camps, and closes the client once camped.
    CampAndQuit,
}

pub(super) const ROWS: [Row; 13] = [
    Row::Group(Group::Navigation),
    Row::Group(Group::Players),
    Row::Group(Group::Actions),
    Row::Group(Group::Character),
    Row::Window(Picture::Scroll, (WindowId::TaskJournal, "Quest Journal")),
    Row::Window(Picture::Scroll, (WindowId::Story, "Storyline")),
    Row::Window(Picture::Skills, (WindowId::Skills, "Skills")),
    Row::Window(Picture::Bag, (WindowId::Inventory, "Inventory")),
    Row::Window(Picture::Wrench, (WindowId::Options, "Options")),
    Row::Group(Group::Tools),
    Row::Line,
    Row::Window(Picture::Book, (WindowId::Help, "Help")),
    Row::CampAndQuit,
];

impl Group {
    #[cfg(test)]
    pub(super) const ALL: [Self; 5] = [
        Self::Navigation,
        Self::Players,
        Self::Actions,
        Self::Character,
        Self::Tools,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Navigation => "Navigation",
            Self::Players => "Players",
            Self::Actions => "Actions",
            Self::Character => "Character",
            Self::Tools => "Tools",
        }
    }

    /// What a script calls the row that opens it.
    pub(crate) const fn button(self) -> &'static str {
        match self {
            Self::Navigation => "EQM_Navigation",
            Self::Players => "EQM_Players",
            Self::Actions => "EQM_Actions",
            Self::Character => "EQM_Character",
            Self::Tools => "EQM_Tools",
        }
    }

    pub(super) const fn picture(self) -> Picture {
        match self {
            Self::Navigation => Picture::Globe,
            Self::Players => Picture::People,
            Self::Actions => Picture::Spell,
            Self::Character => Picture::Warrior,
            Self::Tools => Picture::Eq,
        }
    }

    pub(super) const fn entries(self) -> &'static [Entry] {
        match self {
            Self::Navigation => &[(WindowId::Map, "Map"), (WindowId::Compass, "Compass")],
            Self::Players => &[
                (WindowId::Group, "Group"),
                (WindowId::Guild, "Guild"),
                (WindowId::Raid, "Raid"),
                (WindowId::RaidOptions, "Raid Options"),
                (WindowId::Friends, "Friends"),
                (WindowId::BazaarSearch, "Bazaar Search"),
            ],
            Self::Actions => &[
                (WindowId::CombatAbilities, "Combat Abilities"),
                (WindowId::Target, "Target"),
                (WindowId::Actions, "Hotbar"),
                (WindowId::Bandolier, "Bandolier"),
                (WindowId::ActionsWindow, "Actions Window"),
            ],
            Self::Character => &[
                (WindowId::Player, "Player Information"),
                (WindowId::PetInfo, "Pet"),
                (WindowId::Spells, "Spell Gems"),
                (WindowId::Spellbook, "Spell Book"),
                (WindowId::AlternateAdvancement, "Alternate Advancement"),
                (WindowId::Effects, "Buffs"),
                (WindowId::ShortEffects, "Short Duration Buffs"),
                (WindowId::Leadership, "Leadership"),
            ],
            Self::Tools => &[
                (WindowId::Scripts, "Scripts"),
                (WindowId::Runbook, "Runbook"),
                (WindowId::MusicPlayer, "Music Player"),
                (WindowId::AdvancedDisplay, "Advanced Options"),
            ],
        }
    }

    /// The submenu that lists a window; None for one the menu itself lists.
    pub(super) fn of(window: WindowId) -> Option<Self> {
        ROWS.iter().find_map(|row| match row {
            Row::Group(group) if group.entries().iter().any(|(id, _)| *id == window) => {
                Some(*group)
            }
            _ => None,
        })
    }
}

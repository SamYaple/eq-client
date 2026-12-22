//! The client fields an expression can read, and the reader a host gives.

use super::{Kind, Value};

/// The spell gems a player has, on every client the project supports.
const GEMS: u8 = 8;
/// The others a group holds besides the player.
const GROUP_PLACES: u8 = 5;
/// The most effects a script can name by place, more than any effects
/// window shows.
const BUFF_PLACES: u8 = 50;
/// The most tasks one offer holds, and more than the journal does.
const TASK_PLACES: u8 = 40;
/// The carried pack slots, numbered from 1 by `pack` and the inventory
/// readings.
pub const PACKS: u8 = 8;
/// The cells a bag window can have, numbered from 1.
pub const BAG_CELLS: u8 = 10;
/// The first carried pack slot's protocol number.
const FIRST_PACK_SLOT: i32 = 22;
/// The protocol number of the first cell of the bag in the first pack slot.
/// Each pack's bag holds the next [`BAG_CELLS`].
const FIRST_BAG_CELL_SLOT: i32 = 251;

/// What reads the fields for a running program: the host that shows the
/// player the same values.
pub trait Observe {
    /// The field as the player sees it now.
    fn read(&self, field: Field) -> Value;

    /// `seen_text("...")`: whether a chat line holding this text, in any
    /// case, arrived after the run's text mark; unknown where the host keeps
    /// no chat.
    fn seen_text(&self, text: &str) -> Value {
        let _ = text;
        Value::Unknown
    }
}

/// Any reader of fields alone, such as a test's closure, sees no chat.
impl<F: Fn(Field) -> Value> Observe for F {
    fn read(&self, field: Field) -> Value {
        self(field)
    }
}

/// A client field an expression can read, by the name a script writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// `melee.state`: what the melee controller is doing.
    MeleeState,
    /// `melee.reason`: why it is in that state.
    MeleeReason,
    /// `melee.target_id`: the spawn it is working on.
    MeleeTarget,
    /// `melee.admission_id`: the admission its target belongs to.
    MeleeAdmission,
    /// `melee.motion_proposed`: whether it proposed movement this frame.
    MeleeProposed,
    /// `melee.facing_owner`: what owns the player's facing.
    MeleeFacing,
    /// `client.ready`: whether the player is in the world.
    Ready,
    /// `zone.name`: the zone's short name.
    Zone,
    /// `player.level`.
    Level,
    /// `player.reported_hp`: hit points as the server reported them.
    ReportedHp,
    /// `player.reported_hp_max`: the reported maximum.
    ReportedHpMax,
    /// `player.mana`.
    Mana,
    /// `player.endurance`.
    Endurance,
    /// `target.selected`: whether a target is selected.
    TargetSelected,
    /// `target.name`.
    TargetName,
    // The player as the HUD, the cast bar, `/loc`, the experience bar and
    // the inventory's purse show them (6.592).
    /// `player.hp_percent`.
    HpPercent,
    /// `player.posture`: standing, sitting and the rest.
    Posture,
    /// `player.casting`: whether the cast bar runs.
    Casting,
    /// `player.stunned`.
    Stunned,
    /// `player.loc_x`, to the nearest whole number.
    LocX,
    /// `player.loc_y`, to the nearest whole number.
    LocY,
    /// `player.loc_z`, to the nearest whole number.
    LocZ,
    /// `player.exp_percent`: the experience bar's fill.
    ExpPercent,
    /// `player.platinum` to `player.copper`: a coin in the purse.
    Coin(Coin),
    // The target as its window and a consider show it.
    /// `target.hp_percent`.
    TargetHpPercent,
    /// `target.con`: the color a consider gave.
    TargetCon,
    /// `target.kind`: player, npc or corpse.
    TargetKind,
    /// `target.distance`: how far the target is from the player, in the
    /// same units as `/loc`, to the nearest whole number.
    TargetDistance,
    /// `target.moving`: whether the target was moving at its last reported
    /// position.
    TargetMoving,
    // The pet as the pet window shows it.
    /// `pet.present`.
    PetPresent,
    /// `pet.name`.
    PetName,
    /// `pet.hp_percent`.
    PetHpPercent,
    // A spell gem as the gem bar shows it, counted from 0 (6.592, O1b).
    /// `gem1.spell` to `gem8.spell`: the spell's name.
    GemSpell(u8),
    /// `gem1.ready` to `gem8.ready`: whether the gem is lit.
    GemReady(u8),
    // The time in Norrath as `/time` tells it.
    /// `time.hour` to `time.year`.
    Time(TimePart),
    // The group window, its others counted from 0 (6.593, O2).
    /// `group.present`: whether the player is in a group.
    GroupPresent,
    /// `group.count`: how many others it holds.
    GroupCount,
    /// `group.member1.name` to `group.member5.name`.
    GroupName(u8),
    /// `group.member1.hp_percent` to `group.member5.hp_percent`.
    GroupHpPercent(u8),
    // The effects window, its icons counted from 0 in the order it draws them.
    /// `buffs.count`: how many icons the effects window draws.
    BuffCount,
    /// `buff1.spell` to `buff50.spell`: an icon's spell name.
    BuffSpell(u8),
    // The last tell the chat window shows. Never logged or reported (O-b).
    /// `chat.last_tell`: the words of the last tell received.
    LastTell,
    /// `chat.last_tell_from`: who sent it.
    LastTellFrom,
    /// `chat.last`: the last line the chat window's All tab shows, on any
    /// channel. Never logged or reported, as the tell fields aren't.
    LastLine,
    // A Filters page row as the Options window shows it (6.494, K3).
    /// `filter.ooc` and the rest: a Filters page row's mode.
    Filter(eq_client_core::filters::FilterCategory),
    /// `packs.title`: the Options pack list heading.
    PackTitle,
    /// `packs.name`: the selected pack or the prompt shown in its place.
    PackName,
    /// `packs.priority`: the active and draft order label.
    PackPriority,
    /// `packs.status`: the result or guidance below the pack selection.
    PackStatus,
    /// `task_offer.count`: how many tasks the NPC's offer holds.
    OfferedCount,
    /// `task_offer.generation`: which of the admission's offers it is.
    OfferedGeneration,
    /// `task_offer1.id` to `task_offer40.duration`: an offered task in the
    /// task window's order.
    Offered(u8, TaskPart),
    /// `journal.count`: how many tasks and quests the journal holds.
    JournalCount,
    /// `journal1.id` and the rest: an entry in the Quest Journal's order.
    Journal(u8, TaskPart),
    // The inventory and bag windows. The places are read by the
    // `item_name(...)` family, whose numbers may be expressions.
    /// `inventory.open`: whether the inventory window is open.
    InventoryOpen,
    /// `cursor.name`: the item on the cursor, empty text without one.
    CursorName,
    /// `cursor.count`: how many the cursor holds, 0 without an item.
    CursorCount,
    /// `item_name(pack)` or `item_name(pack, cell)`: the item there, empty
    /// text for an empty place.
    ItemName(Place),
    /// `item_count(pack)` or `item_count(pack, cell)`: how many are there,
    /// 1 for an item that doesn't stack and 0 for an empty place.
    ItemCount(Place),
    /// `is_bag(pack)`: whether the pack slot holds a bag.
    IsBag(u8),
    /// `bag_size(pack)`: how many cells the bag there has, 0 for no bag.
    BagSize(u8),
    /// `bag_open(pack)`: whether the bag there has its window open.
    BagOpen(u8),
}

/// A carried inventory place by number: a pack slot, counted from 0 in the
/// inventory window's order, and a cell inside the bag there, counted from
/// 0, or none for the pack slot itself. Scripts write both from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The pack slot, 0 to 7.
    pub pack: u8,
    /// The cell inside its bag, 0 to 9, or none for the pack slot.
    pub cell: Option<u8>,
}

impl Place {
    /// The place for 1-based numbers as a script writes them, or what is
    /// out of range.
    ///
    /// # Errors
    /// A pack outside 1 to 8 or a cell outside 1 to 10.
    pub fn numbered(pack: i64, cell: Option<i64>) -> Result<Self, &'static str> {
        let pack = u8::try_from(pack)
            .ok()
            .filter(|pack| (1..=PACKS).contains(pack))
            .ok_or("a pack number runs from 1 to 8")?;
        let cell = cell
            .map(|cell| {
                u8::try_from(cell)
                    .ok()
                    .filter(|cell| (1..=BAG_CELLS).contains(cell))
                    .ok_or("a bag cell number runs from 1 to 10")
            })
            .transpose()?;
        Ok(Self {
            pack: pack - 1,
            cell: cell.map(|cell| cell - 1),
        })
    }

    /// The place's protocol slot number, which `click("slot", ...)` takes:
    /// 22 to 29 for the pack slots, 251 to 330 for their bags' cells.
    #[must_use]
    pub fn slot(self) -> i32 {
        let pack = i32::from(self.pack);
        match self.cell {
            None => FIRST_PACK_SLOT + pack,
            Some(cell) => FIRST_BAG_CELL_SLOT + pack * i32::from(BAG_CELLS) + i32::from(cell),
        }
    }

    /// The pack slot's own protocol number, where the bag holding this
    /// place's cell sits.
    #[must_use]
    pub fn pack_slot(self) -> i32 {
        FIRST_PACK_SLOT + i32::from(self.pack)
    }
}

/// A reading that takes place numbers, which may be expressions:
/// `item_name(1, 5)`, `is_bag(pack)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Query {
    ItemName,
    ItemCount,
    IsBag,
    BagSize,
    BagOpen,
}

impl Query {
    /// The reading a script names, if the name is one.
    pub(super) fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "item_name" => Self::ItemName,
            "item_count" => Self::ItemCount,
            "is_bag" => Self::IsBag,
            "bag_size" => Self::BagSize,
            "bag_open" => Self::BagOpen,
            _ => return None,
        })
    }

    /// How many numbers it takes, fewest and most: a pack, and for an
    /// item a cell in the bag there.
    pub(super) const fn arity(self) -> (usize, usize) {
        match self {
            Self::ItemName | Self::ItemCount => (1, 2),
            Self::IsBag | Self::BagSize | Self::BagOpen => (1, 1),
        }
    }

    pub(super) const fn kind(self) -> Kind {
        match self {
            Self::ItemName => Kind::Text,
            Self::ItemCount | Self::BagSize => Kind::Int,
            Self::IsBag | Self::BagOpen => Kind::Bool,
        }
    }

    /// The field these numbers name, or why they name none.
    pub(super) fn field(self, pack: i64, cell: Option<i64>) -> Result<Field, &'static str> {
        let place = Place::numbered(pack, cell)?;
        Ok(match self {
            Self::ItemName => Field::ItemName(place),
            Self::ItemCount => Field::ItemCount(place),
            Self::IsBag => Field::IsBag(place.pack),
            Self::BagSize => Field::BagSize(place.pack),
            Self::BagOpen => Field::BagOpen(place.pack),
        })
    }
}

/// One part of the time `/time` tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimePart {
    /// `time.hour`, from 0 to 23.
    Hour,
    /// `time.minute`.
    Minute,
    /// `time.day`.
    Day,
    /// `time.month`.
    Month,
    /// `time.year`.
    Year,
}

/// One part of a task in the offers window or the Quest Journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskPart {
    /// `.id`: the task's number, which the task steps take.
    Id,
    /// `.title`.
    Title,
    /// `task_offer1.duration` or `journal1.time_left`: how many seconds it
    /// may take, or has left.
    Seconds,
}

/// A coin in the purse, as the inventory window shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coin {
    /// `player.platinum`.
    Platinum,
    /// `player.gold`.
    Gold,
    /// `player.silver`.
    Silver,
    /// `player.copper`.
    Copper,
}

impl Field {
    /// The field a script names, if the name is one.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "melee.state" => Some(Self::MeleeState),
            "melee.reason" => Some(Self::MeleeReason),
            "melee.target_id" => Some(Self::MeleeTarget),
            "melee.admission_id" => Some(Self::MeleeAdmission),
            "melee.motion_proposed" => Some(Self::MeleeProposed),
            "melee.facing_owner" => Some(Self::MeleeFacing),
            "packs.title" => Some(Self::PackTitle),
            "packs.name" => Some(Self::PackName),
            "packs.priority" => Some(Self::PackPriority),
            "packs.status" => Some(Self::PackStatus),
            "client.ready" => Some(Self::Ready),
            "zone.name" => Some(Self::Zone),
            "player.level" => Some(Self::Level),
            "player.reported_hp" => Some(Self::ReportedHp),
            "player.reported_hp_max" => Some(Self::ReportedHpMax),
            "player.mana" => Some(Self::Mana),
            "player.endurance" => Some(Self::Endurance),
            "target.selected" => Some(Self::TargetSelected),
            "target.name" => Some(Self::TargetName),
            "player.hp_percent" => Some(Self::HpPercent),
            "player.posture" => Some(Self::Posture),
            "player.casting" => Some(Self::Casting),
            "player.stunned" => Some(Self::Stunned),
            "player.loc_x" => Some(Self::LocX),
            "player.loc_y" => Some(Self::LocY),
            "player.loc_z" => Some(Self::LocZ),
            "player.exp_percent" => Some(Self::ExpPercent),
            "player.platinum" => Some(Self::Coin(Coin::Platinum)),
            "player.gold" => Some(Self::Coin(Coin::Gold)),
            "player.silver" => Some(Self::Coin(Coin::Silver)),
            "player.copper" => Some(Self::Coin(Coin::Copper)),
            "target.hp_percent" => Some(Self::TargetHpPercent),
            "target.con" => Some(Self::TargetCon),
            "target.kind" => Some(Self::TargetKind),
            "target.distance" => Some(Self::TargetDistance),
            "target.moving" => Some(Self::TargetMoving),
            "pet.present" => Some(Self::PetPresent),
            "pet.name" => Some(Self::PetName),
            "pet.hp_percent" => Some(Self::PetHpPercent),
            "time.hour" => Some(Self::Time(TimePart::Hour)),
            "time.minute" => Some(Self::Time(TimePart::Minute)),
            "time.day" => Some(Self::Time(TimePart::Day)),
            "time.month" => Some(Self::Time(TimePart::Month)),
            "time.year" => Some(Self::Time(TimePart::Year)),
            "group.present" => Some(Self::GroupPresent),
            "group.count" => Some(Self::GroupCount),
            "buffs.count" => Some(Self::BuffCount),
            "chat.last_tell" => Some(Self::LastTell),
            "chat.last_tell_from" => Some(Self::LastTellFrom),
            "chat.last" => Some(Self::LastLine),
            "inventory.open" => Some(Self::InventoryOpen),
            "cursor.name" => Some(Self::CursorName),
            "cursor.count" => Some(Self::CursorCount),
            "task_offer.count" => Some(Self::OfferedCount),
            "task_offer.generation" => Some(Self::OfferedGeneration),
            "journal.count" => Some(Self::JournalCount),
            _ => Self::filter(name)
                .or_else(|| Self::gem(name))
                .or_else(|| Self::member(name))
                .or_else(|| Self::buff(name))
                .or_else(|| Self::task(name)),
        }
    }

    /// `group.member1.name` to `group.member5.hp_percent`, the group
    /// window's others from the top.
    fn member(name: &str) -> Option<Self> {
        let (place, part) = name.strip_prefix("group.member")?.split_once('.')?;
        let place = numbered(place, GROUP_PLACES)?;
        match part {
            "name" => Some(Self::GroupName(place)),
            "hp_percent" => Some(Self::GroupHpPercent(place)),
            _ => None,
        }
    }

    /// `buff1.spell` to `buff50.spell`, the effects window's icons in the
    /// order it draws them.
    fn buff(name: &str) -> Option<Self> {
        let place = name.strip_prefix("buff")?.strip_suffix(".spell")?;
        numbered(place, BUFF_PLACES).map(Self::BuffSpell)
    }

    /// `task_offer1.id` to `task_offer40.duration`, and `journal1.id` to
    /// `journal40.time_left`, in their windows' order.
    fn task(name: &str) -> Option<Self> {
        let (window, part) = name.split_once('.')?;
        let (field, place, seconds): (fn(u8, TaskPart) -> Self, _, _) =
            if let Some(place) = window.strip_prefix("task_offer") {
                (Self::Offered, place, "duration")
            } else {
                (Self::Journal, window.strip_prefix("journal")?, "time_left")
            };
        let part = match part {
            "id" => TaskPart::Id,
            "title" => TaskPart::Title,
            part if part == seconds => TaskPart::Seconds,
            _ => return None,
        };
        numbered(place, TASK_PLACES).map(|place| field(place, part))
    }

    /// Whether the field reads words someone sent the player. Its value
    /// stays on the player's own screen: no log, report, Runbook export or
    /// gap record carries it.
    #[cfg(test)]
    pub(super) const fn private(self) -> bool {
        matches!(self, Self::LastTell | Self::LastTellFrom | Self::LastLine)
    }

    /// `gem1.spell` to `gem8.ready`, numbered as the gem bar's keys are.
    fn gem(name: &str) -> Option<Self> {
        let (gem, part) = name.strip_prefix("gem")?.split_once('.')?;
        if gem.len() != 1 {
            return None;
        }
        let gem = gem
            .parse::<u8>()
            .ok()
            .filter(|gem| (1..=GEMS).contains(gem))?
            - 1;
        match part {
            "spell" => Some(Self::GemSpell(gem)),
            "ready" => Some(Self::GemReady(gem)),
            _ => None,
        }
    }

    pub(super) const fn kind(self) -> Kind {
        match self {
            Self::Ready
            | Self::MeleeProposed
            | Self::TargetSelected
            | Self::Casting
            | Self::Stunned
            | Self::PetPresent
            | Self::GemReady(_)
            | Self::GroupPresent
            | Self::InventoryOpen
            | Self::TargetMoving
            | Self::IsBag(_)
            | Self::BagOpen(_) => Kind::Bool,
            Self::MeleeState
            | Self::MeleeReason
            | Self::MeleeFacing
            | Self::MeleeAdmission
            | Self::Zone
            | Self::TargetName
            | Self::Posture
            | Self::TargetCon
            | Self::TargetKind
            | Self::PetName
            | Self::GemSpell(_)
            | Self::GroupName(_)
            | Self::BuffSpell(_)
            | Self::LastTell
            | Self::LastTellFrom
            | Self::LastLine
            | Self::Filter(_)
            | Self::PackTitle
            | Self::PackName
            | Self::PackPriority
            | Self::PackStatus
            | Self::CursorName
            | Self::Offered(_, TaskPart::Title)
            | Self::Journal(_, TaskPart::Title)
            | Self::ItemName(_) => Kind::Text,
            Self::MeleeTarget
            | Self::Level
            | Self::ReportedHp
            | Self::ReportedHpMax
            | Self::Mana
            | Self::Endurance
            | Self::HpPercent
            | Self::LocX
            | Self::LocY
            | Self::LocZ
            | Self::ExpPercent
            | Self::Coin(_)
            | Self::TargetHpPercent
            | Self::PetHpPercent
            | Self::Time(_)
            | Self::GroupCount
            | Self::GroupHpPercent(_)
            | Self::BuffCount
            | Self::CursorCount
            | Self::TargetDistance
            | Self::OfferedCount
            | Self::OfferedGeneration
            | Self::Offered(..)
            | Self::JournalCount
            | Self::Journal(..)
            | Self::ItemCount(_)
            | Self::BagSize(_) => Kind::Int,
        }
    }

    /// `filter.ooc` and the rest: a Filters page row by its kind's stable
    /// name. A kind with no row on the page is no field.
    fn filter(name: &str) -> Option<Self> {
        let category =
            eq_client_core::filters::FilterCategory::from_key(name.strip_prefix("filter.")?)?;
        eq_client_core::chat_filters::has_row(category).then_some(Self::Filter(category))
    }
}

/// A place number as a field names it, from 1 to `places`; counted from 0.
fn numbered(place: &str, places: u8) -> Option<u8> {
    if place.starts_with('0') || place.len() > 2 {
        return None;
    }
    place
        .parse::<u8>()
        .ok()
        .filter(|place| (1..=places).contains(place))
        .map(|place| place - 1)
}

#[cfg(test)]
mod tests {
    use super::{Field, Kind};

    #[test]
    fn only_what_a_window_or_typed_command_shows_is_a_field() {
        // No weight, target level or heading (O-a); places are
        // numbered from 1 with no leading zero and end where the windows do.
        for name in [
            "player.weight",
            "target.level",
            "player.heading",
            "gem0.spell",
            "gem9.ready",
            "gem10.spell",
            "gem1.name",
            "gem.ready",
            "group.member0.name",
            "group.member6.name",
            "group.member01.name",
            "group.member1.level",
            "buff0.spell",
            "buff51.spell",
            "buff1.ticks",
            "buffs.spell",
            "task_offer0.id",
            "task_offer41.id",
            "task_offer1.time_left",
            "journal1.duration",
            "journal.id",
            // Swarm pets' deaths have no row on the Filters page.
            "filter.swarm_pet_death",
            "filter.loud",
        ] {
            assert_eq!(Field::parse(name), None, "{name}");
        }
        assert_eq!(Field::parse("gem8.ready"), Some(Field::GemReady(7)));
        assert_eq!(
            Field::parse("group.member5.name"),
            Some(Field::GroupName(4))
        );
        assert_eq!(Field::parse("buff50.spell"), Some(Field::BuffSpell(49)));
    }

    #[test]
    fn a_field_has_the_kind_its_window_shows() {
        for (name, kind) in [
            ("melee.admission_id", Kind::Text),
            ("filter.ooc", Kind::Text),
            ("packs.title", Kind::Text),
            ("packs.name", Kind::Text),
            ("packs.priority", Kind::Text),
            ("packs.status", Kind::Text),
            ("task_offer1.title", Kind::Text),
            ("journal40.title", Kind::Text),
            ("task_offer.generation", Kind::Int),
            ("task_offer40.duration", Kind::Int),
            ("journal1.time_left", Kind::Int),
            ("melee.target_id", Kind::Int),
            ("player.platinum", Kind::Int),
            ("gem1.ready", Kind::Bool),
        ] {
            assert_eq!(Field::parse(name).map(Field::kind), Some(kind), "{name}");
        }
    }

    #[test]
    fn only_the_chat_text_fields_are_private() {
        assert!(Field::LastTell.private() && Field::LastTellFrom.private());
        assert!(Field::LastLine.private());
        assert!(!Field::GroupName(0).private());
    }
}

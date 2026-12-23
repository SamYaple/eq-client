//! Recalculate authoritative movement prerequisites; absence is never a zero load.
//!
//! How one effect's amount is worked out is [`Carried`]'s, as for every other
//! total. It applies the received instrument modifier after level and cap
//! evaluation: Titanium's action handler (`eqgame.exe` 0x414913) stores the
//! modifier on the buff, and its effect cache (0x4102a6) scales the signed
//! magnitude in tenths for supported modifiers through 45, including snares. See
//! [`eq_client_core::buffs::Carried`] for the host projection.
use crate::{
    online::OnlineState,
    outbox::Outbox,
    resources::attributes::{self, Attribute},
};
use bevy::prelude::*;
use eq_client_assets::spells::Effect;
use eq_client_core::{
    ClientCommand, GameDialect,
    buffs::{Carried, total_with},
    world::ClientWorld,
};
use eq_client_core::{
    EqMacFatigueInputs, SpeedInputState, SpeedInputUnavailable as Missing, SpeedInputs,
};
use eq_client_core::{movement::MotionCommand, qol::Fix, stamp::Stamp};

/// The spell effect that roots its target.
const ROOT: u32 = 99;
/// Movement speed, a gain or a snare.
const MOVEMENT: u32 = 3;

/// Whether the movement inputs leave a root out: the player's Ignore Roots
/// setting ([`Fix::IgnoreRoots`]), where the session offers gameplay
/// departures. A snare and every other term stay as they are.
pub(crate) fn ignores_roots(qol: &eq_client_core::qol::Settings, world: &ClientWorld) -> bool {
    qol.on(Fix::IgnoreRoots) && world.can(eq_client_core::Capability::GameplayDepartures)
}

/// The effects the movement inputs read for a spell: all of them, or all
/// but a root's where the player ignores roots ([`ignores_roots`]).
fn mechanics(
    spells: &crate::spellbook::SpellNames,
    ignore_roots: bool,
) -> impl Fn(u32) -> Option<Vec<Effect>> + Copy + '_ {
    move |id| {
        spells.mechanics(id).map(|mechanics| {
            mechanics
                .effects
                .iter()
                .filter(|effect| !(ignore_roots && effect.id == ROOT))
                .copied()
                .collect()
        })
    }
}

/// Evaluated direct spell contributions, before combining active effects.
#[derive(Clone, Copy, Default)]
struct Modifiers {
    rate: i64,
    /// The fastest positive movement modifier, apart from any snare: the
    /// rate an unproven term goes back to must never carry a snare.
    gain: i64,
    strength: i64,
    stamina: i64,
    rooted: bool,
}

impl Modifiers {
    /// The programs' rule for the movement effect (3): the strongest snare
    /// wins; otherwise the fastest positive modifier wins, each evaluated at
    /// its buff's caster level (Titanium totaller 0x4106a3 / 0x4107e4 over
    /// the cache 0x41002f builds, writer 0x410fdb; `EQMac` 0x4c6b6d, writer
    /// 0x4caaba; program reads 11-03). STR sums and an actual root dominates.
    fn add(&mut self, other: Self) {
        self.rate = total_with(MOVEMENT, self.rate, other.rate);
        self.gain = self.gain.max(other.gain);
        self.strength += other.strength;
        self.stamina += other.stamina;
        self.rooted |= other.rooted;
    }
}

/// Evaluate only effects that influence these inputs, every one of them, so
/// an effect the client cannot evaluate never hides a root or a snare after
/// it. A term it cannot evaluate adds nothing here and marks the projection
/// inexact, as does an effect id it does not know; the caller decides what an
/// inexact projection proves. Strength and stamina add up, so they count by
/// `summed`, and a gain that may replace a buff already counted is left out the
/// same way, while a loss counts, since it can only slow; speed takes the
/// strongest gain and snare, which a landing cannot raise wrongly. A root holds
/// whatever its record's type: the program adds roots up and holds the player
/// while the sum is below -999, so one a type 4 record turned round would not
/// hold (0x410551, 0x410fdb; inferred). No drain roots, and the stricter
/// reading stands.
fn project(
    effects: &[Effect],
    carried: &Carried,
    summed: &Carried,
    dialect: GameDialect,
) -> Projection {
    let mut modifiers = Modifiers::default();
    let mut exact = true;
    for effect in effects {
        match effect.id {
            ROOT => modifiers.rooted = true,
            MOVEMENT | 4 | 7 | 159 => {
                let source = if effect.id == MOVEMENT {
                    carried
                } else {
                    summed
                };
                let Some(value) = source.amount(dialect, effect.id, effect.formula, |level| {
                    effect.base_magnitude(level)
                }) else {
                    exact = false;
                    continue;
                };
                if effect.id == MOVEMENT {
                    modifiers.add(Modifiers {
                        rate: value,
                        gain: value.max(0),
                        ..Modifiers::default()
                    });
                } else {
                    if value != 0 && !source.settled() {
                        exact = false;
                        if value > 0 {
                            continue;
                        }
                    }
                    if effect.id != 7 {
                        modifiers.strength += value;
                    }
                    if matches!(effect.id, 7 | 159) {
                        modifiers.stamina += value;
                    }
                }
            }
            // Classic effects that do not directly change strength or ground speed.
            0..=158 | 160..=254 => (),
            _ => exact = false,
        }
    }
    Projection { modifiers, exact }
}

/// What the evaluable terms of a set of effects add, and whether every term
/// was evaluable.
#[derive(Clone, Copy)]
struct Projection {
    modifiers: Modifiers,
    exact: bool,
}

/// The food and drink whose stats count: the first of each in general-slot
/// order, including each bag's contents.
pub(super) fn meals(
    inventory: &eq_client_core::inventory::Inventory,
) -> impl Iterator<Item = &eq_client_core::inventory::InventoryItem> {
    let mut found = [false; 2];
    (22..=29)
        .flat_map(|root| {
            let slot = eq_client_core::inventory::InventorySlot(root);
            std::iter::once(slot).chain((0..10).filter_map(move |index| slot.child(index)))
        })
        .filter_map(|slot| inventory.items().get(&slot))
        .filter(move |item| {
            matches!(item.rules.item_type, 14 | 15)
                && !std::mem::replace(&mut found[usize::from(item.rules.item_type - 14)], true)
        })
}

/// Whether a food or drink with the stat is on the move, or may be: pending
/// changes to stat food cannot be mistaken for confirmed removal.
fn stat_meal_moving(
    inventory: &eq_client_core::inventory::Inventory,
    stat: impl Fn(&eq_client_core::ItemBonuses) -> i32,
) -> bool {
    inventory.prediction_origins().any(|(_, item)| {
        item.is_some_and(|item| {
            matches!(item.rules.item_type, 14 | 15)
                && item.details.bonuses.is_none_or(|item| stat(&item) != 0)
        })
    })
}

/// What the food and drink of [`meals`] add to one stat, whatever the server
/// has yet to say of them. The flag is false where a food's worn effect is
/// unevaluated. None where a meal can't be read.
pub(super) fn meal_stat(
    inventory: &eq_client_core::inventory::Inventory,
    level: u16,
    stat: impl Fn(&eq_client_core::ItemBonuses) -> i32,
) -> Option<(i64, bool)> {
    let mut exact = true;
    let mut total = 0;
    for item in meals(inventory) {
        let meal = eq_client_core::resources::eqemu_equipment_by_level(&item.details, level)?;
        total += i64::from(stat(&meal.bonuses));
        exact &= meal.worn.is_none();
    }
    Some((total, exact))
}

/// [`meal_stat`], but only once no meal with the stat is on the move.
fn food(
    inventory: &eq_client_core::inventory::Inventory,
    level: u16,
    stat: impl Fn(&eq_client_core::ItemBonuses) -> i32,
) -> Result<(i64, bool), Missing> {
    let found = meal_stat(inventory, level, &stat).ok_or(Missing::Inventory)?;
    if stat_meal_moving(inventory, stat) {
        return Err(Missing::Prediction);
    }
    Ok(found)
}

/// One stat from the same food used for movement, where all of it is known.
pub(super) fn known_food(
    inventory: &eq_client_core::inventory::Inventory,
    level: u16,
    stat: impl Fn(&eq_client_core::ItemBonuses) -> i32,
) -> Option<i64> {
    food(inventory, level, stat)
        .ok()
        .filter(|(_, exact)| *exact)
        .map(|(total, _)| total)
}

/// Effective inputs from complete inventory, purse and buff membership.
/// Equipment uses the decoded eligibility/required/recommended-level rules.
/// The base stat cap is 255 (higher-level/AA increases are deliberately not
/// granted). Every effect the client can see is scanned; one it cannot
/// evaluate (an unsupported worn or food worn effect, a missing spell record, an
/// unread formula or instrument term, an unslotted STR/STA term) is left out and
/// marks the result inexact, so it never hides a root or a snare. So does a worn
/// item that can't be read or holds an augment, whose effects aren't known. Only
/// state with nothing provable fails.
fn calculate(
    world: &ClientWorld,
    effects: impl Fn(u32) -> Option<Vec<Effect>>,
) -> Result<Projected, Missing> {
    world.player().ok_or(Missing::Attributes)?;
    let tenths = world.movement_weight()?;
    calculate_with_weight(world, effects, tenths)
}

/// Shared stat terms; only the display entry may supply provisional weight.
fn calculate_with_weight(
    world: &ClientWorld,
    effects: impl Fn(u32) -> Option<Vec<Effect>>,
    tenths: u64,
) -> Result<Projected, Missing> {
    let mut exact = true;
    let player = world.player().ok_or(Missing::Attributes)?;
    let dialect = world.generation();
    let weight =
        u16::try_from((tenths / 10).min(u64::from(eq_client_core::inventory::MAX_CARRIED_WEIGHT)))
            .expect("bounded weight");
    let base = player.base_attributes.ok_or(Missing::Attributes)?;
    let inventory = world.worker_inventory();
    let equipped = eq_client_core::resources::eqemu_worn_equipment(
        inventory,
        player.class.ok_or(Missing::Attributes)?,
        player.race,
        u16::from(player.level),
    )
    .map_err(|reason| match reason {
        eq_client_core::resources::EquipmentUnavailable::UnconfirmedInventory => {
            Missing::Prediction
        }
        _ => Missing::Inventory,
    })?;
    let level = u16::from(player.level);
    let (strength, fed) = food(inventory, level, |item| item.strength)?;
    let (stamina, _) = food(inventory, level, |item| item.stamina)?;
    let mut modifiers = Modifiers {
        strength,
        stamina,
        ..Modifiers::default()
    };
    exact &= fed && equipped.complete;
    for (_, item) in equipped.items {
        modifiers.strength += i64::from(item.bonuses.strength);
        modifiers.stamina += i64::from(item.bonuses.stamina);
        if let Some(worn) = item.worn {
            match Carried::worn(&worn, u16::from(player.level))
                .and_then(|worn| Some((worn, effects(worn.spell())?)))
            {
                Some((worn, list)) => {
                    let projected = project(&list, &worn, &worn, dialect);
                    exact &= projected.exact;
                    modifiers.add(projected.modifiers);
                }
                None => exact = false,
            }
        }
    }
    let worn = Terms::of(modifiers);
    // Missing buff membership fails.
    world.buffs().slots().ok_or(Missing::Effects)?;
    let buffed = buff_terms(world, &effects);
    modifiers.add(buffed.modifiers);
    exact &= buffed.exact;
    let strength = i64::from(base.strength) + modifiers.strength;
    let eqmac_fatigue = if dialect.uses_fatigue_for_carry_capacity() {
        Some(EqMacFatigueInputs {
            strength,
            stamina: Some(
                u8::try_from((i64::from(base.stamina) + modifiers.stamina).clamp(1, 255))
                    .expect("bounded stamina"),
            ),
        })
    } else {
        None
    };
    // A stable capped fallback keeps fatigue-only ticks out of the posted
    // report identity. The component alone owns current EQMac capacity.
    let capacity = eqmac_fatigue.map_or_else(
        || u32::try_from(strength.clamp(1, 255)).expect("bounded strength"),
        |inputs| inputs.capacity(None),
    );
    let inputs = SpeedInputs {
        rate: if modifiers.rooted {
            -1000
        } else {
            i16::try_from(
                modifiers
                    .rate
                    // Reserve the formula's root sentinel for an actual root.
                    .clamp(-999, i64::from(i16::MAX)),
            )
            .expect("bounded rate")
        },
        weight,
        capacity,
        eqmac_fatigue,
    };
    // Every effect the client can see was scanned, so a root is never hidden by
    // one it cannot evaluate; anything else unevaluated leaves the inputs unproven.
    Ok(Projected {
        inputs,
        exact: exact || modifiers.rooted,
        worn_gain: worn.gain,
        buff_gain: Terms::of(buffed.modifiers).gain,
    })
}

/// What the player's buffs and landed effects add, as far as the client knows
/// them, and whether every term was evaluable. A landing counts beside a slot
/// that holds the same spell: a refresh may have changed its strength.
fn buff_terms(world: &ClientWorld, effects: impl Fn(u32) -> Option<Vec<Effect>>) -> Projection {
    let dialect = world.generation();
    let buffs = world.buffs();
    let mut total = Projection {
        modifiers: Modifiers::default(),
        exact: true,
    };
    let held = buffs.carried().into_iter().flatten();
    let landed = buffs
        .landings()
        .map(|landing| (landing.received, landing.summed()));
    for (carried, summed) in held.map(|buff| (buff, buff)).chain(landed) {
        let Some(list) = effects(carried.spell()) else {
            total.exact = false;
            continue;
        };
        let projected = project(&list, &carried, &summed, dialect);
        total.exact &= projected.exact;
        total.modifiers.add(projected.modifiers);
    }
    total
}

/// Inputs from every term the client can prove, and whether that was all of
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Projected {
    inputs: SpeedInputs,
    exact: bool,
    /// The fastest evaluable gain of equipment and food, and of buffs and
    /// effects, each apart from any snare.
    worn_gain: i16,
    buff_gain: i16,
}

/// The movement terms the client can evaluate: the fastest gain apart from
/// any snare, and a root or the strongest snare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Terms {
    gain: i16,
    slowing: Option<i16>,
}

impl Terms {
    fn of(modifiers: Modifiers) -> Self {
        Self {
            gain: i16::try_from(modifiers.gain.min(i64::from(i16::MAX))).expect("bounded gain"),
            slowing: if modifiers.rooted {
                Some(-1000)
            } else if modifiers.rate < 0 {
                Some(i16::try_from(modifiers.rate.max(-999)).expect("bounded rate"))
            } else {
                None
            },
        }
    }

    /// The rate: the gain, lowered by a root or a snare.
    fn rate(self) -> i16 {
        self.slowing
            .map_or(self.gain, |slowing| slowing.min(self.gain))
    }
}

/// The movement terms among the player's buffs and effects that the client
/// can evaluate, when it cannot work the rest out: the fastest gain, and the
/// root or the strongest snare. By the programs' rule an actual root
/// dominates and the strongest snare wins over every positive modifier, so
/// either proves the rate is at most its own; neither may be masked by what
/// the client cannot evaluate.
fn known_terms(world: &ClientWorld, effects: impl Fn(u32) -> Option<Vec<Effect>>) -> Terms {
    Terms::of(buff_terms(world, effects).modifiers)
}

/// The root or the strongest snare among the effects the client can
/// evaluate on the player.
fn known_slowing(world: &ClientWorld, effects: impl Fn(u32) -> Option<Vec<Effect>>) -> Option<i16> {
    known_terms(world, effects).slowing
}

/// The same typed readiness result for movement reporting and script diagnostics.
pub(crate) fn inputs(
    world: &ClientWorld,
    spells: &crate::spellbook::SpellNames,
    ignore_roots: bool,
) -> SpeedInputState {
    match calculate(world, mechanics(spells, ignore_roots)) {
        Ok(Projected {
            inputs,
            exact: true,
            ..
        }) => SpeedInputState::Ready(inputs),
        Ok(_) => SpeedInputState::Unavailable(Missing::Effects),
        Err(reason) => SpeedInputState::Unavailable(reason),
    }
}

/// What the host reports: the exact inputs where it can work them out.
/// Otherwise the inputs from every term it can prove
/// ([`SpeedInputState::Bounded`]; Adam's decision of 11-10, recording
/// checklist 6.451). A term it can evaluate now is taken as it is now,
/// slower or faster; one it cannot evaluate is left out. A term comes from
/// the last report only where the client no longer knows it: the gain of
/// equipment and food while belongings are unknown, and of buffs while buff
/// membership is unknown, with any root or snare it can evaluate now
/// applied. The session takes a bound as reported. With no earlier report
/// and nothing provable it says what is missing, and the session keeps the
/// grant in force, or waits where there is none.
fn reported(
    world: &ClientWorld,
    effects: impl Fn(u32) -> Option<Vec<Effect>> + Copy,
    last: Option<Remembered>,
) -> Reported {
    match calculate(world, effects) {
        // Membership, equipment and load are known: the proven terms now,
        // with nothing from the last report.
        Ok(projected) => {
            let state = if projected.exact {
                SpeedInputState::Ready(projected.inputs)
            } else {
                SpeedInputState::Bounded {
                    inputs: projected.inputs,
                    missing: Missing::Effects,
                }
            };
            Reported {
                state,
                remember: Some(Remembered {
                    inputs: projected.inputs,
                    worn_gain: projected.worn_gain,
                    buff_gain: projected.buff_gain,
                }),
            }
        }
        Err(missing) => {
            let Some(last) = last else {
                return Reported {
                    state: SpeedInputState::Unavailable(missing),
                    remember: None,
                };
            };
            let known = known_terms(world, effects);
            // Buffs are evaluated as they are now wherever membership is
            // known; equipment and food come from the last report.
            let buff_gain = if world.buffs().slots().is_some() {
                known.gain
            } else {
                last.buff_gain
            };
            let rate = Terms {
                gain: last.worn_gain.max(buff_gain),
                slowing: known.slowing,
            }
            .rate();
            let mut bounded = SpeedInputs {
                rate,
                ..last.inputs
            };
            if let Ok(tenths) = world.movement_weight() {
                bounded.weight = u16::try_from(
                    (tenths / 10).min(u64::from(eq_client_core::inventory::MAX_CARRIED_WEIGHT)),
                )
                .expect("bounded weight");
            }
            Reported {
                state: SpeedInputState::Bounded {
                    inputs: bounded,
                    missing,
                },
                remember: Some(Remembered {
                    inputs: bounded,
                    buff_gain,
                    ..last
                }),
            }
        }
    }
}

/// What a later report takes a term from where the client no longer knows
/// it: the last inputs, and the gains apart from any root or snare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Remembered {
    inputs: SpeedInputs,
    worn_gain: i16,
    buff_gain: i16,
}

/// A report, and what a later report takes an unknown term from; None
/// keeps the earlier one.
#[derive(Debug, PartialEq)]
struct Reported {
    state: SpeedInputState,
    remember: Option<Remembered>,
}

/// Whether the player is rooted, as far as the client can prove: the exact
/// inputs say so, or a root among the effects it can evaluate. Never while
/// the player ignores roots ([`ignores_roots`]).
pub(crate) fn rooted(
    world: &ClientWorld,
    spells: &crate::spellbook::SpellNames,
    ignore_roots: bool,
) -> bool {
    match inputs(world, spells, ignore_roots) {
        SpeedInputState::Ready(inputs) => inputs.rate <= -1000,
        _ => {
            known_slowing(world, mechanics(spells, ignore_roots)).is_some_and(|rate| rate <= -1000)
        }
    }
}

/// Explain the actual calculation failure without changing its prerequisites.
/// A complete snapshot can still lack affecting item/spell details, which a
/// later server report does not necessarily repair. Cursor receipt matters;
/// knowledge of the bank balance does not.
fn readiness_reason(world: &ClientWorld, reason: Missing) -> &'static str {
    match reason {
        Missing::Attributes => "Movement paused: waiting for character information.",
        Missing::Inventory if world.worker_inventory().ground_drop_projected() => {
            "Movement paused: the submitted drop needs current inventory weight."
        }
        Missing::Inventory
            if !world.worker_inventory().received() || world.worker_inventory().stale() =>
        {
            "Movement paused: waiting for inventory information."
        }
        Missing::Inventory => "Movement paused: item details are unavailable.",
        Missing::Coins if world.coins().is_none() => {
            "Movement paused: waiting for carried coin information."
        }
        Missing::Coins => "Movement paused: waiting for cursor coin information.",
        // An affecting equipment history with no live prediction left to
        // confirm ends only with a full inventory snapshot or a settlement.
        Missing::Prediction
            if world.worker_inventory().equipment_history_uncertain()
                && !world.worker_inventory().predicted() =>
        {
            "Movement paused: equipment changes need a full inventory refresh."
        }
        Missing::Prediction if !world.worker_inventory().predicted() => {
            "Movement paused: weight changes need a full inventory refresh."
        }
        Missing::Prediction => "Movement paused: waiting for item changes to be confirmed.",
        Missing::Effects if world.buffs().slots().is_none() => {
            "Movement paused: waiting for buff information."
        }
        Missing::Effects => "Movement paused: spell or item effect details are unavailable.",
    }
}

/// Display provenance travels with the value; it is never a speed report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DisplayLoad {
    pub weight: u16,
    pub capacity: Option<u32>,
    pub forecasted: bool,
}

/// Numeric script compatibility. The report also exposes forecast provenance.
pub(crate) fn load(
    world: &ClientWorld,
    spells: &crate::spellbook::SpellNames,
) -> Option<(u16, Option<u32>)> {
    display_load(world, spells).map(|load| (load.weight, load.capacity))
}

/// Inventory and script presentation only. A pending carried-move endpoint is
/// provisional. Movement still requires `movement_weight`.
pub(crate) fn display_load(
    world: &ClientWorld,
    spells: &crate::spellbook::SpellNames,
) -> Option<DisplayLoad> {
    let weight = attributes::weight(world, spells)?;
    let capacity = if crate::generations::dialect(world.generation()).attribute_text_read {
        // Titanium's limit is the strength in force, whatever movement can
        // prove: its own limit leaves some strength out and is never higher.
        world.player().and_then(|player| {
            player.base_attributes?;
            let (strength, _) = attributes::value(world, spells, player, Attribute::Strength);
            u32::try_from(strength).ok()
        })
    } else {
        let projected = calculate_with_weight(world, mechanics(spells, false), weight.tenths);
        let value = projected.ok().filter(|value| value.exact)?;
        Some(effective_capacity(world, value.inputs))
    };
    Some(DisplayLoad {
        weight: weight.whole,
        capacity,
        forecasted: weight.forecasted,
    })
}

/// Whether the session grants the player positive movement now, kept or
/// exact.
fn moving_granted(world: &ClientWorld) -> bool {
    world.motion().is_some_and(|motion| {
        motion
            .units_per_second
            .is_some_and(|speed| speed.is_finite() && speed > 0.0)
    })
}

/// Display current capacity through the network-owned fatigue formula without
/// changing the posted report or manufacturing a new acceptance receipt.
fn effective_capacity(world: &ClientWorld, inputs: SpeedInputs) -> u32 {
    if world.generation().uses_fatigue_for_carry_capacity() {
        inputs.eqmac_capacity(world.nourishment().and_then(|n| n.fatigue))
    } else {
        inputs.capacity
    }
}

/// Automatic report identity and queue retry state for the current admission.
#[derive(Default)]
pub(crate) struct Reports {
    next_id: u64,
    current: Option<Report>,
    /// The inputs last reported in this admission, exact or bounded: what the
    /// session keeps in force while new ones are unproven.
    proven: Option<(u64, Remembered)>,
}

/// One logical report, retained across queue retries. Its id also distinguishes
/// recovery to identical values from an earlier report still in flight.
struct Report {
    session_id: u64,
    revision: u64,
    id: u64,
    state: SpeedInputState,
    posted: bool,
}

impl Reports {
    fn prepare(&mut self, session_id: u64, revision: u64, state: SpeedInputState) -> &mut Report {
        if self.current.as_ref().is_none_or(|report| {
            (report.session_id, report.revision, report.state) != (session_id, revision, state)
        }) {
            self.next_id = self.next_id.wrapping_add(1);
            self.current = Some(Report {
                session_id,
                revision,
                id: self.next_id,
                state,
                posted: false,
            });
        }
        self.current.as_mut().expect("current report was prepared")
    }
}

impl Report {
    /// Whether the session has accepted this exact posted report, granted or
    /// not; the receipt's identity test is the one [`Self::granted`] applies.
    fn accepted(&self, world: &ClientWorld) -> bool {
        let (true, SpeedInputState::Ready(inputs), Some(accepted)) =
            (self.posted, self.state, world.accepted_speed_inputs())
        else {
            return false;
        };
        (
            accepted.session_id,
            accepted.revision,
            accepted.report_id,
            accepted.inputs,
        ) == (self.session_id, self.revision, self.id, inputs)
    }

    /// A receipt can clear only its exact posted ready report. An old cached or
    /// in-flight receipt cannot clear a replacement wait. Withdrawal invalidates
    /// the receipt even if its inputs are unchanged.
    fn granted(&self, world: &ClientWorld) -> bool {
        let (true, SpeedInputState::Ready(inputs), Some(accepted), Some(motion)) = (
            self.posted,
            self.state,
            world.accepted_speed_inputs(),
            world.motion(),
        ) else {
            return false;
        };
        accepted.granted
            && (
                accepted.session_id,
                accepted.revision,
                accepted.report_id,
                accepted.inputs,
            ) == (self.session_id, self.revision, self.id, inputs)
            && motion
                .units_per_second
                .is_some_and(|speed| speed.is_finite() && speed > 0.0)
    }
}

/// Recalculate, show the current prerequisite, and report through the normal
/// outbox. Only the session's exact accepted positive grant clears the wait.
pub(crate) fn report(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    spells: Res<crate::spellbook::SpellNames>,
    options: Res<crate::options::OptionsState>,
    mut notices: ResMut<crate::notices::Lines>,
    mut reports: Local<Reports>,
) {
    let world = online.world();
    let (Some(session_id), Some(revision)) = (world.session_id(), world.speed_input_revision())
    else {
        reports.current = None;
        notices.movement.set("");
        return;
    };
    if !online.enabled || !online.in_world() {
        reports.current = None;
        notices.movement.set("");
        return;
    }
    let last = reports
        .proven
        .filter(|(admission, _)| *admission == session_id)
        .map(|(_, inputs)| inputs);
    let Reported { state, remember } = reported(
        world,
        mechanics(&spells, ignores_roots(&options.options.qol, world)),
        last,
    );
    if let Some(inputs) = remember {
        reports.proven = Some((session_id, inputs));
    }
    let report = reports.prepare(session_id, revision, state);
    // The reason can change within one unavailable category (for example,
    // purse receipt leaves only cursor coins missing), even with no new report.
    // With a grant in force the session keeps it while it takes a new
    // report, or while the inputs are unproven, so there is nothing to say.
    let granted = moving_granted(world);
    notices.movement.set(match state {
        _ if granted => "",
        SpeedInputState::Unavailable(missing) | SpeedInputState::Bounded { missing, .. } => {
            readiness_reason(world, missing)
        }
        SpeedInputState::Ready(_) if report.granted(world) => "",
        // Say which step is outstanding: the session's acceptance of this
        // exact report, or a positive movement grant after it.
        SpeedInputState::Ready(_) if report.accepted(world) => {
            "Movement paused: the movement inputs were accepted; waiting for a movement grant."
        }
        SpeedInputState::Ready(_) => {
            "Movement paused: waiting for the session to accept the movement inputs."
        }
    });
    if !report.posted {
        report.posted = outbox.tell(
            world,
            ClientCommand::Motion(Stamp::now(session_id).on(MotionCommand::SpeedInputs {
                revision,
                report_id: report.id,
                state,
            })),
        );
    }
}

/// Registers the speed inputs' report, after the No Drop command and the
/// disciplines and before the confirmation's buttons in the frame's input.
pub(crate) struct SpeedPlugin;

impl Plugin for SpeedPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            report
                .after(crate::trade::no_drop::command)
                .after(crate::disciplines::run)
                .before(crate::confirm::buttons)
                .in_set(crate::Stage::Input),
        );
    }
}

#[cfg(test)]
mod tests;

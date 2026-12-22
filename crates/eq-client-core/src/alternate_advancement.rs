//! Admission-scoped received AA facts: Titanium's selections, definitions,
//! points, experience and reuse timers, and `EQMac`'s ranks, points,
//! experience and timers (checklist 6.565). Every value is kept as sent.
//! What the player owns or may train is for display only: the session
//! alone decides what is sent (eq-network's AA gates), and nothing here
//! sends.
pub use eq_network_game::alternate_advancement::{
    AdvancementAnswer, AdvancementCommand, Effect, MacPoints, MacProgress, MacRank, MacRanks,
    MacTimer, Points, Progress, Rank, Refusal, Selection, Timer, Update,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

/// Stable received ability identity. A missing sequence does not merge
/// unrelated definitions merely because their labels happen to match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ability {
    /// The native ability sequence shared by its rank definitions.
    Sequence(u32),
    /// An individual definition whose sequence is unavailable (zero).
    Definition(u32),
}

/// One AA ability's received current rank and unambiguous next offered rank.
pub struct AbilityRow<'a> {
    /// Stable selection identity across a received rank update.
    pub ability: Ability,
    /// Definition supplying this row's title, category and maximum.
    pub shown: &'a Rank,
    /// Highest rank known to be owned; absent does not invent ownership.
    pub current: Option<&'a Rank>,
    /// Next offered rank, independent of whether its price can be paid.
    pub next: Option<&'a Rank>,
}

/// Cached identities, resolved against the same catalog when borrowed. Keeping
/// IDs here avoids self references while allowing several UI queries to share
/// the grouping work. Eligibility is deliberately evaluated from live facts.
struct CatalogRow {
    ability: Ability,
    shown: u32,
    current: Option<u32>,
    next: Option<u32>,
}

/// Local retention bound; exceeding it withdraws definitions, never supplies zeros.
const MAX_DEFINITIONS: usize = 4096;
/// The most reuse timers kept, by timer id; a new one past it is dropped.
const MAX_TIMERS: usize = 4096;

/// Received facts for one admission. A partial table never means a complete table.
#[derive(Default)]
pub struct State {
    selections: Option<Vec<Selection>>,
    definitions: BTreeMap<u32, Rank>,
    catalog_revision: u64,
    rows: OnceLock<Vec<CatalogRow>>,
    points: Option<Points>,
    progress: Option<Progress>,
    /// The latest unspent points, from the profile's points or the latest
    /// experience update, whichever came last.
    unspent: Option<u32>,
    /// The points spent, from the profile or the latest list of owned ranks.
    spent: Option<u32>,
    timers: BTreeMap<u32, Timer>,
    mac_ranks: Option<MacRanks>,
    mac_selections: Option<Vec<MacRank>>,
    mac_points: Option<MacPoints>,
    mac_progress: Option<MacProgress>,
    mac_timers: BTreeMap<i16, MacTimer>,
}

impl State {
    /// Applies the ordered fact stream belonging to this admission.
    pub fn apply(&mut self, update: &Update) {
        if matches!(
            update,
            Update::Selections(_)
                | Update::Definition { .. }
                | Update::DefinitionsUnknown
                | Update::Unknown
        ) {
            self.catalog_revision = self.catalog_revision.wrapping_add(1);
            self.rows.take();
        }
        match update {
            Update::Unknown => {
                *self = Self {
                    catalog_revision: self.catalog_revision,
                    ..Self::default()
                }
            }
            Update::Selections(selections) => {
                self.selections = selections
                    .as_ref()
                    .filter(|selected| {
                        selected.len() <= eq_network_game::alternate_advancement::SELECTION_SLOTS
                    })
                    .cloned();
                // The profile's selections carry ranks, not costs, but its
                // points follow them. After that each comes from
                // `OP_RespondAA`, which gives every rank's total cost.
                self.spent = self.selections.as_ref().map(|owned| {
                    owned
                        .iter()
                        .fold(0, |sum, rank| rank.value.saturating_add(sum))
                });
            }
            Update::Definition { id, rank } => {
                self.definitions.remove(id);
                if let Some(rank) = rank.as_ref().filter(|rank| {
                    rank.id == *id
                        && *id != 0
                        && rank.effects.len() <= eq_network_game::alternate_advancement::MAX_EFFECTS
                }) {
                    if self.definitions.len() == MAX_DEFINITIONS {
                        self.definitions.clear();
                    } else {
                        self.definitions.insert(*id, rank.clone());
                    }
                }
            }
            Update::DefinitionsUnknown => self.definitions.clear(),
            // Points, experience and timers change none of the effects.
            Update::Points(points) => {
                self.unspent = points.as_ref().map(|points| points.aapoints);
                self.spent = points.as_ref().map(|points| points.aapoints_spent);
                self.points.clone_from(points);
            }
            Update::Progress(progress) => {
                self.unspent = progress
                    .as_ref()
                    .map(|progress| u32::from(progress.unspent));
                self.progress.clone_from(progress);
            }
            Update::Timer(timer) => {
                if self.timers.len() < MAX_TIMERS || self.timers.contains_key(&timer.ability) {
                    self.timers.insert(timer.ability, *timer);
                }
            }
            Update::MacRanks(ranks) => self.mac_ranks.clone_from(ranks),
            Update::MacSelections(selections) => self.mac_selections.clone_from(selections),
            Update::MacPoints(points) => self.mac_points.clone_from(points),
            Update::MacProgress(progress) => self.mac_progress.clone_from(progress),
            Update::MacTimer(timer) => {
                if self.mac_timers.len() < MAX_TIMERS
                    || self.mac_timers.contains_key(&timer.ability)
                {
                    self.mac_timers.insert(timer.ability, *timer);
                }
            }
        }
    }

    /// A received Titanium definition.
    #[must_use]
    pub fn definition(&self, id: u32) -> Option<&Rank> {
        self.definitions.get(&id)
    }

    /// Whether the player owns this rank, as far as the facts tell, for
    /// display: the server's table offers each ability's owned rank and the
    /// next, or its first, so a rank another offered rank follows is owned;
    /// otherwise the selections name it by exact id, as `OP_RespondAA` does
    /// and the profile does for a first rank. None while no selections have
    /// come. A maxed ability above rank one has no follower and the profile
    /// names only its first rank, so it reads as unowned until
    /// `OP_RespondAA` names it, as the session's gate reads it.
    #[must_use]
    pub fn owned(&self, rank: &Rank) -> Option<bool> {
        let id = i64::from(rank.id);
        if self
            .definitions
            .values()
            .any(|other| i64::from(other.last_id) == id)
        {
            return Some(true);
        }
        self.selections
            .as_ref()
            .map(|selections| selections.iter().any(|selected| selected.id == rank.id))
    }

    /// Affordable offered ranks with known prerequisites. Callers with a
    /// character use [`Self::can_train_for`] for level/class/expansion checks;
    /// the session still judges before anything is sent.
    pub fn trainable(&self) -> impl Iterator<Item = &Rank> {
        self.definitions
            .values()
            .filter(|rank| self.can_train(rank))
    }

    /// Received offer, affordability and prerequisite checks. Character and
    /// expansion eligibility are checked by [`Self::can_train_for`].
    #[must_use]
    pub fn can_train(&self, rank: &Rank) -> bool {
        self.definition(rank.id) == Some(rank)
            && self.owned(rank) == Some(false)
            && self.unspent.is_some_and(|points| points >= rank.cost)
            && (rank.last_id <= 0
                || u32::try_from(rank.last_id)
                    .is_ok_and(|previous| self.definitions.contains_key(&previous)))
            && self.prerequisites(rank)
    }

    /// Titanium's Train eligibility from the current received character and
    /// account expansion mask. Unknown required inputs do not enable Train.
    /// There is no universal level-51 purchase rule: the offered rank supplies
    /// its required level. Opening the window is a separate action.
    #[must_use]
    pub fn can_train_for(
        &self,
        rank: &Rank,
        class: Option<u32>,
        level: u8,
        expansions: Option<u32>,
    ) -> bool {
        self.can_train(rank)
            && level != 0
            && u32::from(level) >= rank.required_level
            && class
                .filter(|class| (1..=16).contains(class))
                .is_some_and(|class| rank.classes & (1 << class) != 0)
            && (1..=11).contains(&rank.kind)
            && match rank.kind {
                6 => expansions.is_some_and(|mask| mask & 0x40 != 0),
                7 => expansions.is_some_and(|mask| mask & 0x80 != 0),
                11 => expansions.is_some_and(|mask| mask & 0x200 != 0),
                // These categories require an additional native mode whose
                // meaning/provider is not established by the received facts.
                9 | 10 => false,
                _ => true,
            }
    }

    fn prerequisites(&self, rank: &Rank) -> bool {
        let owned = || {
            self.definitions
                .values()
                .filter(move |offer| self.owned(offer) == Some(true))
        };
        if rank.prereq_skill > 0
            && !owned().any(|offer| {
                i64::from(offer.sequence) == i64::from(rank.prereq_skill)
                    && offer.rank >= rank.prereq_minpoints
            })
        {
            return false;
        }
        let spent = |kind| -> Option<u32> {
            // Native sums cumulative cost once per ability, not once per
            // historical rank. Known owned costs are a lower bound: missing
            // other definitions cannot invalidate a threshold already met.
            self.selections.as_ref()?;
            let mut abilities = BTreeMap::<u32, u32>::new();
            for offer in owned().filter(|offer| offer.kind == kind) {
                abilities
                    .entry(offer.sequence)
                    .and_modify(|cost| *cost = (*cost).max(offer.cost2))
                    .or_insert(offer.cost2);
            }
            abilities
                .values()
                .try_fold(0u32, |sum, cost| sum.checked_add(*cost))
        };
        (!(rank.kind == 2 || rank.prereq_skill == -1) || spent(1).is_some_and(|points| points >= 6))
            && (!(rank.kind == 3 || rank.prereq_skill == -2)
                || spent(2).is_some_and(|points| points >= 12))
    }

    /// The received definitions, in rank ID order, for the AA window.
    pub fn definitions(&self) -> impl Iterator<Item = &Rank> {
        self.definitions.values()
    }

    /// One row per native ability sequence, with training aimed at its next
    /// rank. Missing or branching chains do not invent a purchase target.
    ///
    /// Like [`Self::owned`], this assumes the server offers the current and
    /// next rank, rather than every historical and future rank. A follower
    /// proves its predecessor owned only in that sparse catalog; receiving a
    /// full catalog would require a distinct ownership source before using it.
    /// Grouping is cached for this catalog revision. Points, character and
    /// expansion eligibility remain live checks, not cached row properties.
    pub fn ability_rows(&self) -> impl ExactSizeIterator<Item = AbilityRow<'_>> {
        self.rows
            .get_or_init(|| self.build_ability_rows())
            .iter()
            .map(|row| AbilityRow {
                ability: row.ability,
                shown: &self.definitions[&row.shown],
                current: row.current.map(|id| &self.definitions[&id]),
                next: row.next.map(|id| &self.definitions[&id]),
            })
    }

    fn build_ability_rows(&self) -> Vec<CatalogRow> {
        let mut owned: BTreeSet<u32> = self
            .definitions
            .values()
            .filter_map(|rank| u32::try_from(rank.last_id).ok())
            .collect();
        owned.extend(self.selections.iter().flatten().map(|selected| selected.id));
        let mut groups = BTreeMap::<Ability, Vec<&Rank>>::new();
        for rank in self.definitions.values() {
            let ability = if rank.sequence == 0 {
                Ability::Definition(rank.id)
            } else {
                Ability::Sequence(rank.sequence)
            };
            groups.entry(ability).or_default().push(rank);
        }
        groups
            .into_iter()
            .filter_map(|(ability, ranks)| {
                let current = ranks
                    .iter()
                    .copied()
                    .filter(|rank| owned.contains(&rank.id))
                    .max_by_key(|rank| rank.rank);
                let mut candidates = ranks.iter().copied().filter(|rank| {
                    self.selections.is_some()
                        && !owned.contains(&rank.id)
                        && current.map_or(rank.last_id <= 0, |current| {
                            i64::from(rank.last_id) == i64::from(current.id)
                        })
                });
                let candidate = candidates.next();
                let next = if candidates.next().is_none() {
                    candidate
                } else {
                    None
                };
                let shown = current
                    .or(next)
                    .or_else(|| ranks.iter().copied().max_by_key(|rank| rank.rank))?;
                Some(CatalogRow {
                    ability,
                    shown: shown.id,
                    current: current.map(|rank| rank.id),
                    next: next.map(|rank| rank.id),
                })
            })
            .collect()
    }

    /// Changes when the definitions or the selections used to draw their rows change.
    #[must_use]
    pub const fn catalog_revision(&self) -> u64 {
        self.catalog_revision
    }

    /// How many Titanium definitions are kept.
    #[must_use]
    pub fn definition_count(&self) -> usize {
        self.definitions.len()
    }

    /// The latest Titanium selections as sent: the profile's first-rank
    /// ids, or `OP_RespondAA`'s exact ids. None while none have come.
    #[must_use]
    pub fn selections(&self) -> Option<&[Selection]> {
        self.selections.as_deref()
    }

    /// The offered ranks the player owns, as far as the facts tell, that
    /// carry an ability to use, for display; the session judges again
    /// before anything is sent.
    pub fn activatable(&self) -> impl Iterator<Item = &Rank> {
        self.definitions
            .values()
            .filter(|rank| rank.spellid != -1 && self.owned(rank) == Some(true))
    }

    /// The profile's points as sent.
    #[must_use]
    pub const fn points(&self) -> Option<&Points> {
        self.points.as_ref()
    }

    /// The latest AA experience update as sent.
    #[must_use]
    pub const fn progress(&self) -> Option<&Progress> {
        self.progress.as_ref()
    }

    /// The latest unspent points, from the profile or the latest experience
    /// update, whichever came last.
    #[must_use]
    pub const fn unspent(&self) -> Option<u32> {
        self.unspent
    }

    /// The points spent: the profile's count until the server lists the
    /// owned ranks again, as after a purchase, then what those cost in all.
    #[must_use]
    pub const fn spent(&self) -> Option<u32> {
        self.spent
    }

    /// The latest reuse timer of each timer id, as sent; no arithmetic.
    pub fn timers(&self) -> impl Iterator<Item = &Timer> {
        self.timers.values()
    }

    /// `EQMac`'s latest `OP_RespondAA`, by Mac AA id.
    #[must_use]
    pub const fn mac_ranks(&self) -> Option<&MacRanks> {
        self.mac_ranks.as_ref()
    }

    /// The `EQMac` profile's AA array, nonzero ids only, values as sent.
    #[must_use]
    pub fn mac_selections(&self) -> Option<&[MacRank]> {
        self.mac_selections.as_deref()
    }

    /// The `EQMac` profile's points as sent.
    #[must_use]
    pub const fn mac_points(&self) -> Option<&MacPoints> {
        self.mac_points.as_ref()
    }

    /// `EQMac`'s latest AA experience update as sent.
    #[must_use]
    pub const fn mac_progress(&self) -> Option<&MacProgress> {
        self.mac_progress.as_ref()
    }

    /// `EQMac`'s latest reuse timer of each Mac AA id, as sent.
    pub fn mac_timers(&self) -> impl Iterator<Item = &MacTimer> {
        self.mac_timers.values()
    }

    /// Selected eligible effects, only after every selected definition resolves.
    /// Native 0x40feaa uses exact selected IDs, not the value as a multiplier,
    /// and tests class mask bit `1 << class` and required character level.
    pub fn effects(&self, class: u32, level: u8) -> Option<Vec<&Effect>> {
        if !(1..=16).contains(&class) || level == 0 {
            return None;
        }
        let mut effects = Vec::new();
        for selected in self.selections.as_ref()? {
            if selected.id == 0 {
                return None;
            }
            let definition = self.definitions.get(&selected.id)?;
            if definition.classes & (1 << class) != 0
                && definition.required_level <= u32::from(level)
            {
                effects.extend(&definition.effects);
            }
        }
        Some(effects)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selections_need_exact_definitions_and_recheck_native_eligibility() {
        let mut state = State::default();
        assert!(state.effects(2, 28).is_none());
        state.apply(&Update::Selections(Some(vec![Selection {
            id: 42,
            value: 99,
        }])));
        assert!(state.effects(2, 28).is_none());
        let rank = Rank {
            id: 42,
            required_level: 28,
            classes: 1 << 2,
            sequence: 900,
            rank: 3,
            hotkey_sid: 0,
            hotkey_sid2: 0,
            title_sid: 0,
            desc_sid: 0,
            cost: 0,
            prereq_skill: 0,
            prereq_minpoints: 0,
            kind: 1,
            spellid: 0,
            spell_type: 0,
            spell_refresh: 0,
            max_level: 0,
            last_id: 0,
            next_id: 0,
            cost2: 0,
            effects: vec![Effect {
                id: 14,
                value: -2,
                limit: 0,
                slot: 1,
            }],
        };
        state.apply(&Update::Definition {
            id: 42,
            rank: Some(rank.clone()),
        });
        assert_eq!(state.effects(2, 28).unwrap(), [&rank.effects[0]]);
        assert_eq!(state.effects(2, 27).unwrap(), [] as [&Effect; 0]);
        assert_eq!(state.effects(1, 28).unwrap(), [] as [&Effect; 0]);
        state.apply(&Update::Definition { id: 42, rank: None });
        assert!(state.effects(2, 28).is_none());
        state.apply(&Update::Selections(Some(Vec::new())));
        assert_eq!(state.effects(2, 28).unwrap(), [] as [&Effect; 0]);
        state.apply(&Update::Selections(None));
        assert!(state.effects(2, 28).is_none());
    }

    fn rank(id: u32, last_id: i32) -> Rank {
        Rank {
            id,
            required_level: 51,
            classes: 1 << 1,
            sequence: id,
            rank: 1,
            hotkey_sid: 0,
            hotkey_sid2: 0,
            title_sid: id,
            desc_sid: id,
            cost: 1,
            prereq_skill: 0,
            prereq_minpoints: 0,
            kind: 1,
            spellid: -1,
            spell_type: 0,
            spell_refresh: 0,
            max_level: 0,
            last_id,
            next_id: -1,
            cost2: 0,
            effects: Vec::new(),
        }
    }

    fn offer(state: &mut State, rank: Rank) {
        state.apply(&Update::Definition {
            id: rank.id,
            rank: Some(rank),
        });
    }

    fn selected(state: &mut State, ids: &[u32]) {
        state.apply(&Update::Selections(Some(
            ids.iter().map(|&id| Selection { id, value: 1 }).collect(),
        )));
    }

    fn trainable(state: &State) -> Vec<u32> {
        state.trainable().map(|rank| rank.id).collect()
    }

    /// The table shapes eq-network's train gate reads (checklist 6.556).
    fn table() -> State {
        let mut state = State::default();
        state.apply(&Update::Points(Some(Points {
            aapoints: 10,
            aapoints_spent: 0,
            exp_aa: 0,
        })));
        // The profile's form: an ability's first rank, by its id.
        selected(&mut state, &[10]);
        offer(&mut state, rank(10, -1));
        offer(&mut state, rank(11, 10));
        offer(&mut state, rank(20, -1));
        // Its rank before is not in the table.
        offer(&mut state, rank(31, 30));
        state
    }

    #[test]
    fn ownership_is_read_from_the_tables_shape_for_display() {
        let state = table();
        let owned = |id| state.owned(state.definition(id).unwrap());
        // A rank another offered rank follows is owned.
        assert_eq!(owned(10), Some(true));
        assert_eq!(owned(11), Some(false));
        assert_eq!(owned(20), Some(false));
        assert_eq!(owned(31), Some(false));
        // Only the next rank and an unowned first rank may be trained; a
        // rank whose rank before is not offered may not.
        assert_eq!(trainable(&state), [11, 20]);
    }

    #[test]
    fn zero_previous_rank_does_not_require_a_definition_zero() {
        let mut state = table();
        assert!(state.definition(0).is_none());
        for previous in [0, -1] {
            let first = rank(20, previous);
            offer(&mut state, first.clone());
            assert!(state.can_train(&first));
            assert!(state.can_train_for(&first, Some(1), 51, None));
        }
        assert!(!state.can_train(state.definition(31).unwrap()));
    }

    #[test]
    fn train_checks_current_points_required_level_class_and_expansion() {
        let mut state = table();
        let mut offered = rank(20, -1);
        offered.cost = 3;
        offer(&mut state, offered.clone());
        let allowed = |state: &State, level, class, expansions| {
            state.can_train_for(&offered, class, level, expansions)
        };
        for points in [None, Some(0), Some(2), Some(3)] {
            state.apply(&Update::Points(points.map(|aapoints| Points {
                aapoints,
                aapoints_spent: 0,
                exp_aa: 0,
            })));
            assert_eq!(allowed(&state, 51, Some(1), None), points == Some(3));
        }
        assert!(!allowed(&state, 50, Some(1), None));
        assert!(!allowed(&state, 51, None, None));
        assert!(!allowed(&state, 51, Some(2), None));
        offered.kind = 6;
        offer(&mut state, offered.clone());
        assert!(!state.can_train_for(&offered, Some(1), 51, None));
        assert!(!state.can_train_for(&offered, Some(1), 51, Some(0)));
        assert!(state.can_train_for(&offered, Some(1), 51, Some(0x40)));
        offered.kind = 1;
        offered.required_level = 12;
        offered.last_id = 0; // Native also accepts zero as a first-rank sentinel.
        offer(&mut state, offered.clone());
        assert!(state.can_train_for(&offered, Some(1), 12, None));
        state.apply(&Update::Progress(Some(Progress {
            experience: 0,
            unspent: 0,
            percentage: 0,
        })));
        assert!(!state.can_train_for(&offered, Some(1), 51, None));
    }

    #[test]
    fn train_requires_sequence_rank_and_native_category_spend_without_double_counting() {
        let mut state = table();
        let mut offered = rank(20, -1);
        offered.prereq_skill = 100;
        offered.prereq_minpoints = 2;
        offer(&mut state, offered.clone());
        assert!(!state.can_train(&offered));
        let mut required = rank(100, -1);
        required.sequence = 100;
        required.rank = 1;
        required.cost2 = 3;
        offer(&mut state, required.clone());
        selected(&mut state, &[100]);
        assert!(!state.can_train(&offered));
        required.id = 101;
        required.last_id = 100;
        required.rank = 2;
        required.cost2 = 5;
        offer(&mut state, required.clone());
        selected(&mut state, &[101]);
        assert!(state.can_train(&offered));
        offered.kind = 2;
        offered.prereq_skill = 0;
        offer(&mut state, offered.clone());
        assert!(!state.can_train(&offered)); // 3+5 are ranks of one ability, not 8 spent.
        required.cost2 = 6;
        offer(&mut state, required);
        assert!(state.can_train(&offered));
        state.apply(&Update::Selections(None));
        assert!(!state.can_train(&offered));
    }

    #[test]
    fn ability_rows_consolidate_owned_ranks_and_target_only_the_next_rank() {
        let mut state = State::default();
        selected(&mut state, &[12]);
        for (id, last, number) in [(11, -1, 1), (12, 11, 2), (13, 12, 3)] {
            let mut offered = rank(id, last);
            offered.sequence = 100;
            offered.rank = number;
            offered.max_level = 15;
            offer(&mut state, offered);
        }
        let rows = state.ability_rows().collect::<Vec<_>>();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].ability, Ability::Sequence(100));
        assert_eq!(rows[0].current.map(|rank| rank.rank), Some(2));
        assert_eq!(rows[0].next.map(|rank| rank.id), Some(13));
        state.apply(&Update::Definition { id: 13, rank: None });
        selected(&mut state, &[12]);
        assert!(state.ability_rows().next().unwrap().next.is_none());
        assert_eq!(
            state
                .ability_rows()
                .next()
                .unwrap()
                .current
                .map(|rank| rank.rank),
            Some(2)
        );
    }

    #[test]
    fn ability_catalog_cache_invalidates_on_ownership_and_definitions_not_live_points() {
        let mut state = State::default();
        selected(&mut state, &[]);
        offer(&mut state, rank(10, 0));
        let next = |state: &State| {
            state
                .ability_rows()
                .next()
                .and_then(|row| row.next)
                .map(|r| r.id)
        };
        assert_eq!(next(&state), Some(10));
        assert!(state.rows.get().is_some());
        let mut replacement = rank(10, 0);
        replacement.sequence = 200;
        offer(&mut state, replacement);
        assert!(state.rows.get().is_none());
        assert_eq!(
            state.ability_rows().next().unwrap().ability,
            Ability::Sequence(200)
        );
        state.apply(&Update::Points(Some(Points {
            aapoints: 0,
            aapoints_spent: 0,
            exp_aa: 0,
        })));
        let revision = state.catalog_revision();
        assert!(!state.can_train(state.definition(10).unwrap()));
        assert!(state.rows.get().is_some());
        state.apply(&Update::Points(Some(Points {
            aapoints: 1,
            aapoints_spent: 0,
            exp_aa: 0,
        })));
        assert_eq!(state.catalog_revision(), revision);
        assert!(state.can_train(state.definition(10).unwrap()));
        assert!(state.rows.get().is_some());
        let offered = state.definition(10).unwrap();
        assert!(state.can_train_for(offered, Some(1), 51, None));
        assert!(!state.can_train_for(offered, Some(2), 51, None));
        assert!(!state.can_train_for(offered, Some(1), 50, None));
        assert!(state.rows.get().is_some());

        selected(&mut state, &[10]);
        assert!(state.rows.get().is_none());
        assert_eq!(next(&state), None);
        assert_eq!(state.ability_rows().next().unwrap().current.unwrap().id, 10);
        state.apply(&Update::Definition { id: 10, rank: None });
        assert!(state.rows.get().is_none());
        assert_eq!(state.ability_rows().len(), 0);
        offer(&mut state, rank(20, 0));
        assert_eq!(next(&state), Some(20));
        state.apply(&Update::DefinitionsUnknown);
        assert_eq!(state.ability_rows().len(), 0);
        offer(&mut state, rank(30, 0));
        assert_eq!(next(&state), Some(30));
        state.apply(&Update::Unknown);
        assert_eq!(state.ability_rows().len(), 0);
    }

    #[test]
    fn ability_rows_do_not_merge_labels_or_guess_missing_and_branching_chains() {
        let mut state = State::default();
        selected(&mut state, &[]);
        for id in [10, 20] {
            let mut offered = rank(id, -1);
            if id == 10 {
                offered.last_id = 0;
            }
            offered.title_sid = 99;
            offered.sequence = 0;
            offer(&mut state, offered);
        }
        assert_eq!(state.ability_rows().len(), 2);
        assert!(state.ability_rows().all(|row| row.next.is_some()));
        let mut first = rank(30, -1);
        first.sequence = 100;
        offer(&mut state, first);
        for id in [31, 32] {
            let mut next = rank(id, 30);
            next.sequence = 100;
            next.rank = 2;
            offer(&mut state, next);
        }
        let row = state
            .ability_rows()
            .find(|row| row.ability == Ability::Sequence(100))
            .unwrap();
        assert_eq!(row.current.map(|rank| rank.id), Some(30));
        assert!(row.next.is_none());
        state.apply(&Update::Selections(None));
        assert!(state.ability_rows().all(|row| row.next.is_none()));
    }

    #[test]
    fn current_rank_category_cost_proves_a_threshold_without_historical_definitions() {
        let mut state = State::default();
        selected(&mut state, &[10]); // Profile may name the first rank, not offered now.
        state.apply(&Update::Points(Some(Points {
            aapoints: 3,
            aapoints_spent: 6,
            exp_aa: 0,
        })));
        for (id, last, number, cost) in [(11, 10, 2, 6), (12, 11, 3, 9)] {
            let mut current = rank(id, last);
            current.sequence = 100;
            current.rank = number;
            current.cost2 = cost;
            offer(&mut state, current);
        }
        let mut archetype = rank(20, -1);
        archetype.kind = 2;
        offer(&mut state, archetype.clone());
        assert!(state.can_train_for(&archetype, Some(1), 51, None));
    }

    #[test]
    fn nothing_is_owned_or_trainable_before_the_selections_come() {
        let mut state = State::default();
        offer(&mut state, rank(20, -1));
        assert_eq!(state.owned(state.definition(20).unwrap()), None);
        assert_eq!(trainable(&state), [] as [u32; 0]);
        // A follower still tells ownership without selections.
        offer(&mut state, rank(21, 20));
        assert_eq!(state.owned(state.definition(20).unwrap()), Some(true));
        assert_eq!(trainable(&state), [] as [u32; 0]);
    }

    #[test]
    fn a_maxed_ability_above_rank_one_is_unowned_until_the_exact_ids_come() {
        // Rank 72 is the last of an ability whose first rank is 70: the
        // table offers it alone and the profile names only the first rank.
        let mut state = State::default();
        selected(&mut state, &[70]);
        offer(&mut state, rank(72, 71));
        assert_eq!(state.owned(state.definition(72).unwrap()), Some(false));
        assert_eq!(trainable(&state), [] as [u32; 0]);
        // OP_RespondAA names the exact owned rank.
        selected(&mut state, &[72]);
        assert_eq!(state.owned(state.definition(72).unwrap()), Some(true));
        assert_eq!(trainable(&state), [] as [u32; 0]);
    }

    #[test]
    fn a_withdrawn_definition_or_table_leaves_nothing_offered() {
        let mut state = table();
        state.apply(&Update::Definition { id: 11, rank: None });
        assert!(state.definition(11).is_none());
        // Rank 10's follower is gone, but the profile still names it.
        assert_eq!(state.owned(state.definition(10).unwrap()), Some(true));
        assert_eq!(trainable(&state), [20]);
        // A definition naming another id is withdrawn, not kept.
        state.apply(&Update::Definition {
            id: 20,
            rank: Some(rank(21, -1)),
        });
        assert!(state.definition(20).is_none());
        assert!(state.definition(21).is_none());
        state.apply(&Update::DefinitionsUnknown);
        assert!(state.definition(10).is_none());
        assert_eq!(trainable(&state), [] as [u32; 0]);
    }

    #[test]
    fn points_spent_follow_the_owned_ranks_the_server_lists_after_the_profile() {
        let mut state = State::default();
        assert_eq!(state.spent(), None);
        let owned = |ranks: &[(u32, u32)]| {
            Update::Selections(Some(
                ranks
                    .iter()
                    .map(|&(id, value)| Selection { id, value })
                    .collect(),
            ))
        };
        // The profile's selections carry ranks. Its points come right after.
        state.apply(&owned(&[(10, 3)]));
        state.apply(&Update::Points(Some(Points {
            aapoints_spent: 6,
            aapoints: 5,
            exp_aa: 0,
        })));
        assert_eq!(state.spent(), Some(6));
        // A purchase brings the owned ranks with their total costs, then the
        // points left.
        state.apply(&owned(&[(12, 6), (40, 2)]));
        assert_eq!(state.spent(), Some(8));
        state.apply(&Update::Progress(Some(Progress {
            experience: 0,
            unspent: 3,
            percentage: 100,
        })));
        assert_eq!((state.spent(), state.unspent()), (Some(8), Some(3)));
        state.apply(&owned(&[]));
        assert_eq!(state.spent(), Some(0));
        state.apply(&Update::Selections(None));
        assert_eq!(state.spent(), None);
    }

    #[test]
    fn points_experience_and_timers_are_kept_as_sent() {
        let mut state = State::default();
        assert_eq!(state.unspent(), None);
        let points = Points {
            aapoints_spent: 7,
            aapoints: 3,
            exp_aa: 1_000,
        };
        state.apply(&Update::Points(Some(points)));
        assert_eq!(state.points(), Some(&points));
        assert_eq!(state.unspent(), Some(3));
        // The latest experience update says the unspent points after.
        let progress = Progress {
            experience: 165,
            unspent: 2,
            percentage: 100,
        };
        state.apply(&Update::Progress(Some(progress)));
        assert_eq!(state.progress(), Some(&progress));
        assert_eq!(state.unspent(), Some(2));
        assert_eq!(state.points(), Some(&points));
        state.apply(&Update::Progress(None));
        assert_eq!(state.progress(), None);
        assert_eq!(state.unspent(), None);
        // Each timer id keeps its latest timer.
        for (ability, begin) in [(5, 10), (6, 20), (5, 30)] {
            state.apply(&Update::Timer(Timer {
                begin,
                ability,
                end: begin,
            }));
        }
        let timers: Vec<_> = state
            .timers()
            .map(|timer| (timer.ability, timer.begin))
            .collect();
        assert_eq!(timers, [(5, 30), (6, 20)]);
        state.apply(&Update::Unknown);
        assert_eq!(state.timers().count(), 0);
        assert_eq!(state.points(), None);
        assert_eq!(state.unspent(), None);
    }

    #[test]
    fn the_timer_bound_keeps_known_ids_and_drops_new_ones() {
        let mut state = State::default();
        let timer = |ability, begin| Timer {
            begin,
            ability,
            end: 0,
        };
        for ability in 0..u32::try_from(MAX_TIMERS).unwrap() {
            state.apply(&Update::Timer(timer(ability, 1)));
        }
        state.apply(&Update::Timer(timer(u32::MAX, 1)));
        assert_eq!(state.timers().count(), MAX_TIMERS);
        assert!(state.timers().all(|timer| timer.ability != u32::MAX));
        state.apply(&Update::Timer(timer(0, 2)));
        assert_eq!(state.timers().next().map(|timer| timer.begin), Some(2));
    }

    #[test]
    fn eqmac_facts_are_kept_as_sent_beside_titaniums() {
        let mut state = State::default();
        let ranks = MacRanks {
            spent: 4,
            ranks: vec![MacRank { id: 211, value: 3 }],
        };
        state.apply(&Update::MacRanks(Some(ranks.clone())));
        state.apply(&Update::MacSelections(Some(vec![MacRank {
            id: 12,
            value: 48,
        }])));
        let points = MacPoints {
            aapoints: 2,
            exp_aa: 9,
            per_aa: 50,
        };
        state.apply(&Update::MacPoints(Some(points)));
        let progress = MacProgress {
            experience: 100,
            unspent: 2,
            percentage: 50,
        };
        state.apply(&Update::MacProgress(Some(progress)));
        for (ability, begin) in [(12, 1), (12, 5)] {
            state.apply(&Update::MacTimer(MacTimer {
                begin,
                ability,
                end: 0,
            }));
        }
        assert_eq!(state.mac_ranks(), Some(&ranks));
        assert_eq!(
            state.mac_selections(),
            Some(&[MacRank { id: 12, value: 48 }][..])
        );
        assert_eq!(state.mac_points(), Some(&points));
        assert_eq!(state.mac_progress(), Some(&progress));
        let timers: Vec<_> = state.mac_timers().map(|timer| timer.begin).collect();
        assert_eq!(timers, [5]);
        // EQMac facts tell no Titanium effects.
        assert!(state.effects(2, 60).is_none());
        assert_eq!(state.unspent(), None);
        state.apply(&Update::MacRanks(None));
        assert_eq!(state.mac_ranks(), None);
        state.apply(&Update::Unknown);
        assert_eq!(state.mac_selections(), None);
        assert_eq!(state.mac_timers().count(), 0);
    }
}

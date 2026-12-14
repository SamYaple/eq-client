use super::{Filter, choices};
use crate::{hud::messages::Messages, windows::WindowId};
use bevy::prelude::*;
use eq_client_core::{bazaar::BazaarCriteria, world::ClientWorld};

/// An authored text field; the same identities tag fallback controls.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    MinPrice,
    MaxPrice,
    MinLevel,
    MaxLevel,
}

impl Field {
    pub(crate) const ALL: [Self; 5] = [
        Self::Name,
        Self::MinPrice,
        Self::MaxPrice,
        Self::MinLevel,
        Self::MaxLevel,
    ];
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Name => "BZR_ItemNameInput",
            Self::MinPrice => "BZR_MinPriceInput",
            Self::MaxPrice => "BZR_MaxPriceInput",
            Self::MinLevel => "BZR_MinLevelInput",
            Self::MaxLevel => "BZR_MaxLevelInput",
        }
    }
    pub(crate) fn of(owner: WindowId, id: Option<&str>) -> Option<Self> {
        (owner == WindowId::BazaarSearch).then_some(())?;
        Self::ALL.into_iter().find(|field| Some(field.id()) == id)
    }
    const fn index(self) -> usize {
        match self {
            Self::Name => 0,
            Self::MinPrice => 1,
            Self::MaxPrice => 2,
            Self::MinLevel => 3,
            Self::MaxLevel => 4,
        }
    }
    pub(crate) const fn limit(self) -> usize {
        match self {
            Self::Name => 30,
            Self::MinPrice | Self::MaxPrice => 7,
            Self::MinLevel | Self::MaxLevel => 2,
        }
    }
    pub(super) fn accepts(self, c: char) -> bool {
        if self == Self::Name {
            !c.is_control()
        } else {
            c.is_ascii_digit()
        }
    }
}

/// Editor-only handoff/readiness state; independent of trader/request state.
pub(super) struct EditInput {
    pub(super) ready: bool,
    pub(super) suppress_edges: bool,
}

impl Default for EditInput {
    fn default() -> Self {
        Self {
            ready: true,
            suppress_edges: false,
        }
    }
}

/// The UI owns local input, never server membership or transaction state.
#[derive(Resource)]
pub(crate) struct Form {
    words: [String; 5],
    selected: [Option<u32>; 5],
    trader: Option<(u16, u64)>,
    stale_trader: bool,
    pub(super) editing: Option<Field>,
    pub(super) submit: bool,
    pub(super) input: EditInput,
    pub(super) feedback: Option<String>,
    scope: Option<(u64, Option<u64>)>,
    displayed: bool,
    opened: Option<Opened>,
}

struct Opened {
    filter: Filter,
    scope: Option<(u64, Option<u64>)>,
    values: Vec<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
    Any,
    Code(u32),
    Trader(u16, u64),
}

impl Default for Form {
    fn default() -> Self {
        Self {
            words: [
                String::new(),
                "0".into(),
                String::new(),
                "1".into(),
                "70".into(),
            ],
            selected: [None; 5],
            trader: None,
            stale_trader: false,
            editing: None,
            submit: false,
            input: EditInput::default(),
            feedback: None,
            scope: None,
            displayed: false,
            opened: None,
        }
    }
}

impl Form {
    #[cfg(test)]
    pub(crate) fn editor_input_state(&self) -> (Option<&'static str>, bool) {
        (self.editing.map(Field::id), self.input.suppress_edges)
    }

    pub(super) fn follow(&mut self, connection: u64, world: &ClientWorld) -> bool {
        let scope = Some((connection, world.session_id()));
        let changed = self.scope != scope;
        if changed {
            *self = Self {
                scope,
                ..Self::default()
            };
        }
        if self.trader.is_some_and(|(id, incarnation)| {
            !world.bazaar_traders().contains(&id)
                || world
                    .spawn(id)
                    .is_none_or(|spawn| spawn.incarnation != incarnation)
        }) {
            // Do not silently turn an explicit trader filter into Any when
            // the old incarnation disappears while a button is held.
            self.stale_trader = true;
            self.opened = None;
        }
        changed
    }

    pub(super) fn reset(&mut self) {
        let scope = self.scope;
        let displayed = self.displayed;
        *self = Self {
            scope,
            displayed,
            ..Self::default()
        };
    }

    /// Remember a real hidden state before a later route opens the window.
    pub(super) const fn hidden(&mut self) {
        self.displayed = false;
    }

    /// Observe the settled visibility after routing, without owning any window.
    pub(super) fn show(&mut self, displayed: bool) {
        if displayed && !self.displayed {
            self.reopen();
        }
        self.displayed = displayed;
    }

    /// Showing the hidden search window restores only its numeric drafts.
    /// Keep the client's safe open upper price bound; explicit Reset still
    /// owns the name and other filters.
    fn reopen(&mut self) {
        let defaults = Self::default();
        for field in [
            Field::MinPrice,
            Field::MaxPrice,
            Field::MinLevel,
            Field::MaxLevel,
        ] {
            self.words[field.index()].clone_from(&defaults.words[field.index()]);
        }
        // A newly shown form never submits a hidden editor's queued Enter.
        self.submit = false;
    }

    pub(super) fn refresh_traders(&mut self) {
        // Rebuild from received signs on the next open; never request a list or
        // retain an index into a changing list. Keep an exact selected identity.
        self.opened = None;
    }

    pub(super) const fn scope(&self) -> Option<(u64, Option<u64>)> {
        self.scope
    }

    pub(crate) fn words(&self, field: Field) -> &str {
        &self.words[field.index()]
    }
    pub(super) fn words_mut(&mut self, field: Field) -> &mut String {
        &mut self.words[field.index()]
    }

    /// An empty/zero price is the existing open bound, not a rounded amount.
    fn number(&self, field: Field, price: bool) -> anyhow::Result<Option<u32>> {
        let text = self.words(field);
        if text.is_empty() {
            return Ok(None);
        }
        anyhow::ensure!(
            text.bytes().all(|byte| byte.is_ascii_digit()),
            "Enter a whole number"
        );
        let value = text.parse::<u32>()?;
        Ok((!price || value != 0).then_some(value))
    }

    pub(crate) fn criteria(&self) -> anyhow::Result<BazaarCriteria> {
        for field in Field::ALL {
            anyhow::ensure!(
                self.words(field).chars().count() <= field.limit(),
                "Search field exceeds its input limit"
            );
        }
        anyhow::ensure!(
            !self.stale_trader,
            "The selected trader changed; choose a trader again"
        );
        let criteria = BazaarCriteria {
            trader: self.trader.map(|(id, _)| id),
            name: self.words(Field::Name).to_owned(),
            item_type: self.selected[0],
            class: self.selected[1],
            race: self.selected[2],
            stat: self.selected[3],
            slot: self.selected[4],
            min_platinum: self.number(Field::MinPrice, true)?,
            max_platinum: self.number(Field::MaxPrice, true)?,
            min_level: self.number(Field::MinLevel, false)?,
            max_level: self.number(Field::MaxLevel, false)?,
        };
        eq_client_core::bazaar::search(&criteria)?;
        Ok(criteria)
    }

    fn entries(
        filter: Filter,
        world: &ClientWorld,
        messages: Option<&Messages>,
    ) -> Vec<(Value, String)> {
        let (any, table) = choices::table(filter);
        let label = |id| {
            messages
                .and_then(|m| m.argument_free(id))
                .map_or_else(|| format!("[{id}]"), str::to_owned)
        };
        let mut entries = vec![(Value::Any, label(any))];
        if filter == Filter::Trader {
            let mut traders: Vec<_> = world
                .bazaar_traders()
                .into_iter()
                .filter_map(|id| {
                    world.spawn(id).map(|spawn| {
                        (
                            Value::Trader(id, spawn.incarnation),
                            eq_client_core::entities::display_name(&spawn.state.name),
                        )
                    })
                })
                .collect();
            traders.sort_by_cached_key(|entry| entry.1.to_ascii_lowercase());
            entries.extend(traders);
        } else {
            entries.extend(
                table
                    .iter()
                    .map(|(code, id)| (Value::Code(*code), label(*id))),
            );
        }
        entries
    }

    /// Capture exact value/incarnation choices when the ordinary dropdown opens.
    pub(crate) fn open_choices(
        &mut self,
        filter: Filter,
        world: &ClientWorld,
        messages: Option<&Messages>,
    ) -> Vec<String> {
        let entries = Self::entries(filter, world, messages);
        self.opened = Some(Opened {
            filter,
            scope: self.scope,
            values: entries.iter().map(|(value, _)| *value).collect(),
        });
        entries.into_iter().map(|(_, label)| label).collect()
    }

    pub(crate) fn choose(&mut self, filter: Filter, index: usize, world: &ClientWorld) -> bool {
        let Some(opened) = self.opened.take() else {
            return false;
        };
        if opened.filter != filter
            || opened.scope != self.scope
            || self.scope.is_none_or(|(_, id)| id != world.session_id())
        {
            return false;
        }
        let Some(value) = opened.values.get(index).copied() else {
            return false;
        };
        match (filter, value) {
            (Filter::Trader, Value::Any) => {
                self.trader = None;
                self.stale_trader = false;
            }
            (Filter::Trader, Value::Trader(id, incarnation)) => {
                if !world.bazaar_traders().contains(&id)
                    || world
                        .spawn(id)
                        .is_none_or(|spawn| spawn.incarnation != incarnation)
                {
                    return false;
                }
                self.trader = Some((id, incarnation));
                self.stale_trader = false;
            }
            (filter, Value::Any) => {
                if let Some(index) = filter.index() {
                    self.selected[index] = None;
                }
            }
            (filter, Value::Code(code)) => {
                if let Some(index) = filter.index() {
                    self.selected[index] = Some(code);
                }
            }
            _ => return false,
        }
        self.feedback = None;
        true
    }

    pub(crate) fn chosen(
        &self,
        filter: Filter,
        world: &ClientWorld,
        messages: Option<&Messages>,
    ) -> String {
        if filter == Filter::Trader && self.stale_trader {
            return "Choose trader again".into();
        }
        let value = if filter == Filter::Trader {
            self.trader
                .map_or(Value::Any, |(id, inc)| Value::Trader(id, inc))
        } else {
            filter
                .index()
                .and_then(|i| self.selected[i])
                .map_or(Value::Any, Value::Code)
        };
        let entries = Self::entries(filter, world, messages);
        entries
            .iter()
            .find(|(key, _)| *key == value)
            .or_else(|| entries.first())
            .map_or_else(String::new, |(_, label)| label.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bazaar_form_default_is_unbounded_price_and_explicit_seventy() {
        let form = Form::default();
        let criteria = form.criteria().unwrap();
        assert_eq!(
            (
                criteria.min_platinum,
                criteria.max_platinum,
                criteria.min_level,
                criteria.max_level
            ),
            (None, None, Some(1), Some(70))
        );
        let packet = eq_client_core::bazaar::search(&criteria).unwrap();
        assert_eq!(&packet[92..100], &[0; 8]);
        assert_eq!(&packet[104..108], &70u32.to_le_bytes());
    }

    #[test]
    fn bazaar_form_never_truncates_or_relaxes_explicit_price_and_level_bounds() {
        for (field, text) in [
            (Field::MaxPrice, "4294968"),
            (Field::MaxPrice, "9999999"),
            (Field::MinPrice, "1.5"),
            (Field::MaxLevel, "0"),
            (Field::MaxLevel, "101"),
            (Field::Name, "非ASCII"),
        ] {
            let mut form = Form::default();
            *form.words_mut(field) = text.into();
            assert!(form.criteria().is_err(), "{field:?}");
        }
        let mut form = Form::default();
        *form.words_mut(Field::MaxPrice) = "4294967".into();
        assert_eq!(form.criteria().unwrap().max_platinum, Some(4_294_967));
        *form.words_mut(Field::MinPrice) = "2".into();
        *form.words_mut(Field::MaxPrice) = "1".into();
        assert!(form.criteria().is_err());
    }

    #[test]
    fn bazaar_native_filter_codes_keep_any_and_stat_zero_distinct() {
        let world = ClientWorld::default();
        let mut form = Form::default();
        form.follow(1, &world);
        form.open_choices(Filter::Stat, &world, None);
        let (_, table) = choices::table(Filter::Stat);
        let index = table.iter().position(|(code, _)| *code == 0).unwrap() + 1;
        assert!(form.choose(Filter::Stat, index, &world));
        assert_eq!(form.criteria().unwrap().stat, Some(0));
        form.open_choices(Filter::Stat, &world, None);
        assert!(form.choose(Filter::Stat, 0, &world));
        assert_eq!(form.criteria().unwrap().stat, None);
        let (_, races) = choices::table(Filter::Race);
        assert!(races.contains(&(15, 330)));
        assert!(!races.iter().any(|(code, _)| *code == 330));
    }

    #[test]
    fn bazaar_dropdown_values_from_an_old_connection_are_inert() {
        let world = ClientWorld::default();
        let mut form = Form::default();
        form.follow(1, &world);
        form.open_choices(Filter::Class, &world, None);
        form.follow(2, &world);
        assert!(!form.choose(Filter::Class, 1, &world));
        assert_eq!(form.criteria().unwrap().class, None);
    }
}

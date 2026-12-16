//! Interactive point purchases using admission-stamped received offers.
pub(crate) mod aa_skin;

use eq_client_core::alternate_advancement::AdvancementCommand;
use eq_client_core::purchases::PurchaseCommand;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use eq_client_assets::{db_strings::DbStrings, ui::InstalledClient};
use eq_client_core::{
    Capability, ClientCommand,
    options::Toggle,
    purchases::{Action, Update, leadership_cost, leadership_prerequisite},
    world::ClientWorld,
};

use crate::{
    confirm::{Asked, Question},
    online::OnlineState,
    options::OptionsState,
    outbox::Outbox,
    theme::{self, Size},
    windows::{self, Shown, WindowId},
};

const WINDOWS: [WindowId; 3] = [
    WindowId::AlternateAdvancement,
    WindowId::AdventureMerchant,
    WindowId::Leadership,
];
const AA_WAIT: Duration = Duration::from_secs(5);
/// Room for the points line, "Waiting for the server." or a result, and a
/// wrapped result.
const STATUS_HEIGHT: f32 = 44.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purchase {
    Aa { rank: u32, cost: u32 },
    Points(Action),
}

impl Purchase {
    const fn window(self) -> WindowId {
        match self {
            Self::Aa { .. } => WindowId::AlternateAdvancement,
            Self::Points(Action::TrainLeadership { .. }) => WindowId::Leadership,
            Self::Points(Action::BuyAdventure { .. } | Action::OpenAdventure { .. }) => {
                WindowId::AdventureMerchant
            }
        }
    }

    const fn toggle(self) -> Toggle {
        match self {
            Self::Aa { .. } => Toggle::FastAaPurchase,
            Self::Points(Action::TrainLeadership { .. }) => Toggle::FastLeadershipPurchase,
            Self::Points(Action::BuyAdventure { .. } | Action::OpenAdventure { .. }) => {
                Toggle::FastAdventurePurchase
            }
        }
    }
}

/// A confirmation belongs to an exact received offer in one admission.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OfferKey {
    session: u64,
    purchase: Purchase,
}

struct Submitted {
    key: OfferKey,
    at: Instant,
    previous_result: Option<u64>,
}

#[derive(Resource, Default)]
pub(crate) struct PurchaseState {
    /// Each window's selected row, which its buy button acts on.
    selected: Vec<(WindowId, RowId)>,
    asking: Option<OfferKey>,
    submitted: Option<Submitted>,
    shown_catalog: Option<(u64, u64)>,
    feedback: Option<(u64, WindowId, String)>,
}

#[derive(Resource, Default)]
pub(crate) struct Titles(Option<DbStrings>);

impl Titles {
    pub(crate) fn load(folder: Option<&std::path::Path>, client: InstalledClient) -> Self {
        Self(folder.and_then(|folder| DbStrings::read(folder, client).ok()))
    }

    #[cfg(test)]
    pub(crate) fn parse(text: &str) -> Self {
        Self(Some(DbStrings::parse(text)))
    }

    pub(crate) fn spell_description(&self, id: u32) -> Option<&str> {
        self.0.as_ref()?.text(6, id)
    }

    fn aa(&self, rank: &eq_client_core::alternate_advancement::Rank) -> String {
        self.0
            .as_ref()
            .and_then(|strings| strings.aa_title(rank.title_sid))
            .map_or_else(|| format!("Rank {}", rank.id), str::to_owned)
    }
}

#[derive(Component)]
pub(crate) struct Frame(WindowId);

/// What a row stands for, kept while its rank or price changes, so a
/// selection stays on its row after a purchase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowId {
    Aa {
        session: u64,
        ability: eq_client_core::alternate_advancement::Ability,
    },
    Adventure(u32),
    Leadership(u8),
}

/// Leadership distinguishes owned ranks. AA uses eligibility for every cell,
/// including an owned ability whose next rank cannot currently be trained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Owned,
    Buyable,
    Unavailable,
    Advancement(bool),
}

impl Tone {
    const fn ink(self) -> Color {
        match self {
            Self::Owned => theme::INK_WARM,
            Self::Buyable => theme::INK_BRIGHT,
            Self::Unavailable => theme::INK_DIM,
            Self::Advancement(true) => Color::WHITE,
            Self::Advancement(false) => Color::srgb_u8(192, 192, 192),
        }
    }
}

/// One row of a purchase list. A row with no key is shown in its place but
/// its window's buy button stays off while it is selected: a leadership
/// ability at its top rank, one whose prerequisite isn't owned yet, or one
/// the points don't cover.
#[derive(Debug, PartialEq, Eq)]
struct Offer {
    id: RowId,
    key: Option<OfferKey>,
    caption: String,
    tone: Tone,
}

/// A window's rows. Only rows live here, so the status lines above never
/// move them, and buying never adds or removes a leadership row.
#[derive(Component)]
pub(crate) struct List {
    window: WindowId,
    drawn: Option<Vec<Offer>>,
}

/// A row: pressing it only selects it, as a list row does in the official
/// window, so a double-click on a row never buys.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Row {
    window: WindowId,
    id: RowId,
}

/// A window's buy button, which buys a rank or unit of the selected row as
/// the button is let go. It is off while that row can't be bought and while
/// a purchase is out, so the second click of a double-click buys nothing
/// until the server has answered the first.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct BuyButton(pub(crate) WindowId);

/// A window's points line, the outstanding purchase and its result, in a
/// fixed area above the rows.
#[derive(Component)]
pub(crate) struct Status(WindowId);

pub(crate) fn aa_available(world: &ClientWorld) -> bool {
    let titanium = crate::generations::dialect(world.generation()).aa_purchases;
    titanium && world.connected() && world.can(Capability::AlternateAdvancement)
}

/// Opening the AA window never grants permission to train or activate a rank.
pub(crate) fn aa_window_available(world: &ClientWorld) -> bool {
    if !crate::generations::dialect(world.generation()).aa_profile_window {
        return aa_available(world);
    }
    world.in_world()
        && world.player().is_some_and(|player| {
            player
                .titanium_profile_expansions
                .is_some_and(|mask| mask.0 & 0x04 != 0)
                || player.titanium_aa_game_master == Some(true)
        })
}

pub(crate) fn aa_trainable(
    world: &ClientWorld,
    rank: &eq_client_core::alternate_advancement::Rank,
) -> bool {
    world.player().is_some_and(|player| {
        world.alternate_advancement().can_train_for(
            rank,
            player.class,
            player.level,
            world.expansions().map(|mask| mask.0),
        )
    })
}

fn available(world: &ClientWorld, window: WindowId) -> bool {
    match window {
        WindowId::AlternateAdvancement => aa_available(world),
        WindowId::Leadership | WindowId::AdventureMerchant => {
            world.connected() && world.can(Capability::PointPurchases)
        }
        _ => false,
    }
}

fn current(world: &ClientWorld, key: OfferKey) -> bool {
    if !available(world, key.purchase.window()) || world.session_id() != Some(key.session) {
        return false;
    }
    let points = world.point_purchases();
    match key.purchase {
        Purchase::Aa { rank, cost } => world
            .alternate_advancement()
            .definition(rank)
            .is_some_and(|offer| offer.cost == cost && aa_trainable(world, offer)),
        Purchase::Points(Action::TrainLeadership {
            ability,
            rank,
            cost,
        }) => {
            points
                .leadership
                .filter(|ranks| leadership_prerequisite(ability, ranks))
                .and_then(|ranks| ranks.get(usize::from(ability)).copied())
                == Some(rank)
                && leadership_cost(ability, rank) == Some(cost)
                && points
                    .leadership_points
                    .and_then(|points| points.get(usize::from(ability / 16)).copied())
                    .is_some_and(|points| points >= u32::from(cost))
        }
        Purchase::Points(Action::BuyAdventure {
            merchant,
            revision,
            item,
            cost,
        }) => points.catalog.as_ref().is_some_and(|catalog| {
            catalog.merchant == merchant
                && catalog.revision == revision
                && catalog
                    .offers
                    .iter()
                    .any(|offer| offer.item == item && offer.cost == cost)
        }),
        Purchase::Points(Action::OpenAdventure { .. }) => false,
    }
}

pub(crate) fn question(world: &ClientWorld, key: OfferKey, titles: Option<&Titles>) -> String {
    if !current(world, key) {
        return "This offer is no longer available.".to_owned();
    }
    match key.purchase {
        Purchase::Aa { rank, cost } => {
            let name = world
                .alternate_advancement()
                .definition(rank)
                .zip(titles)
                .map_or_else(|| format!("rank {rank}"), |(rank, titles)| titles.aa(rank));
            format!("Train {name} for {cost} ability points?")
        }
        Purchase::Points(Action::BuyAdventure { item, cost, .. }) => {
            let name = world
                .point_purchases()
                .catalog
                .as_ref()
                .and_then(|catalog| catalog.offers.iter().find(|offer| offer.item == item))
                .map_or("this item", |offer| offer.name.as_str());
            format!("Buy {name} for {cost} adventure points?")
        }
        Purchase::Points(Action::TrainLeadership {
            ability,
            rank,
            cost,
        }) => {
            format!(
                "Train {} rank {} for {cost} leadership points?",
                leadership_name(ability),
                rank + 1
            )
        }
        Purchase::Points(Action::OpenAdventure { .. }) => String::new(),
    }
}

impl PurchaseState {
    fn append_feedback(&self, words: &mut String, which: WindowId, session: u64) {
        if self
            .submitted
            .as_ref()
            .is_some_and(|submitted| submitted.key.purchase.window() == which)
        {
            words.push_str("\nWaiting for the server.");
        }
        if let Some((_, _, feedback)) = self
            .feedback
            .as_ref()
            .filter(|(visit, window, _)| *visit == session && *window == which)
        {
            words.push('\n');
            words.push_str(feedback);
        }
    }

    fn selection(&self, window: WindowId) -> Option<RowId> {
        self.selected
            .iter()
            .find(|(selected, _)| *selected == window)
            .map(|(_, id)| *id)
    }

    fn select(&mut self, window: WindowId, id: RowId) {
        self.selected.retain(|(selected, _)| *selected != window);
        self.selected.push((window, id));
    }

    /// The offer the window's buy button would buy now, if any.
    fn chosen(&self, world: &ClientWorld, window: WindowId) -> Option<OfferKey> {
        let id = self.selection(window)?;
        let session = world.session_id()?;
        if let RowId::Aa {
            session: selected,
            ability,
        } = id
        {
            let rank = world
                .alternate_advancement()
                .ability_rows()
                .find(|row| row.ability == ability)?
                .next?;
            let cost = rank.cost;
            let key = OfferKey {
                session: selected,
                purchase: Purchase::Aa {
                    rank: rank.id,
                    cost,
                },
            };
            return current(world, key).then_some(key);
        }
        display(world, window, &Titles::default(), session)
            .1
            .into_iter()
            .find(|offer| offer.id == id)?
            .key
            .filter(|&key| current(world, key))
    }

    /// Whether the window's buy button is on.
    fn buyable(&self, world: &ClientWorld, window: WindowId) -> bool {
        self.asking.is_none() && self.submitted.is_none() && self.chosen(world, window).is_some()
    }

    fn submit(&mut self, world: &ClientWorld, outbox: &Outbox, key: OfferKey, now: Instant) {
        if self.submitted.is_some() || !current(world, key) {
            return;
        }
        self.feedback = None;
        if outbox
            .post(world, |stamp| match key.purchase {
                Purchase::Aa { rank, .. } => ClientCommand::Advancement(
                    stamp.on(AdvancementCommand::Train { rank_id: rank }),
                ),
                Purchase::Points(action) => {
                    ClientCommand::Purchase(stamp.on(PurchaseCommand::Points { action }))
                }
            })
            .is_ok()
        {
            self.submitted = Some(Submitted {
                key,
                at: now,
                previous_result: world
                    .point_purchases()
                    .outcome
                    .as_ref()
                    .map(|(revision, _)| *revision),
            });
        }
    }

    fn reconcile(&mut self, world: &ClientWorld, now: Instant) {
        let Some(submitted) = self.submitted.as_ref() else {
            return;
        };
        let key = submitted.key;
        if world.session_id() != Some(key.session) {
            self.submitted = None;
            return;
        }
        let result = match key.purchase {
            Purchase::Aa { rank, .. } => world
                .alternate_advancement()
                .selections()
                .filter(|received| received.iter().any(|entry| entry.id == rank))
                .map(|_| "Trained rank received from the server.".to_owned()),
            Purchase::Points(action) => world
                .point_purchases()
                .outcome
                .as_ref()
                .filter(|(revision, _)| Some(*revision) != submitted.previous_result)
                .and_then(|(_, result)| point_result(action, result)),
        };
        if let Some(result) = result.or_else(|| {
            (now.saturating_duration_since(submitted.at) >= AA_WAIT)
                .then(|| "No matching result received. The purchase outcome is unknown.".to_owned())
        }) {
            self.submitted = None;
            self.feedback = Some((key.session, key.purchase.window(), result));
        }
    }
}

fn point_result(action: Action, result: &Update) -> Option<String> {
    match (action, result) {
        (
            Action::TrainLeadership { ability, rank, .. },
            Update::LeadershipRank {
                ability: received,
                rank: new_rank,
                ..
            },
        ) if ability == *received && rank.checked_add(1) == Some(*new_rank) => {
            Some("New leadership rank and remaining points received.".to_owned())
        }
        (Action::BuyAdventure { item, .. }, Update::AdventureReceived(received))
            if item == *received =>
        {
            Some("The selected item and matching new adventure point balance arrived.".to_owned())
        }
        (want, Update::Refused(received, reason)) if want == *received => Some(reason.clone()),
        (want, Update::NoAnswer(received)) if want == *received => {
            Some("No matching result received. The purchase outcome is unknown.".to_owned())
        }
        _ => None,
    }
}

/// Queues the native right-click request; the catalog response opens the window.
pub(super) fn open_adventure(
    world: &ClientWorld,
    outbox: &Outbox,
    merchant: u16,
) -> Result<(), &'static str> {
    outbox
        .post(world, |stamp| {
            ClientCommand::Purchase(stamp.on(PurchaseCommand::Points {
                action: Action::OpenAdventure { merchant },
            }))
        })
        .map_err(crate::outbox::Refusal::text)
}

#[allow(clippy::too_many_arguments)] // ECS system parameters.
pub(crate) fn input(
    (rows, tabs): (
        crate::clicks::Clicks<Row>,
        crate::clicks::Clicks<crate::skinned::SkinTab>,
    ),
    buttons: crate::clicks::Clicks<BuyButton>,
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    options: Res<OptionsState>,
    shown: Res<Shown>,
    mut asked: ResMut<Asked>,
    mut purchases: ResMut<PurchaseState>,
    real: crate::real_clock::RealClock,
) {
    let world = online.world();
    purchases.reconcile(world, real.now());
    if tabs
        .iter()
        .any(|tab| tab.window == WindowId::AlternateAdvancement)
    {
        purchases
            .selected
            .retain(|(window, _)| *window != WindowId::AlternateAdvancement);
    }
    for row in rows.iter().filter(|row| shown.displayed(row.window)) {
        purchases.select(row.window, row.id);
    }
    if let Some(key) = purchases.asking {
        let question = Question::Purchase(key);
        let open = shown.displayed(key.purchase.window());
        if let Some(confirmed) = asked.answer(question) {
            purchases.asking = None;
            if confirmed && open {
                purchases.submit(world, &outbox, key, real.now());
            }
            return;
        }
        if !open || !current(world, key) {
            if asked.question() == Some(question) {
                asked.withdraw();
            }
            purchases.asking = None;
        }
    }
    if purchases.asking.is_some() || purchases.submitted.is_some() {
        return;
    }
    if let Some(key) = buttons
        .iter()
        .filter(|button| shown.displayed(button.0))
        .find_map(|button| purchases.chosen(world, button.0))
    {
        if options.on(key.purchase.toggle()) {
            purchases.submit(world, &outbox, key, real.now());
        } else if asked.ask(Question::Purchase(key)) {
            purchases.asking = Some(key);
        }
    }
}

pub(crate) fn window(
    mut commands: Commands,
    online: Res<OnlineState>,
    mut shown: ResMut<Shown>,
    mut state: ResMut<PurchaseState>,
    escape: Option<Res<crate::escape::Escape>>,
    frames: Query<(Entity, &Frame)>,
) {
    let world = online.world();
    let catalog = world.session_id().zip(
        world
            .point_purchases()
            .catalog
            .as_ref()
            .map(|catalog| catalog.revision),
    );
    if catalog.is_some() && catalog != state.shown_catalog {
        shown.open(WindowId::AdventureMerchant);
        state.shown_catalog = catalog;
    }
    if escape.as_deref() == Some(&crate::escape::Escape::Close(WindowId::AdventureMerchant)) {
        shown.close(WindowId::AdventureMerchant);
    }
    for window in WINDOWS {
        let supported = if window == WindowId::AlternateAdvancement {
            aa_window_available(world)
        } else {
            available(world, window)
        };
        shown.available(window, supported);
        if !supported || (window == WindowId::AdventureMerchant && catalog.is_none()) {
            shown.close(window);
        }
        let existing = frames.iter().find(|(_, frame)| frame.0 == window);
        if !shown.displayed(window) {
            if let Some((entity, _)) = existing {
                commands.entity(entity).despawn();
            }
        } else if existing.is_none() {
            frame(&mut commands, window);
        }
    }
}

fn frame(commands: &mut Commands, window: WindowId) {
    let frame = windows::frame(
        commands,
        window,
        Node {
            width: px(390),
            height: px(340),
            ..default()
        },
    );
    commands
        .entity(frame)
        .insert(Frame(window))
        .with_children(|frame| {
            frame.spawn((
                Status(window),
                Node {
                    overflow: Overflow::clip(),
                    ..crate::skinned::at(8.0, 28.0, 374.0, STATUS_HEIGHT)
                },
                theme::text(String::new(), Size::Small, theme::INK_BRIGHT),
            ));
            let top = 28.0 + STATUS_HEIGHT + 4.0;
            frame.spawn((
                List {
                    window,
                    drawn: None,
                },
                windows::KeepsPress,
                windows::pointer::TakesWheel,
                ScrollPosition::default(),
                Node {
                    overflow: Overflow::scroll_y(),
                    flex_direction: FlexDirection::Column,
                    ..crate::skinned::at(8.0, top, 374.0, 300.0 - top)
                },
                BackgroundColor(theme::INSET),
            ));
            let words = if window == WindowId::AlternateAdvancement {
                "Train"
            } else {
                "Purchase"
            };
            frame
                .spawn((
                    Button,
                    BuyButton(window),
                    Node {
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..crate::skinned::at(8.0, 306.0, 110.0, 26.0)
                    },
                    BackgroundColor(theme::BUTTON),
                ))
                .with_child(theme::text(words, Size::Small, theme::INK_BRIGHT));
        });
}

fn leadership_name(ability: u8) -> &'static str {
    match ability {
        0 | 16 => "Mark NPC",
        1 | 17 => "NPC Health",
        3 | 19 => "Delegate Main Assist",
        4 | 20 => "Delegate Mark NPC",
        6 => "Inspect Buffs",
        8 | 23 => "Spell Awareness",
        9 | 24 => "Offense Enhancement",
        10 | 25 => "Mana Enhancement",
        11 | 26 => "Health Enhancement",
        12 | 27 => "Health Regeneration",
        13 | 28 => "Find Path to PC",
        14 | 29 => "Health of Target's Target",
        _ => "Leadership ability",
    }
}

/// A leadership ability's row, shown whatever its rank, as the official
/// window builds its rows once and only rewrites their columns: name,
/// "rank/max", and the next rank's cost or "--" at the top rank.
fn leadership_row(
    ability: u8,
    ranks: &[u8; 32],
    points: Option<[u32; 2]>,
    session: u64,
) -> Option<Offer> {
    let top = (0..=u8::MAX)
        .take_while(|&rank| leadership_cost(ability, rank).is_some())
        .count();
    if top == 0 {
        return None;
    }
    let kind = if ability < 16 { "Group" } else { "Raid" };
    let rank = ranks[usize::from(ability)];
    let cost = leadership_cost(ability, rank);
    let price = cost.map_or_else(|| "--".to_owned(), |cost| format!("{cost} points"));
    let caption = format!(
        "{kind} · {} · {rank}/{top} · {price}",
        leadership_name(ability)
    );
    let key = cost
        .filter(|&cost| {
            leadership_prerequisite(ability, ranks)
                && points
                    .and_then(|points| points.get(usize::from(ability / 16)).copied())
                    .is_some_and(|points| points >= u32::from(cost))
        })
        .map(|cost| OfferKey {
            session,
            purchase: Purchase::Points(Action::TrainLeadership {
                ability,
                rank,
                cost,
            }),
        });
    let tone = if rank > 0 {
        Tone::Owned
    } else if key.is_some() {
        Tone::Buyable
    } else {
        Tone::Unavailable
    };
    Some(Offer {
        id: RowId::Leadership(ability),
        key,
        caption,
        tone,
    })
}

fn display(
    world: &ClientWorld,
    window: WindowId,
    titles: &Titles,
    session: u64,
) -> (String, Vec<Offer>) {
    let points = world.point_purchases();
    let entry = |id, purchase, name: String, cost: u32| Offer {
        id,
        key: Some(OfferKey { session, purchase }),
        caption: format!("{name} · {cost} points"),
        tone: Tone::Buyable,
    };
    match window {
        WindowId::AlternateAdvancement => {
            let aa = world.alternate_advancement();
            let caption = aa.unspent().map_or_else(
                || "Waiting for ability points.".to_owned(),
                |points| format!("Ability points: {points}"),
            );
            let offers = aa
                .ability_rows()
                .map(|row| {
                    let next = row.next.filter(|rank| aa_trainable(world, rank));
                    let level = row
                        .current
                        .map(|r| r.rank)
                        .or_else(|| row.next.filter(|r| r.last_id <= 0).map(|_| 0))
                        .map_or_else(|| "—".to_owned(), |rank| rank.to_string());
                    let price = row
                        .next
                        .map_or_else(|| "--".to_owned(), |r| r.cost.to_string());
                    Offer {
                        id: RowId::Aa {
                            session,
                            ability: row.ability,
                        },
                        key: next.map(|rank| OfferKey {
                            session,
                            purchase: Purchase::Aa {
                                rank: rank.id,
                                cost: rank.cost,
                            },
                        }),
                        caption: format!(
                            "{} · {level}/{} · {price} points",
                            titles.aa(row.shown),
                            row.shown.max_level
                        ),
                        tone: Tone::Advancement(next.is_some()),
                    }
                })
                .collect();
            (caption, offers)
        }
        WindowId::AdventureMerchant => {
            let caption = points.adventure.map_or_else(
                || "Waiting for adventure points.".to_owned(),
                |points| format!("Adventure points: {}", points.0[0]),
            );
            let offers = points
                .catalog
                .iter()
                .flat_map(|catalog| {
                    catalog.offers.iter().map(move |offer| {
                        entry(
                            RowId::Adventure(offer.item),
                            Purchase::Points(Action::BuyAdventure {
                                merchant: catalog.merchant,
                                revision: catalog.revision,
                                item: offer.item,
                                cost: offer.cost,
                            }),
                            offer.name.clone(),
                            offer.cost,
                        )
                    })
                })
                .collect();
            (caption, offers)
        }
        WindowId::Leadership => {
            let caption = points.leadership_points.map_or_else(
                || "Waiting for leadership points.".to_owned(),
                |[group, raid]| format!("Group points: {group} · Raid points: {raid}"),
            );
            let offers = points
                .leadership
                .into_iter()
                .flat_map(|ranks| {
                    (0_u8..32).filter_map(move |ability| {
                        leadership_row(ability, &ranks, points.leadership_points, session)
                    })
                })
                .collect();
            (caption, offers)
        }
        _ => (String::new(), Vec::new()),
    }
}

#[allow(clippy::type_complexity)] // ECS system parameters.
pub(crate) fn fill(
    mut commands: Commands,
    online: Res<OnlineState>,
    titles: Option<Res<Titles>>,
    state: Res<PurchaseState>,
    mut statuses: Query<(&Status, &mut Text)>,
    mut lists: Query<(Entity, &mut List, Option<&Children>)>,
    mut lights: ParamSet<(
        Query<(&Row, &Interaction, &mut BackgroundColor)>,
        Query<
            (&BuyButton, &Interaction, &mut BackgroundColor),
            Without<crate::skinned::SkinButton>,
        >,
    )>,
) {
    let world = online.world();
    let Some(session) = world.session_id() else {
        return;
    };
    let fallback = Titles::default();
    let titles = titles.as_deref().unwrap_or(&fallback);
    for (status, mut text) in &mut statuses {
        let mut words = display(world, status.0, titles, session).0;
        state.append_feedback(&mut words, status.0, session);
        if text.0 != words {
            text.0 = words;
        }
    }
    for (entity, mut list, children) in &mut lists {
        let offers = display(world, list.window, titles, session).1;
        if list.drawn.as_ref() == Some(&offers) {
            continue;
        }
        for child in children.into_iter().flatten() {
            commands.entity(*child).despawn();
        }
        for offer in &offers {
            row(&mut commands, entity, list.window, offer);
        }
        list.drawn = Some(offers);
    }
    for (row, interaction, mut color) in &mut lights.p0() {
        color.0 = if state.selection(row.window) == Some(row.id) {
            theme::BUTTON_ON
        } else if *interaction == Interaction::None {
            Color::NONE
        } else {
            theme::BUTTON_HOVER
        };
    }
    for (button, interaction, mut color) in &mut lights.p1() {
        color.0 = theme::button(state.buyable(world, button.0), false, *interaction);
    }
}

fn row(commands: &mut Commands, entity: Entity, window: WindowId, offer: &Offer) {
    commands
        .spawn((
            ChildOf(entity),
            Button,
            Row {
                window,
                id: offer.id,
            },
            crate::clicks::OnPress,
            Node {
                height: px(23),
                flex_shrink: 0.0,
                align_items: AlignItems::Center,
                padding: UiRect::horizontal(px(4)),
                ..default()
            },
            BackgroundColor(Color::NONE),
        ))
        .with_child(theme::text(
            offer.caption.clone(),
            Size::Small,
            offer.tone.ink(),
        ));
}

/// The purchase windows' state, without their systems.
pub(crate) fn state(app: &mut App) {
    app.init_resource::<PurchaseState>();
}

/// Registers the purchase windows: their frames, and what they list. Their
/// presses share the ability picker's, so they keep their place in the
/// frame's listing.
pub(crate) struct PurchasesPlugin;

impl Plugin for PurchasesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                window.in_set(crate::Slot::Frames),
                fill.in_set(crate::Slot::Fill),
                aa_skin::fill.in_set(crate::Slot::Fill),
            ),
        );
    }
}

#[cfg(test)]
mod aa_rows_tests;
#[cfg(test)]
mod tests;

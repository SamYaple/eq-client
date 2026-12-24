//! Reads authoritative world state into skin gauges, labels and conditional visibility.
use crate::skinned::{HpFillTint, LinesFillTint, Shows, Step};
use crate::target::health::BarLimit;
use crate::{
    resources::{
        self,
        attributes::Attribute,
        sheet::{Numbers, Revision, Sheet},
    },
    theme,
};
use bevy::prelude::*;

mod gauges;
#[cfg(test)]
mod level_tests;
#[cfg(test)]
mod load_tests;
#[cfg(test)]
mod stamina_tests;

use gauges::{Reading, reading};

/// The fill of a gauge whose owner is in another zone (0x5049fe).
const AWAY: Color = Color::srgb(128.0 / 255.0, 0.0, 0.0);

/// Whether a piece that shows only at times shows now; None for one that
/// always shows.
pub(crate) fn shown_now(
    shows: Shows,
    world: &eq_client_core::world::ClientWorld,
    trade: &crate::trade::TradeState,
) -> Option<bool> {
    Some(match shows {
        Shows::Attacking => world.attack().on(),
        Shows::Targeting => target_tint(world).is_some(),
        Shows::WhilePetSits(sits) => {
            let pet_sits = world
                .pet()
                .and_then(|pet| world.posture(pet.state.spawn_id))
                == Some(eq_client_core::PostureState::Sitting);
            sits == pet_sits
        }
        Shows::WhilePlayerSits(sits) => {
            let seated = world
                .player()
                .and_then(|player| world.posture(player.spawn_id))
                == Some(eq_client_core::PostureState::Sitting);
            sits == seated
        }
        Shows::WhileSelling(selling) => {
            matches!(
                trade.chosen(),
                Some(eq_client_core::world::Goods::Carried(_))
            ) == selling
        }
        Shows::PetBuff(slot) => world
            .pet_buffs()
            .and_then(|buffs| buffs.slots.get(slot).copied().flatten())
            .is_some(),
        Shows::Buff(window, index) => world.buffs().in_window(window, index).is_some(),
        Shows::WhileInvited(invited) => world.group_invitation().is_some() == invited,
        Shows::WhileRaidInvited(invited) => world.raid_invitation().is_some() == invited,
        Shows::WhileRaidLocked(locked) => {
            (world.leads_raid() && world.raid().is_some_and(|raid| raid.locked)) == locked
        }
        _ => return None,
    })
}

/// Fills a gauge's bar as far as this fraction, from 0 to 1, showing a
/// step's fill only once the level passes its box. A node changes only
/// when what it shows does.
pub(crate) fn fill_to(node: &mut Mut<Node>, step: Option<&Step>, fraction: f32) {
    let width = percent(fraction * 100.0);
    if node.width != width {
        node.width = width;
    }
    let display = if step.is_none_or(|step| step.shows(fraction)) {
        Display::Flex
    } else {
        Display::None
    };
    if node.display != display {
        node.display = display;
    }
}

type LabelResources<'w> = (
    Res<'w, crate::hud::HudState>,
    Res<'w, crate::inventory::InventoryState>,
    Res<'w, crate::spellbook::SpellNames>,
    Res<'w, crate::hud::messages::Messages>,
    Option<Res<'w, crate::options::OptionsState>>,
);

type GaugeFills<'w, 's> = Query<
    'w,
    's,
    (&'static Shows, &'static mut Node, Option<&'static Step>),
    (Without<Text>, Without<BarLimit>),
>;

type GaugeContentQueries<'w, 's> = (
    Query<'w, 's, (&'static Shows, &'static mut Text, &'static mut TextColor)>,
    Query<'w, 's, (&'static LinesFillTint, &'static mut ImageNode), Without<HpFillTint>>,
    Query<'w, 's, (&'static HpFillTint, &'static mut ImageNode), Without<LinesFillTint>>,
);

/// Shows the world in the skinned windows' gauges and labels.
pub(crate) fn show(
    online: Res<crate::online::OnlineState>,
    (labels, mut sheet): (LabelResources<'_>, Local<Sheet>),
    (breath, real): (Res<crate::breath::State>, crate::real_clock::RealClock),
    (trade, book, requests): (
        Res<crate::trade::TradeState>,
        Res<crate::spellbook::BookView>,
        Res<crate::hud::action_bar::ActionRequests>,
    ),
    (mut fills, mut limits): (GaugeFills<'_, '_>, Query<(&BarLimit, &mut Node)>),
    (mut texts, mut lines, mut hp_images): GaugeContentQueries<'_, '_>,
    mut boxes: Query<(&Shows, &mut Visibility)>,
) {
    let now = real.now();
    let world = online.world();
    let estimate = labels.0.resource_estimate;
    let options = labels.4.as_deref().map(|options| &options.options);
    let reads = |kind| reading(world, estimate, kind, now);
    for (tint, mut image) in &mut hp_images {
        let color = if reads(tint.0) == Reading::Away {
            AWAY
        } else {
            own_hp_gauge(world, tint.0)
                .and_then(|_| crate::unconscious::hp_tint(world))
                .unwrap_or(tint.1)
        };
        if image.color != color {
            image.color = color;
        }
    }
    show_boxes(&mut boxes, &mut limits, world, &trade, (options, reads));
    fill_gauges(&mut fills, world, (estimate, &requests), &breath, now);
    for (tint, mut image) in &mut lines {
        let ratio = lines_source(world, (estimate, &requests), tint.0, now);
        let color = if ratio <= -0.01 {
            Color::srgb_u8(192, 192, 192)
        } else {
            tint.1
        };
        if image.color != color {
            image.color = color;
        }
    }
    let mut numbers = Numbers {
        sheet: &mut sheet,
        world,
        names: &labels.2,
        revision: Revision::of(world, &labels.2),
    };
    show_labels(&mut texts, &mut numbers, &labels, &trade, &book);
}

/// Tints the pictures the Player and Target windows draw themselves. The
/// attack box goes from red to white four times a second, starting again at
/// red each time (0x544f69). The target box has its target's consider colour
/// (0x55b8df).
pub(crate) fn tint_boxes(
    online: Res<crate::online::OnlineState>,
    real: crate::real_clock::RealClock,
    mut started: Local<Option<std::time::Instant>>,
    mut boxes: Query<(&Shows, &mut ImageNode)>,
) {
    let world = online.world();
    let now = real.now();
    let since = now.saturating_duration_since(*started.get_or_insert(now));
    for (shows, mut image) in &mut boxes {
        let color = match shows {
            Shows::Attacking if world.attack().on() => {
                let pulse = (since.as_secs_f32() * 4.0).fract();
                Color::srgb(1.0, pulse, pulse)
            }
            Shows::Targeting => match target_tint(world) {
                Some(color) => color,
                None => continue,
            },
            _ => continue,
        };
        if image.color != color {
            image.color = color;
        }
    }
}

/// The target's consider colour: the one the server's reply gave, else the one
/// its level gives, which for the player themselves is their own level's.
/// None without a target, and for a corpse or an object, which have none
/// (0x4bc20b).
fn target_tint(world: &eq_client_core::world::ClientWorld) -> Option<Color> {
    use eq_client_core::{SpawnKind, combat::ConColor, maps::level_con};
    /// The class of a creature that stands for an object.
    const OBJECT: u8 = 62;
    let id = world.target().selected?;
    let con = if world.is_player(id) {
        Some(ConColor::White)
    } else {
        let target = &world.spawn(id)?.state;
        if !matches!(target.kind, SpawnKind::Player | SpawnKind::Npc)
            || target.class == Some(OBJECT)
        {
            return None;
        }
        world
            .consider_color(id)
            .or_else(|| level_con(world.player()?.level, target.level, false))
    };
    con.and_then(crate::combat::consider_rgb)
        .map(crate::skinned::rgb)
}

fn show_labels(
    texts: &mut Query<(&Shows, &mut Text, &mut TextColor)>,
    numbers: &mut Numbers<'_>,
    (hud, inventory, names, messages, _): &LabelResources<'_>,
    trade: &crate::trade::TradeState,
    book: &crate::spellbook::BookView,
) {
    let world = numbers.world;
    let percent_sign = |visible| (String::from(if visible { "%" } else { "" }), None);
    for (shows, mut text, mut color) in texts {
        let (mut wanted, tint) = match *shows {
            Shows::GaugeText(kind) | Shows::InsetName(kind) => gauge_text(world, kind),
            Shows::LeaderMark(kind) => (leader_mark(world, kind), None),
            Shows::ExperiencePercent => {
                (experience_percent(world.vitals().experience_ratio()), None)
            }
            // The spell the player casts.
            Shows::Label(134) => (
                crate::hud::action_bar::cast_spell(world)
                    .map_or_else(String::new, |spell| names.label(spell)),
                None,
            ),
            Shows::Label(kind) => label(numbers, hud, kind),
            Shows::GemName(gem) => (gem_name(world, names, gem), None),
            Shows::Coins(place, coin) => (crate::coins::shown(world, place, coin), None),
            Shows::Offered(coin) => (
                world
                    .offered_coins()
                    .map_or_else(String::new, |coins| coins.of(coin).to_string()),
                None,
            ),
            Shows::Banker => (inventory.banker(world), None),
            Shows::PracticePoints => (crate::training::practice_points(world), None),
            Shows::Corpse | Shows::Merchant | Shows::ChosenName | Shows::ChosenPrice => (
                trading_text(
                    *shows,
                    trade,
                    world,
                    messages,
                    inventory.merchant_quantity(),
                ),
                None,
            ),
            Shows::BookName(place) => (
                book.spell(world.spell_book(), place)
                    .map_or_else(String::new, |spell| names.label(spell)),
                None,
            ),
            // Two pages to a spread, counted from one.
            Shows::BookPage(right) => (
                (book.displayed_spread() * 2 + 1 + usize::from(right)).to_string(),
                None,
            ),
            // Each sign follows the visibility rule for its own number.
            Shows::TargetOfTargetPercent => percent_sign(world.target_of_target_health().is_some()),
            Shows::TargetPercent => percent_sign(world.target().selected.is_some()),
            Shows::MemberPercent(place) => percent_sign(world.group_health(place).is_some()),
            Shows::RaidCount | Shows::RaidLevel => (raid_text(*shows, world), None),
            Shows::Partner => (
                crate::give::partner(world),
                Some(crate::give::ink(world, crate::give::Side::Theirs)),
            ),
            Shows::Trader => (
                world
                    .player()
                    .map_or_else(String::new, |player| player.name.clone()),
                Some(crate::give::ink(world, crate::give::Side::Mine)),
            ),
            Shows::Fill(_)
            | Shows::SongTime
            | Shows::LinesFill(_)
            | Shows::Attacking
            | Shows::Targeting
            | Shows::WhilePetSits(_)
            | Shows::WhilePlayerSits(_)
            | Shows::PetBuff(_)
            | Shows::Buff(..)
            | Shows::BuffName(..)
            | Shows::WhileSelling(_)
            | Shows::Gauge(_)
            | Shows::PetBar(..)
            | Shows::GaugeLines(_)
            | Shows::WhileInvited(_)
            | Shows::WhileRaidInvited(_)
            | Shows::WhileRaidLocked(_) => {
                continue;
            }
        };
        mark_leader(world, *shows, &mut wanted);
        if text.0 != wanted {
            text.0 = wanted;
        }
        if let Some(tint) = tint
            && color.0 != tint
        {
            color.0 = tint;
        }
    }
}

// Cosmetic, labelled departure `group-leader-mark`. Mark the displayed
// name only. The roster excludes the player, whose name appears in Player.
fn mark_leader(world: &eq_client_core::world::ClientWorld, shows: Shows, name: &mut String) {
    if matches!(shows, Shows::GaugeText(1 | 11..=15) | Shows::Label(30..=34))
        && is_leader(world, name)
    {
        name.insert_str(0, "* ");
    }
}

fn leader_mark(world: &eq_client_core::world::ClientWorld, kind: u32) -> String {
    if is_leader(world, gauge_name(world, kind)) {
        "*".to_owned()
    } else {
        String::new()
    }
}

fn is_leader(world: &eq_client_core::world::ClientWorld, name: &str) -> bool {
    !name.is_empty()
        && world
            .group()
            .and_then(|group| group.leader.as_deref())
            .is_some_and(|leader| leader.eq_ignore_ascii_case(name))
}

/// A label's text, and the colour the program gives it whatever the skin says.
fn label(
    numbers: &mut Numbers<'_>,
    hud: &crate::hud::HudState,
    kind: u32,
) -> (String, Option<Color>) {
    let number = numbers.number(numbered(kind));
    let load = matches!(kind, 24 | 25).then(|| numbers.load()).flatten();
    let world = numbers.world;
    let text = label_text(world, hud.resource_estimate, load, number, kind);
    let marked = !text.is_empty() && doubtful(world, hud.resource_estimate_marked, kind);
    let mark = if marked { "~" } else { "" };
    let ink = match number {
        Some(number) if kind != 25 => Some(number.ink()),
        _ => label_ink(numbers, load, kind),
    };
    (format!("{mark}{text}"), ink)
}

/// Whether a label of hit points, mana or endurance has an input unknown,
/// which marks it as an attribute is. A label with two numbers (70, 128 and
/// 129) is never marked: the skins leave room for "9999/9999" and no more, so
/// a mark would push the last digit out.
fn doubtful(
    world: &eq_client_core::world::ClientWorld,
    resource_estimate_marked: bool,
    kind: u32,
) -> bool {
    match kind {
        17 | 18 => {
            crate::generations::dialect(world.generation()).attribute_text_read
                && !world.hit_points_settled()
        }
        125 | 127 => resource_estimate_marked,
        _ => false,
    }
}

/// The label whose number this one prints: its own, but for the weight limit,
/// which is Titanium's strength in force.
const fn numbered(kind: u32) -> u32 {
    if kind == 25 { 5 } else { kind }
}

/// The name of the spell memorized in this gem, or nothing while the gem is
/// empty.
fn gem_name(
    world: &eq_client_core::world::ClientWorld,
    names: &crate::spellbook::SpellNames,
    gem: u8,
) -> String {
    world
        .gem(usize::from(gem))
        .map_or_else(String::new, |spell| names.label(spell))
}

fn fill_gauges(
    fills: &mut GaugeFills<'_, '_>,
    world: &eq_client_core::world::ClientWorld,
    estimate_and_requests: (Option<(u32, u32)>, &crate::hud::action_bar::ActionRequests),
    breath: &crate::breath::State,
    now: std::time::Instant,
) {
    for (shows, mut node, step) in fills {
        if let Shows::Fill(kind) | Shows::LinesFill(kind) = *shows {
            // Titanium eqgame.exe 0x5598bc, EQType 8, current air over capacity.
            let fraction = if kind == 8 {
                breath.air().map_or(0.0, eq_client_core::breath::Air::ratio)
            } else {
                filled(world, estimate_and_requests, kind, now)
            };
            let fraction = if *shows == Shows::Fill(kind)
                && reading(world, estimate_and_requests.0, kind, now) == Reading::Away
            {
                1.0
            } else if matches!(shows, Shows::LinesFill(_)) {
                lines_fraction(if kind == 8 {
                    fraction
                } else {
                    lines_source(world, estimate_and_requests, kind, now)
                })
            } else {
                fraction.clamp(0.0, 1.0)
            };
            fill_to(&mut node, step, fraction);
        }
    }
}

fn own_hp_gauge(
    world: &eq_client_core::world::ClientWorld,
    kind: u32,
) -> Option<eq_client_core::world::HpGauge> {
    if kind == 1 {
        return world.hit_point_gauge();
    }
    // `EQType` identifies the source even when a skin embeds the gauge in
    // another window.
    (kind == 6)
        .then(|| crate::target::own_hp_gauge(world))
        .flatten()
}

/// Lines use the signed gauge input; HP's purple reserve transformation is
/// already applied to the ordinary fill and must not hide the negative sign.
fn lines_source(
    world: &eq_client_core::world::ClientWorld,
    estimate_and_requests: (Option<(u32, u32)>, &crate::hud::action_bar::ActionRequests),
    kind: u32,
    now: std::time::Instant,
) -> f32 {
    if let Some(gauge) = own_hp_gauge(world, kind) {
        return f32::from(gauge.value()) / 1000.0;
    }
    filled(world, estimate_and_requests, kind, now)
}

/// The native gauge's integer thousandths keep a bubble full at its final
/// step and reset on the next one. The same rule serves every gauge type.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn lines_fraction(fraction: f32) -> f32 {
    let value = (fraction.clamp(-0.11, 1.0) * 1000.0) as i32;
    // The native negative range reverses the bar before taking its fifth.
    let value = if value <= -10 {
        1100 + value * 10
    } else {
        value
    };
    ((value - 1).max(0) % 200) as f32 / 200.0
}

/// Keep health hit areas in step with the gauges that share their rows.
fn show_boxes(
    boxes: &mut Query<(&Shows, &mut Visibility)>,
    limits: &mut Query<(&BarLimit, &mut Node)>,
    world: &eq_client_core::world::ClientWorld,
    trade: &crate::trade::TradeState,
    (options, reads): (
        Option<&eq_client_core::options::Options>,
        impl Fn(u32) -> Reading,
    ),
) {
    let showing = |binding| match binding {
        Shows::Gauge(kind) => Some(reads(kind) != Reading::Nothing),
        Shows::PetBar(kind, bars) => {
            Some(options.is_none_or(|options| options.get(bars)) && reads(kind) == Reading::Level)
        }
        Shows::GaugeLines(kind) => Some(matches!(reads(kind), Reading::Level | Reading::Away)),
        shows => shown_now(shows, world, trade),
    };
    for (limit, mut node) in limits {
        let height = limit.height(|binding| showing(binding).unwrap_or(true));
        if node.height != height {
            node.height = height;
        }
    }
    for (shows, mut visibility) in boxes {
        let Some(shown) = showing(*shows) else {
            continue;
        };
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// What the Raid window's count of members and their average level say:
/// nought outside a raid, as the skin's own text says.
pub(crate) fn raid_text(shows: Shows, world: &eq_client_core::world::ClientWorld) -> String {
    let raid = world.raid();
    match shows {
        Shows::RaidCount => raid.map_or(0, |raid| raid.members.len()).to_string(),
        _ => raid
            .and_then(eq_client_core::world::Raid::level_average)
            .unwrap_or(0)
            .to_string(),
    }
}

/// What a loot or merchant window's label says. A price is in the installed
/// client's lines where its merchant rule is read, else in this client's
/// own; what the merchant pays for a carried item shows only where it is
/// known.
pub(crate) fn trading_text(
    shows: Shows,
    trade: &crate::trade::TradeState,
    world: &eq_client_core::world::ClientWorld,
    messages: &crate::hud::messages::Messages,
    quantity: Option<u32>,
) -> String {
    let chosen = || {
        crate::trade::chosen(trade, world).map(|(item, price)| {
            (
                item,
                quantity.map_or(price, |count| trade.quantity_quote(world, count)),
            )
        })
    };
    match shows {
        Shows::Corpse => world
            .loot()
            .map(|loot| loot.name.clone())
            .unwrap_or_default(),
        Shows::Merchant => crate::trade::shop_name(world).to_owned(),
        Shows::ChosenName => chosen().map_or_else(String::new, |(item, _)| {
            quantity.map_or_else(
                || item.details.name.clone(),
                |count| format!("{} x{count}", item.details.name),
            )
        }),
        Shows::ChosenPrice if crate::trade::merchant_status(world).is_some() => {
            crate::trade::merchant_status(world)
                .unwrap_or_default()
                .into()
        }
        Shows::ChosenPrice => match (trade.prices(), trade.chosen(), chosen()) {
            (Some(prices), Some(kind), Some((_, Some(price)))) => price_text(
                prices,
                matches!(kind, eq_client_core::world::Goods::Ware(_)),
                price,
                messages,
            ),
            (_, _, chosen) => chosen.and_then(|(_, price)| price).map_or_else(
                || {
                    if chosen.is_some() {
                        "Price unknown".into()
                    } else {
                        String::new()
                    }
                },
                |price| crate::trade::coin_text(u64::from(price)),
            ),
        },
        _ => String::new(),
    }
}

/// A price in the installed client's lines: each coin that isn't zero, from
/// platinum down, or the line for no price (a ware) or no value (a carried
/// item). The parts are joined with a space (this client's reading).
fn price_text(
    prices: eq_client_assets::merchants::MerchantPrices,
    ware: bool,
    copper: u32,
    messages: &crate::hud::messages::Messages,
) -> String {
    if copper == 0 {
        let none = if ware {
            prices.no_price
        } else {
            prices.no_value
        };
        return messages.said(none, &[]).words.text;
    }
    eq_client_assets::merchants::MerchantPrices::split(u64::from(copper))
        .into_iter()
        .zip(prices.coins)
        .filter(|(count, _)| *count > 0)
        .map(|(count, line)| messages.said(line, &[count.to_string()]).words.text)
        .collect::<Vec<_>>()
        .join(prices.coin_separator)
}

/// Server-reported progress in whole percent, as the program truncates it.
fn percent_down(ratio: Option<f64>) -> String {
    ratio.map_or_else(String::new, |value| {
        format!("{:.0}", (value.clamp(0.0, 1.0) * 100.0).floor())
    })
}

/// Format only the server-reported level progress, without deriving hidden XP.
fn experience_percent(ratio: Option<f64>) -> String {
    ratio.map_or_else(String::new, |value| {
        format!("{:.2}%", value.clamp(0.0, 1.0) * 100.0)
    })
}

/// How full a gauge is drawn: as `fraction` says, or the spellbook's
/// memorization (9) and scribe (10), as their gauges' names say; empty
/// where nothing says.
pub(crate) fn filled(
    world: &eq_client_core::world::ClientWorld,
    (estimate, requests): (Option<(u32, u32)>, &crate::hud::action_bar::ActionRequests),
    kind: u32,
    now: std::time::Instant,
) -> f32 {
    use crate::hud::action_bar::{BookChange, book_progress};
    match kind {
        // Titanium's authored memorize gauge shows remaining points. The
        // action bar shows completion; both read the same worker countdown.
        9 => book_progress(world, requests, BookChange::Memorize, now).map(|completed| {
            if crate::generations::dialect(world.generation()).memorize_gauge_counts_down {
                1.0 - completed
            } else {
                completed
            }
        }),
        10 => book_progress(world, requests, BookChange::Scribe, now),
        _ => fraction_at(world, estimate, kind, now),
    }
    .unwrap_or(0.0)
}

/// How full a gauge is now, by the official client's numbering.
#[cfg(test)]
pub(crate) fn fraction(
    world: &eq_client_core::world::ClientWorld,
    estimate: Option<(u32, u32)>,
    kind: u32,
) -> Option<f32> {
    fraction_at(world, estimate, kind, std::time::Instant::now())
}

/// The player's hit points as a fraction: gauge 1's, which no time moves.
#[allow(clippy::cast_possible_truncation, reason = "a fraction for drawing")]
pub(crate) fn hit_point_fraction(
    world: &eq_client_core::world::ClientWorld,
    estimate: Option<(u32, u32)>,
) -> Option<f32> {
    crate::hud::Stat::Hp
        .ratio(world, estimate)
        .map(|ratio| ratio as f32)
}

#[allow(clippy::cast_possible_truncation, reason = "a fraction for drawing")]
pub(crate) fn fraction_at(
    world: &eq_client_core::world::ClientWorld,
    estimate: Option<(u32, u32)>,
    kind: u32,
    now: std::time::Instant,
) -> Option<f32> {
    use crate::hud::Stat;
    let stat = |stat: Stat| stat.ratio(world, estimate).map(|ratio| ratio as f32);
    match kind {
        1 => hit_point_fraction(world, estimate),
        2 => stat(Stat::Mana),
        3 => stat(Stat::Stamina),
        4 => stat(Stat::Experience),
        5 => world.alternate_advancement().progress().and_then(|p| {
            let scaled = u16::try_from(p.experience)
                .ok()
                .filter(|&value| value <= 330)?;
            Some(f32::from(scaled) / 330.0)
        }),
        6 => own_hp_gauge(world, kind)
            .and_then(|_| hit_point_fraction(world, estimate))
            .or_else(|| target_health(world).map(|percent| f32::from(percent) / 100.0)),
        // Native casting gauges count down, including those embedded in the
        // target window. Visual expiry leaves the server-owned hold intact.
        7 => Some(cast(world, now).unwrap_or(0.0)),
        16 => world
            .pet()
            .and_then(|pet| world.health(pet.state.spawn_id))
            .map(|percent| f32::from(percent) / 100.0),
        27 => world
            .target_of_target_health()
            .map(|percent| f32::from(percent) / 100.0),
        // The group's other members, and their pets, in their places.
        11..=15 => world
            .group_health((kind - 11) as usize)
            .map(|percent| f32::from(percent) / 100.0),
        17..=21 => world
            .group_pet((kind - 17) as usize)
            .and_then(|pet| world.health(pet.state.spawn_id))
            .map(|percent| f32::from(percent) / 100.0),
        _ => None,
    }
}

/// How far the player's cast is, as their generation's gauge counts it; None
/// while they cast nothing.
fn cast(world: &eq_client_core::world::ClientWorld, now: std::time::Instant) -> Option<f32> {
    if crate::generations::dialect(world.generation()).cast_gauge_counts_down {
        crate::hud::action_bar::titanium_cast_remaining(world, now)
    } else {
        crate::hud::action_bar::cast_progress(world, now)
    }
}

/// A gauge's text: the player's name over their hit points, the target's,
/// in its consider colour, over theirs, the pet's over its own, and each
/// group member's over theirs.
pub(crate) fn gauge_text(
    world: &eq_client_core::world::ClientWorld,
    kind: u32,
) -> (String, Option<Color>) {
    match kind {
        1 | 11..=15 => (gauge_name(world, kind).to_owned(), None),
        6 => {
            let target = world.target().selected;
            let color = theme::con(target.and_then(|id| world.consider_color(id)));
            (target_name(world), Some(color))
        }
        // The pet's name; without a pet, the gauge hides.
        16 => (
            world
                .pet()
                .map(|pet| eq_client_core::entities::display_name(&pet.state.name))
                .unwrap_or_default(),
            None,
        ),
        _ => (String::new(), None),
    }
}

fn gauge_name(world: &eq_client_core::world::ClientWorld, kind: u32) -> &str {
    match kind {
        1 => world.player().map_or("", |player| player.name.as_str()),
        11..=15 => world.group_place((kind - 11) as usize).unwrap_or_default(),
        _ => "",
    }
}

/// The target's name: a spawn's as players see it, or the player's own
/// while they target themselves; nothing without a target.
pub(crate) fn target_name(world: &eq_client_core::world::ClientWorld) -> String {
    let target = world.target().selected;
    target
        .and_then(|id| world.spawn(id))
        .map(|spawn| eq_client_core::entities::display_name(&spawn.state.name))
        .or_else(|| {
            world
                .player()
                .filter(|player| Some(player.spawn_id) == target)
                .map(|player| player.name.clone())
        })
        .unwrap_or_default()
}

/// A label's text, by the official client's numbering: percentages of the
/// player's hit points, mana and stamina, the target's name and hit points,
/// each group member's, and the members' names. `of_sums` is
/// [`resources::number`]'s for [`numbered`].
pub(crate) fn label_text(
    world: &eq_client_core::world::ClientWorld,
    estimate: Option<(u32, u32)>,
    load: Option<crate::speed::DisplayLoad>,
    of_sums: Option<resources::Number>,
    kind: u32,
) -> String {
    let percent = |fraction: Option<f32>| {
        fraction.map_or_else(String::new, |fraction| {
            format!("{:.0}", (fraction * 100.0).clamp(0.0, 100.0))
        })
    };
    let player = world.player();
    let number = |value: Option<u32>| value.map_or_else(String::new, |value| value.to_string());
    // A label with two numbers, as Velious's "0000/0000": the first alone
    // while the maximum is unknown.
    let pair = |current: u32, maximum: u32| {
        let [current, maximum] =
            [current, maximum].map(|kind| label_text(world, estimate, load, None, kind));
        if maximum.is_empty() {
            current
        } else {
            format!("{current}/{maximum}")
        }
    };
    let vitals = world.vitals();
    let in_force = crate::generations::dialect(world.generation()).attribute_text_read;
    if let Some(of_sums) = of_sums {
        return of_sums.text();
    }
    if in_force && Attribute::labelled(numbered(kind)).is_some() {
        return String::new();
    }
    if let Some(of) = Attribute::labelled(kind) {
        // The base attribute, for a program whose label is unread.
        return player
            .and_then(|player| player.base_attributes.as_ref())
            .map_or_else(String::new, |base| of.base(base).to_string());
    }
    match kind {
        1 => player.map_or_else(String::new, |player| player.name.clone()),
        2 => number(world.displayed_level().map(u32::from)),
        3 => player
            .and_then(|player| player.class)
            .and_then(eq_client_core::classes::class_name)
            .unwrap_or_default()
            .to_owned(),
        4 => player
            .and_then(|player| player.deity)
            .and_then(eq_client_core::classes::deity_name)
            .unwrap_or_default()
            .to_owned(),
        // Titanium reads carried weight and strength for these labels.
        // An unavailable movement rate need not hide either number.
        24 => number(load.map(|load| u32::from(load.weight))),
        25 => number(load.and_then(|load| load.capacity)),
        // Titanium EQType 17 prints the signed HP getter, up to the maximum
        // (0x55a592 -> 0x417e07).
        17 => world.titanium_hit_points().map_or_else(
            || number(world.hit_points().map(|(current, _)| current)),
            |(current, maximum)| current.min(maximum).min(10_000_000).to_string(),
        ),
        18 => number(world.hit_points().map(|(_, maximum)| maximum)),
        // EQType 19 uses current HP times 100 divided by maximum, clamps
        // negative values to zero, and caps at 100 (0x55a63a). The purple
        // portion of the gauge has its own independent fill scale.
        19 => world
            .titanium_hit_points()
            .filter(|&(_, maximum)| maximum > 0)
            .map_or_else(
                || percent(hit_point_fraction(world, estimate)),
                |(current, maximum)| (current * 100 / maximum).clamp(0, 100).to_string(),
            ),
        // Mana and endurance as the program's label provider makes them
        // (0x559fb3, read R49-37b): current x 100 / maximum in whole numbers,
        // at most 100 (0x5593e8), "%d" with no sign, and 0 while the maximum
        // is 0. Ours may not know a maximum yet, which also shows 0
        // (inferred: the program always knows it).
        20 => share(vitals.mana, estimate.map(|(mana, _)| mana)),
        21 => share(vitals.endurance, estimate.map(|(_, endurance)| endurance)),
        // Progress through the level and the next advancement point, in whole
        // percent, truncated.
        26 => percent_down(vitals.experience_ratio()),
        27 => percent_down(
            world
                .alternate_advancement()
                .progress()
                .map(|progress| f64::from(progress.experience) / 330.0),
        ),
        // The target's name, in the skin's colour; whether the official
        // client tints it by consider colour, as the target gauge's text is
        // tinted, is inferred.
        28 => target_name(world),
        29 => target_health(world).map_or_else(String::new, |health| health.to_string()),
        120 => world
            .target_of_target_health()
            .map_or_else(String::new, |hp| hp.to_string()),
        // The group's other members' names and health, in their places.
        30..=34 => world
            .group_place((kind - 30) as usize)
            .unwrap_or_default()
            .to_owned(),
        35..=39 => world
            .group_health((kind - 35) as usize)
            .map_or_else(String::new, |health| health.to_string()),
        // Hit points, mana and endurance over their maxima. The program holds
        // the current value to the maximum. Ours does so for hit points, whose
        // maximum the server says, and else prints the server's current value.
        70 => pair(17, 18),
        128 => pair(124, 125),
        129 => pair(126, 127),
        124 => number(vitals.mana),
        125 => number(estimate.map(|(mana, _)| mana)),
        126 => number(vitals.endurance),
        127 => number(estimate.map(|(_, endurance)| endurance)),
        _ => String::new(),
    }
}

/// [`label_text`] with its number worked out here, for one label on its own.
#[cfg(test)]
pub(crate) fn read_label(
    world: &eq_client_core::world::ClientWorld,
    estimate: Option<(u32, u32)>,
    load: Option<crate::speed::DisplayLoad>,
    kind: u32,
    names: &crate::spellbook::SpellNames,
) -> String {
    let of_sums = resources::number(world, names, numbered(kind));
    label_text(world, estimate, load, of_sums, kind)
}

/// The colour the program gives a label whose text isn't one of
/// [`resources::number`]'s, None for one the skin colours: a load over
/// the player's strength is red. That any other load has a plain number's
/// light grey is inferred.
fn label_ink(
    numbers: &mut Numbers<'_>,
    load: Option<crate::speed::DisplayLoad>,
    kind: u32,
) -> Option<Color> {
    let world = numbers.world;
    if !crate::generations::dialect(world.generation()).attribute_text_read {
        return None;
    }
    match kind {
        24 => load.map(|load| {
            let over = load
                .capacity
                .is_some_and(|capacity| u32::from(load.weight) > capacity);
            if over {
                Color::srgb_u8(255, 0, 0)
            } else {
                Color::srgb_u8(192, 192, 192)
            }
        }),
        18 | 70 | 125 | 127..=129 => numbers.maximum_ink(kind),
        _ => None,
    }
}

/// A whole percent of a maximum, cut toward zero and at most 100, or 0
/// without a maximum above 0 or a current value (read R49-37b).
fn share(current: Option<u32>, maximum: Option<u32>) -> String {
    match (current, maximum) {
        (Some(current), Some(maximum)) if maximum > 0 => {
            (u64::from(current) * 100 / u64::from(maximum)).min(100)
        }
        _ => 0,
    }
    .to_string()
}

/// The target's health in percent, the player's own when they target
/// themselves.
pub(crate) fn target_health(world: &eq_client_core::world::ClientWorld) -> Option<u8> {
    let target = world.target().selected?;
    world.health(target).or_else(|| {
        world
            .player()
            .filter(|player| player.spawn_id == target)
            .and_then(|player| player.hp_percent)
    })
}

#[cfg(test)]
mod experience_percent_tests {
    use super::{experience_percent, percent_down};
    use eq_client_core::world::Vitals;

    #[test]
    fn unknown_progress_is_blank_and_reported_steps_keep_their_precision() {
        for (raw, expected, whole) in [
            (None, "", ""),
            (Some(0), "0.00%", "0"),
            (Some(1), "0.30%", "0"),
            (Some(123), "37.27%", "37"),
            (Some(329), "99.70%", "99"),
            (Some(330), "100.00%", "100"),
        ] {
            let vitals = Vitals {
                experience: raw,
                ..Default::default()
            };
            assert_eq!(experience_percent(vitals.experience_ratio()), expected);
            assert_eq!(percent_down(vitals.experience_ratio()), whole);
        }
    }
}

#[cfg(test)]
mod lines_fill_tests {
    use super::lines_fraction;

    #[test]
    fn negative_values_use_the_native_reversed_bar_and_empty_gap() {
        for (value, expected) in [(-0.11, 0.0), (-0.1, 0.495), (-0.01, 0.995), (-0.005, 0.0)] {
            assert!((lines_fraction(value) - expected).abs() < 0.0001);
        }
    }

    #[test]
    fn every_bubble_finishes_before_the_next_value_resets_the_line() {
        for (value, expected) in [
            (0u16, 0.0),
            (1, 0.0),
            (100, 0.495),
            (200, 0.995),
            (201, 0.0),
            (400, 0.995),
            (999, 0.99),
            (1000, 0.995),
        ] {
            assert!((lines_fraction(f32::from(value) / 1000.0) - expected).abs() < 0.0001);
        }
    }
}

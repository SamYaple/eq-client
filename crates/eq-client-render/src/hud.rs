//! Offline character panel and empty action slots, ready for session data.

use crate::changes::SetField;
use crate::controls_base::{Button, Interaction};
pub(super) mod action_bar;
pub(crate) mod hotbar;
pub(crate) mod melody;
pub(crate) use eq_client_state::messages;
#[cfg(test)]
pub(crate) mod p99_tests;
pub(crate) mod requests;
#[cfg(test)]
mod tests;

use crate::chat::commands::{Runner, SlashCommands};
use crate::theme::{self, Size};
use bevy::prelude::*;
use eq_client_core::PostureCommand;
use eq_client_core::world::PressedGem;
use eq_client_state::asks::Asks;

/// What the HUD shows besides the world and the lines: estimated maxima.
#[derive(Resource, Default)]
pub(super) struct HudState {
    /// Calculated, unverified maxima (mana, endurance), never server-reported values.
    pub resource_estimate: Option<(u32, u32)>,
    /// Whether they leave out something the client doesn't know.
    pub resource_estimate_marked: bool,
}

#[derive(Component)]
pub(super) struct HudRoot;
#[derive(Component)]
#[require(crate::spell_gems::Refresh)]
pub(crate) struct SpellGem(pub(crate) u8);

#[derive(Component)]
pub(crate) struct FallbackGem;

/// Follows the active profile's class before either skin or fallback HUD
/// frames are presented. An unknown profile retains the previous neutral
/// presentation; eligibility never comes from mana or learned spells.
pub(crate) fn spell_visibility(
    online: Res<super::online::OnlineState>,
    settings: Option<Res<super::ViewerSettings>>,
    mut shown: ResMut<super::windows::Shown>,
) {
    let client = settings.map_or_else(Default::default, |settings| settings.0.installed_client);
    let available = online
        .world()
        .player()
        .and_then(|player| player.class)
        .is_none_or(|class| client.spellbook_class(class));
    if shown
        .bypass_change_detection()
        .available(super::windows::WindowId::Spells, available)
    {
        shown.set_changed();
    }
}
#[derive(Component)]
pub(super) struct SpellDetails;
#[derive(Component, Clone, Copy)]
pub(super) enum HudLabel {
    Stat(Stat),
    /// The player window's title: the character's name.
    Name,
    Spell(usize),
    Casting,
}

/// The player window's bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stat {
    Hp,
    Mana,
    Stamina,
    Experience,
}

impl Stat {
    const ALL: [Self; 4] = [Self::Hp, Self::Mana, Self::Stamina, Self::Experience];

    const fn label(self) -> &'static str {
        match self {
            Self::Hp => "HP",
            Self::Mana => "MANA",
            Self::Stamina => "STAMINA",
            Self::Experience => "EXP",
        }
    }

    const fn tint(self) -> Color {
        match self {
            Self::Hp => theme::HP,
            Self::Mana => theme::MANA,
            Self::Stamina => theme::STAMINA,
            Self::Experience => theme::EXPERIENCE,
        }
    }

    /// The bar's figure: what the server reported, with calculated maxima
    /// marked as such.
    pub(super) fn text(
        self,
        world: &eq_client_core::world::ClientWorld,
        estimate: Option<(u32, u32)>,
    ) -> Option<String> {
        let vitals = world.vitals();
        match self {
            Self::Hp => world
                .titanium_hit_points()
                .map(|(a, b)| format!("{a}/{b}"))
                .or_else(|| world.hit_points().map(|(a, b)| format!("{a}/{b}")))
                // Without a report, the health the server gave in percent.
                .or_else(|| {
                    world
                        .player()
                        .and_then(|player| player.hp_percent)
                        .map(|p| format!("{p}%"))
                }),
            Self::Mana => vitals
                .mana
                .map(|v| resource_label(v, estimate.map(|v| v.0))),
            Self::Stamina => vitals
                .endurance
                .map(|v| resource_label(v, estimate.map(|v| v.1))),
            Self::Experience => vitals
                .experience_ratio()
                .map(|ratio| format!("{:.1}%", ratio * 100.0)),
        }
    }

    /// How full the bar is, from 0 to 1, when that is known.
    pub(super) fn ratio(
        self,
        world: &eq_client_core::world::ClientWorld,
        estimate: Option<(u32, u32)>,
    ) -> Option<f64> {
        let vitals = world.vitals();
        match self {
            Self::Hp => world
                .hit_point_gauge()
                .map(eq_client_core::world::HpGauge::ratio)
                .or_else(|| {
                    world
                        .hit_points()
                        .filter(|(_, max)| *max > 0)
                        .map(|(value, max)| f64::from(value) / f64::from(max))
                })
                .or_else(|| {
                    world
                        .player()
                        .and_then(|player| player.hp_percent)
                        .map(|v| f64::from(v) / 100.0)
                }),
            Self::Mana => resource_ratio(vitals.mana, estimate.map(|v| v.0)),
            Self::Stamina => resource_ratio(vitals.endurance, estimate.map(|v| v.1)),
            Self::Experience => vitals.experience_ratio(),
        }
    }
}

#[derive(Component)]
pub(super) struct HudFill(Stat);

/// Refreshes actual values without inventing unknown resource maxima.
pub(super) fn update(
    state: Res<HudState>,
    online: Res<super::online::OnlineState>,
    names: Res<super::spellbook::SpellNames>,
    messages: Res<messages::Messages>,
    mut texts: Query<(&mut Text, &HudLabel)>,
    mut fills: Query<(&mut Node, &HudFill, &mut BackgroundColor)>,
    real: crate::real_clock::RealClock,
) {
    let now = real.now();
    let world = online.world();
    let casting = world.casting();
    for (mut text, label) in &mut texts {
        let value = match label {
            HudLabel::Casting => casting.cast.map_or_else(
                || {
                    if let Some(spell) = casting.pending {
                        format!("Awaiting cast acknowledgement | {}", names.label(spell))
                    } else if let Some((_, reason)) = casting.interrupted.filter(|(at, _)| {
                        now.saturating_duration_since(*at) < std::time::Duration::from_secs(3)
                    }) {
                        messages.interruption(reason).words.text
                    } else {
                        String::new()
                    }
                },
                |(spell, started, duration)| {
                    let elapsed = now.saturating_duration_since(started);
                    if elapsed < duration {
                        format!(
                            "Casting {} | {:.1}s",
                            names.label(u32::from(spell)),
                            duration.saturating_sub(elapsed).as_secs_f32()
                        )
                    } else {
                        "Awaiting cast result".into()
                    }
                },
            ),
            // The official player window names the character; where the
            // connection stands shows in the status line instead.
            HudLabel::Name => world
                .player()
                .map_or_else(|| "CHARACTER".into(), |player| player.name.clone()),
            HudLabel::Stat(stat) => stat
                .text(world, state.resource_estimate)
                .unwrap_or_else(|| "--".into()),
            HudLabel::Spell(index) => world.gem(*index).map_or_else(String::new, |id| {
                match u8::try_from(*index)
                    .ok()
                    .and_then(|gem| casting.gem_wait(gem, id, names.linked_timer(id), now))
                {
                    Some(remaining) if remaining.is_zero() => format!("{id}"),
                    Some(remaining) => format!("{:.1}s", remaining.as_secs_f32()),
                    None => "--".into(),
                }
            }),
        };
        if text.0 != value {
            text.0 = value;
        }
    }
    for (mut node, HudFill(stat), mut color) in &mut fills {
        color.set_if_neq(BackgroundColor(if matches!(stat, Stat::Hp) {
            crate::unconscious::hp_tint(world).unwrap_or_else(|| stat.tint().with_alpha(0.58))
        } else {
            stat.tint().with_alpha(0.58)
        }));
        let ratio = stat
            .ratio(world, state.resource_estimate)
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        #[allow(clippy::cast_possible_truncation)] // Ratio is bounded to 0..1.
        let width = (ratio * 100.0) as f32;
        node.set_field(|node| &mut node.width, percent(width));
    }
}

/// Marks calculated maxima in the same place that displays the current server value.
fn resource_label(current: u32, maximum: Option<u32>) -> String {
    maximum.map_or_else(
        || format!("{current} / ?"),
        |max| format!("{current} / ~{max}"),
    )
}

fn resource_ratio(current: Option<u32>, maximum: Option<u32>) -> Option<f64> {
    current
        .zip(maximum.filter(|max| *max != 0))
        .map(|(value, max)| f64::from(value) / f64::from(max))
}

/// Builds the bottom HUD without inventing character statistics or abilities.
pub(super) fn spawn(commands: &mut Commands) {
    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                right: px(72),
                bottom: px(16),
                justify_content: JustifyContent::FlexEnd,
                align_items: AlignItems::FlexEnd,
                column_gap: px(8),
                ..default()
            },
            GlobalZIndex(10),
            HudRoot,
        ))
        .id();

    super::chat::spawn(commands);
    super::target::spawn(commands);
    super::items::spawn(commands);
    super::inventory::spawn(commands);
    super::spellbook::spawn(commands);
    action_bar::spawn(commands);

    let character = panel(commands, root, 186.0);
    super::windows::drag_anywhere(commands, character, super::windows::WindowId::Player);
    let name = label(commands, character, "CHARACTER", Size::Small, theme::INK);
    commands.entity(name).insert(HudLabel::Name);
    for stat in Stat::ALL {
        stat_bar(commands, character, stat);
    }

    hotbar::spawn(commands, root);

    let spells = panel(commands, root, 358.0);
    super::windows::titled(commands, spells, super::windows::WindowId::Spells);
    let gems = row(commands, spells, 4.0);
    let casting = label(commands, spells, "", Size::Small, theme::INK);
    commands.entity(casting).insert(HudLabel::Casting);
    for number in 1..=8 {
        let slot = slot(commands, gems, &number.to_string(), 38.0, true);
        commands.entity(slot).with_child((
            super::spell_icons::artwork(super::spell_icons::Source::Gem(number - 1), 30.0),
            crate::spell_gems::GemPiece::Icon,
        ));
        let gem = u8::try_from(number - 1).expect("eight gems");
        commands.entity(slot).insert((
            Button,
            SpellGem(gem),
            FallbackGem,
            hotbar::Pickable(hotbar::Source::Gem(gem)),
            crate::outbox::Needs::Capability(eq_client_core::Capability::Casting),
        ));
        let value = label(commands, slot, "", Size::Caption, theme::INK);
        commands.entity(value).insert((
            HudLabel::Spell(number - 1),
            Node {
                position_type: PositionType::Absolute,
                bottom: px(1),
                right: px(2),
                ..default()
            },
        ));
    }
    let details = label(commands, spells, "", Size::Small, theme::INK_DIM);
    commands.entity(details).insert((
        SpellDetails,
        Node {
            // Hover text must not move the gems away from the pointer.
            height: px(64),
            min_height: px(64),
            flex_shrink: 0.0,
            ..default()
        },
    ));
}

/// Writes each gem's spell and keys, and each action slot's keys, into its
/// tooltip from the key map, so the help follows the bindings; a gem or slot
/// a hold picks a hotkey up from says so.
pub(super) fn key_help(
    map: Res<super::keys::KeyMap>,
    (online, names, bindings): (
        Res<super::online::OnlineState>,
        Res<super::spellbook::SpellNames>,
        Res<hotbar::Bindings>,
    ),
    mut commands: Commands,
    gems: Query<(Entity, &SpellGem, Option<&super::tooltip::Tooltip>)>,
    slots: Query<(Entity, &hotbar::Slot, Option<&super::tooltip::Tooltip>)>,
) {
    use super::keys::Act;
    let mut write = |entity: Entity, current: Option<&super::tooltip::Tooltip>, help: String| {
        if current.is_none_or(|tooltip| tooltip.0 != help) {
            commands
                .entity(entity)
                .insert(super::tooltip::Tooltip(help));
        }
    };
    for (entity, SpellGem(gem), tooltip) in &gems {
        let keys = map.help(&[(Act::Gem(*gem), "cast")]);
        let help = if let Some(spell) = online.world().gem(usize::from(*gem)) {
            format!(
                "{}
{keys} | Right-click: forget | Hold: pick up",
                names.label(spell)
            )
        } else {
            keys
        };
        write(entity, tooltip, help);
    }
    for (entity, hotbar::Slot(index), tooltip) in &slots {
        let slot = u8::try_from(*index).unwrap_or(u8::MAX);
        let mut help = map.help(&[
            (Act::Slot(slot), "use"),
            (Act::BindSlot(slot), "bind the hovered gem, item or button"),
            (Act::ClearSlot(slot), "empty"),
        ]);
        if bindings.0.get(*index).copied().flatten().is_some() {
            help.push_str(" | Hold: pick up");
        }
        write(entity, tooltip, help);
    }
}

/// What an empty gem says: which gem, and where spells are memorized.
pub(super) fn empty_gem(gem: u8, map: &super::keys::KeyMap) -> String {
    format!(
        "Gem {} is empty: {} to memorize a spell",
        gem + 1,
        map.named(
            super::keys::Act::Toggle(super::windows::WindowId::Spellbook),
            "open the spellbook"
        )
    )
}

/// Shows current gem identity and local timing without retaining stale hover state.
pub(super) fn spell_details(
    map: Res<super::keys::KeyMap>,
    online: Res<super::online::OnlineState>,
    names: Res<super::spellbook::SpellNames>,
    settings: Option<Res<crate::ViewerSettings>>,
    mut gems: Query<(
        &Interaction,
        &SpellGem,
        &crate::spell_gems::Refresh,
        Option<&FallbackGem>,
        &mut BackgroundColor,
    )>,
    mut labels: Query<&mut Text, With<SpellDetails>>,
    real: crate::real_clock::RealClock,
) {
    let now = real.now();
    let casting = online.world().casting();
    let held = online.world().gems();
    let mut hovered = None;
    let titanium = settings.is_none_or(|s| s.0.installed_client.fades_blocked_gems());
    for (interaction, SpellGem(gem), refresh, fallback, mut background) in &mut gems {
        let spell = held.get(usize::from(*gem)).copied().flatten();
        let waiting = casting.cast.is_some()
            || casting.pending.is_some()
            || online.world().book_request_pending()
            || spell.is_some_and(|id| {
                !casting
                    .gem_wait(*gem, id, names.linked_timer(id), now)
                    .is_some_and(|wait| wait.is_zero())
            });
        let pointed = *interaction != Interaction::None;
        if pointed {
            hovered = Some((*gem, spell));
        }
        background.set_if_neq(BackgroundColor(if titanium && fallback.is_some() {
            refresh.background(theme::readiness(pointed, spell.is_none(), false))
        } else {
            theme::readiness(pointed, spell.is_none(), waiting)
        }));
    }
    let text = match hovered {
        None => String::new(),
        Some((gem, None)) => empty_gem(gem, &map),
        Some((gem, Some(spell))) => {
            let mut text = names.label(spell);
            text.push('\n');
            text.push_str(&names.details(spell));
            if let Some(timing) = names.timing(spell) {
                use std::fmt::Write;
                let _ = write!(
                    text,
                    "\nBase reuse {:.1}s | recovery {:.1}s",
                    f64::from(timing.recast_ms) / 1000.0,
                    f64::from(timing.recovery_ms) / 1000.0
                );
            } else {
                text.push_str("\nLocal spell timing unavailable");
            }
            match casting.gem_wait(gem, spell, names.linked_timer(spell), now) {
                Some(remaining) if !remaining.is_zero() => {
                    use std::fmt::Write;
                    let _ = write!(text, "\nAvailable in {:.1}s", remaining.as_secs_f32());
                }
                None => text.push_str("\nAwaiting spell timing data"),
                Some(_) => {}
            }
            text
        }
    };
    for mut label in &mut labels {
        if label.0 != text {
            label.0.clone_from(&text);
        }
    }
}

/// The gem and spell under a right press. Release must still point at this
/// control and spell in the same admission.
#[derive(PartialEq, Eq)]
struct GemTarget {
    entity: Entity,
    gem: u8,
    spell: u32,
    session: u64,
}

/// The right-button gesture, which script cancellation can discard.
#[derive(Resource, Default)]
pub(crate) struct GemPress(Option<GemTarget>);

impl GemPress {
    /// Discards the press so a later button release cannot forget a spell.
    pub(crate) fn cancel(&mut self) {
        self.0 = None;
    }

    pub(crate) fn cancel_target(&mut self, entity: Entity) {
        if self
            .0
            .as_ref()
            .is_some_and(|target| target.entity == entity)
        {
            self.cancel();
        }
    }
}

/// Right-button edges and Bevy's focus-filtered gem hit targets.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct GemRightClick<'w, 's> {
    mouse: Res<'w, ButtonInput<MouseButton>>,
    gems: Query<'w, 's, (Entity, &'static SpellGem, &'static Interaction)>,
    pressed: ResMut<'w, GemPress>,
}

impl GemRightClick<'_, '_> {
    /// A right press and release over the same populated gem forgets it.
    /// The official client's handler is unread (inferred, recording checklist
    /// 6.405).
    fn clicked(&mut self, world: &eq_client_core::world::ClientWorld) -> Option<u8> {
        let press = self.mouse.just_pressed(MouseButton::Right);
        let release = self.mouse.just_released(MouseButton::Right);
        if self.mouse.pressed(MouseButton::Left) || self.mouse.just_released(MouseButton::Left) {
            self.pressed.cancel();
            return None;
        }
        let under_pointer = || {
            let session = world.session_id()?;
            let (entity, SpellGem(gem), _) = self
                .gems
                .iter()
                .find(|(_, _, interaction)| **interaction == Interaction::Hovered)?;
            Some(GemTarget {
                entity,
                gem: *gem,
                spell: world.gem(usize::from(*gem))?,
                session,
            })
        };
        if press {
            self.pressed.0 = under_pointer();
        }
        if release {
            return self
                .pressed
                .0
                .take()
                .filter(|start| under_pointer().as_ref() == Some(start))
                .map(|start| start.gem);
        }
        if !self.mouse.pressed(MouseButton::Right) {
            self.pressed.cancel();
        }
        None
    }
}

#[derive(Clone, Copy)]
pub(super) enum GemIntent {
    Cast(u8),
    /// A melody's next gem, pressed after a stop that went just before it.
    Step(u8),
    /// The song an item broke off, at the target it had, after such a stop.
    Again(PressedGem),
    Forget(u8),
}

/// Presses a gem through the one request path, as a click or its key
/// does: the cast or forget goes when the checks pass, else its refusal is
/// said. The melody's steps press here too.
pub(super) fn press_gem(
    press: GemIntent,
    (chat, online, outbox): (
        &mut super::chat::ChatState,
        &mut super::online::OnlineState,
        &crate::outbox::Outbox,
    ),
    (names, messages, settings): (
        &super::spellbook::SpellNames,
        &messages::Messages,
        &crate::ViewerSettings,
    ),
    (map, options): (&super::keys::KeyMap, Option<&crate::options::OptionsState>),
    now: std::time::Instant,
) -> bool {
    const BARD: u32 = 8;
    let world = online.world();
    let Some(player) = world.player() else {
        return false;
    };
    let (GemIntent::Cast(gem)
    | GemIntent::Step(gem)
    | GemIntent::Again(PressedGem { gem, .. })
    | GemIntent::Forget(gem)) = press;
    let forgetting = matches!(press, GemIntent::Forget(_));
    let spell = world.gem(usize::from(gem));
    let checks = requests::CastChecks {
        spell_level: spell
            .zip(player.class)
            .and_then(|(spell, class)| names.class_level(spell, class)),
        song: spell.is_some_and(|spell| {
            names
                .class_level(spell, BARD)
                .is_some_and(|level| level != 0 && level != u8::MAX)
        }),
        auto_stand: options.is_none_or(|options| options.options.allow_auto_stand),
    };
    let target = match press {
        GemIntent::Again(song) => song_target(world, song, names),
        GemIntent::Cast(_) | GemIntent::Step(_) | GemIntent::Forget(_) => world.target().selected,
    };
    let aim = spell.and_then(|spell| names.aim(spell));
    let requests::Pressed { aimed, sent } = requests::spell_at(
        chat,
        world,
        player,
        outbox,
        &requests::Request {
            gem,
            target: world.cast_target(aim, target, false),
            forgetting,
            stopped: matches!(press, GemIntent::Step(_) | GemIntent::Again(_)),
            linked_timer: spell.and_then(|spell| names.linked_timer(spell)),
            checks,
        },
        (messages, map),
        || super::invisibility::drop_before_cast(world, outbox, names, settings.0.installed_client),
        now,
    );
    if let Some(spell) = spell.filter(|_| sent && !forgetting) {
        online.pressed_gem(PressedGem { gem, spell, target });
    }
    if aimed {
        let moved = online.world().target_after_cast(aim, false);
        super::target::after_cast(online, outbox, moved);
    }
    sent
}

/// Whom a song broken off for an item is sung at again: the target it had,
/// whoever is chosen now. Where that one is gone, a song centred on the
/// singer takes none; any other keeps it, and the session refuses it with
/// its line.
fn song_target(
    world: &eq_client_core::world::ClientWorld,
    song: PressedGem,
    names: &super::spellbook::SpellNames,
) -> Option<u16> {
    use eq_client_core::world::SpellCatalog;
    /// The spell data's target types that need no target: the group (3 and
    /// 41), the area around the caster (4), a Bard's area (40) and the
    /// caster (6), as `EQEmu` names them (spdat.h).
    const CENTRED: [u32; 5] = [3, 4, 6, 40, 41];
    let target = song.target?;
    let here = world
        .spawn(target)
        .is_some_and(|spawn| world.can_see(&spawn.state));
    let centred = names
        .target_type(song.spell)
        .is_some_and(|kind| CENTRED.contains(&kind));
    (here || !centred).then_some(target)
}

/// Sends fresh admitted spell/posture requests; server events determine results.
#[allow(clippy::too_many_arguments)]
pub(super) fn actions(
    keys: super::keys::Keys,
    (mut chat, mut asks, commands): (
        ResMut<super::chat::ChatState>,
        ResMut<Asks>,
        Res<SlashCommands>,
    ),
    mut online: ResMut<super::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    clicks: crate::clicks::Clicks<SpellGem>,
    (mut right_click, inspect): (GemRightClick, Option<Res<crate::spell_info::Gesture>>),
    bar_clicks: crate::clicks::Clicks<hotbar::Slot>,
    bindings: Res<hotbar::Bindings>,
    options: Option<Res<crate::options::OptionsState>>,
    definitions: (
        Res<super::spellbook::SpellNames>,
        Res<messages::Messages>,
        Res<crate::ViewerSettings>,
    ),
    (mut hand, mut requests, liquid): (
        ResMut<super::spellbook::BookHand>,
        Option<ResMut<action_bar::ActionRequests>>,
        crate::motion::Liquid,
    ),
    real: crate::real_clock::RealClock,
) {
    use super::keys::Act;
    let player_id = online
        .world()
        .player()
        .filter(|_| online.world().connected() && !online.world().is_dead() && keys.has_keyboard())
        .map(|player| player.spawn_id);
    let Some(player_id) = player_id else {
        right_click.pressed.cancel();
        return;
    };
    let forget = right_click
        .clicked(online.world())
        .filter(|_| !inspect.as_deref().is_some_and(|gesture| gesture.right));
    let clicked = clicks
        .iter()
        .next()
        .map(|gem| gem.0)
        .filter(|_| !inspect.as_deref().is_some_and(|gesture| gesture.left));
    // A spell picked up from the skin's book goes into the gem clicked.
    if let Some(gem) = clicked
        && let Some(held) = hand.held
    {
        // Titanium's active memorize refuses the placer before changing
        // the carried spell (0x4ecb56 -> 0x556fa1).
        if online.world().ability_reply_pending()
            || super::spellbook::titanium_memorizing(online.world())
        {
            return;
        }
        hand.held = None;
        let (names, messages, _) = &definitions;
        let refusal = super::spellbook::memorize_held(
            held,
            gem,
            (&online, &outbox),
            (names, messages),
            requests.as_deref_mut(),
            real.now(),
        );
        if let Some(said) = refusal {
            chat.refuse(said);
        }
        return;
    }
    let gem = forget
        .or(clicked)
        .or_else(|| (0..8).find(|gem| keys.pressed(Act::Gem(*gem))));
    let bar_action = hotbar::requested(online.world(), &keys, &bindings, &bar_clicks);
    let slot = hotbar::requested_slot(&keys, &bar_clicks);
    say_if_waiting(slot.is_some(), &online, &mut chat, &definitions.1);
    let gem = gem.or(match bar_action {
        Some(hotbar::Action::Gem(gem)) => Some(gem),
        _ => None,
    });
    if let Some(gem) = gem.filter(|_| !online.world().ability_reply_pending()) {
        // A manual cast from the gem, its key or a hotbutton cancels
        // the list before the press, even between songs. Forgetting
        // and the melody's own presses do not.
        if forget.is_none() {
            online.clear_melody();
        }
        press_gem(
            if forget.is_some() {
                GemIntent::Forget(gem)
            } else {
                GemIntent::Cast(gem)
            },
            (&mut chat, &mut online, &outbox),
            (&definitions.0, &definitions.1, &definitions.2),
            (&keys.map, options.as_deref()),
            real.now(),
        );
    }
    if let Some(action) = bar_action {
        run_hotbar_command(
            action,
            &liquid,
            &mut Runner {
                chat: &mut chat,
                asks: &mut asks,
                commands: &commands,
                online: &mut online,
                outbox: &outbox,
                qol: &options
                    .as_ref()
                    .map_or_else(Default::default, |options| options.options.qol),
            },
        );
    }
    let flying = flight_uses_duck(options.as_deref(), online.world());
    let requested = match requested_posture(&keys, online.world(), player_id, flying) {
        Ok(posture) => posture,
        // Titanium's sit toggle refuses under a mesmerize (read R19b 5).
        Err(_) if let Some(refusal) = seat_refusal(online.world(), &definitions.0) => {
            chat.refuse(definitions.1.said(refusal, &[]));
            None
        }
        Err(seat) => seat,
    };
    if let Some(posture) = requested {
        // The outbox shows why a stance did not go.
        let _ = outbox.post(online.world(), |stamp| {
            eq_client_core::ClientCommand::Posture(stamp.on(PostureCommand::Set {
                spawn_id: player_id,
                posture,
            }))
        });
    }
}

/// Says that a slot pressed has to wait, while an ability's answer is due.
fn say_if_waiting(
    pressed: bool,
    online: &super::online::OnlineState,
    chat: &mut super::chat::ChatState,
    messages: &messages::Messages,
) {
    if pressed && online.world().ability_reply_pending() {
        let said = messages
            .said_text(12084, "You can't use that command right now...")
            .typed(273);
        chat.history.push(crate::chat::system_line(said));
    }
}

fn run_hotbar_command(
    action: hotbar::Action,
    liquid: &crate::motion::Liquid<'_, '_>,
    runner: &mut Runner,
) {
    if let hotbar::Action::Ability(ability) = action {
        let in_water = liquid.feet_in(runner.online.world());
        super::abilities::use_ability(ability, runner.online, runner.outbox, in_water);
        return;
    }
    // The same use as `/discipline` and the Combat Abilities window.
    if let hotbar::Action::Discipline(spell) = action {
        runner.asks.ask(super::disciplines::Asked::Use(spell));
        return;
    }
    // Reuse the group acceptance handler or the binding's slash route.
    if let Some(command) = hotbar::command(action) {
        runner.button(command);
    } else if action == hotbar::Action::AcceptGroup && runner.outbox.current(runner.online.world())
    {
        super::group::accept(runner.online.world(), runner.outbox);
    }
}

/// The posture a key asks for. The sit toggle's choice comes back as an
/// error for the caller to check against its refusal first.
fn requested_posture(
    keys: &super::keys::Keys,
    world: &eq_client_core::world::ClientWorld,
    player_id: u16,
    flying: bool,
) -> Result<Option<eq_client_core::Posture>, Option<eq_client_core::Posture>> {
    use super::keys::Act;
    // The duck key toggles, as both programs' key dispatchers do (Titanium
    // 0x4619cd case 0x4623b1, EQMac 0x54050c): standing ducks, ducking
    // stands, and any other stance leaves the key alone.
    if keys.pressed(Act::Duck) && !flying {
        Ok(match world.posture(player_id) {
            Some(eq_client_core::PostureState::Ducking) => Some(eq_client_core::Posture::Standing),
            None | Some(eq_client_core::PostureState::Standing) => {
                Some(eq_client_core::Posture::Ducking)
            }
            Some(_) => None,
        })
    } else if keys.pressed(Act::SitStand) {
        Err(toggled_seat(world.posture(player_id), world.generation()))
    } else if keys.pressed(Act::Sit) {
        Ok(Some(eq_client_core::Posture::Sitting))
    } else if keys.pressed(Act::Stand) {
        Ok(Some(eq_client_core::Posture::Standing))
    } else {
        Ok(None)
    }
}

/// Flight uses Duck for descent only when its movement feature is available.
fn flight_uses_duck(
    options: Option<&crate::options::OptionsState>,
    world: &eq_client_core::world::ClientWorld,
) -> bool {
    options.is_some_and(|options| options.options.qol.on(eq_client_core::qol::Fix::Fly))
        && world.can(eq_client_core::Capability::Moving)
}

/// The native sit/stand command chooses a request from reported posture:
/// standing or ducking sits, and sitting stands. Where the generation's
/// toggle stands lying and looting players too (`SitToggle`; Titanium
/// 0x49dcfa, read R19), so does this; frozen keeps the earlier choice of
/// nothing, as that branch is unread on its own (recording checklist
/// 6.455). The Mac-era client's toggle is unread, so it keeps the earlier
/// choice.
pub(super) const fn toggled_seat(
    posture: Option<eq_client_core::PostureState>,
    generation: eq_client_core::GameDialect,
) -> Option<eq_client_core::Posture> {
    use eq_client_core::{Posture, PostureState};
    match posture {
        None | Some(PostureState::Standing | PostureState::Ducking) => Some(Posture::Sitting),
        Some(PostureState::Sitting) => Some(Posture::Standing),
        Some(PostureState::Lying | PostureState::Looting | PostureState::Bandaging)
            if generation.sit_toggle().stands_lying_and_looting =>
        {
            Some(Posture::Standing)
        }
        Some(_) => None,
    }
}

/// The line the generation's sit toggle refuses with (`SitToggle`;
/// Titanium `eqstr_us.txt` 0x3050), if it refuses: while a buff of the
/// player's carries effect 31 (mesmerize, read R19b 5). Only buffs whose
/// effects the installed spell data knows are counted, and only the slots,
/// not effects landed without one (recording checklist 6.455). The Mac-era
/// client's toggle is unread and never refuses.
fn seat_refusal(
    world: &eq_client_core::world::ClientWorld,
    names: &super::spellbook::SpellNames,
) -> Option<u32> {
    const MESMERIZE: u32 = 31;
    let refusal = world.generation().sit_toggle().mesmerize_refusal?;
    world
        .buffs()
        .slots()
        .into_iter()
        .flat_map(|slots| slots.values())
        .any(|buff| {
            names.mechanics(buff.spell_id).is_some_and(|mechanics| {
                mechanics
                    .effects
                    .iter()
                    .any(|effect| effect.id == MESMERIZE)
            })
        })
        .then_some(refusal)
}

/// Creates a consistently framed HUD group.
fn panel(commands: &mut Commands, parent: Entity, width: f32) -> Entity {
    let entity = commands
        .spawn((
            Node {
                width: px(width),
                padding: UiRect::all(px(10)),
                border: UiRect::all(px(1)),
                flex_direction: FlexDirection::Column,
                row_gap: px(5),
                ..default()
            },
            theme::surface(),
            super::windows::Frame::default(),
        ))
        .id();
    commands.entity(parent).add_child(entity);
    entity
}

fn row(commands: &mut Commands, parent: Entity, gap: f32) -> Entity {
    let entity = commands
        .spawn(Node {
            column_gap: px(gap),
            ..default()
        })
        .id();
    commands.entity(parent).add_child(entity);
    entity
}

fn label(commands: &mut Commands, parent: Entity, text: &str, size: Size, ink: Color) -> Entity {
    let entity = commands.spawn(theme::text(text, size, ink)).id();
    commands.entity(parent).add_child(entity);
    entity
}

/// Empty slots remain visibly unassigned until an ability is supplied.
fn slot(commands: &mut Commands, parent: Entity, key: &str, size: f32, spell: bool) -> Entity {
    let entity = commands
        .spawn((
            Node {
                width: px(size),
                height: px(if spell { 46 } else { 34 }),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(4)),
                padding: UiRect::all(px(4)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            BackgroundColor(theme::INSET),
            BorderColor::all(theme::EDGE),
        ))
        .id();
    commands.entity(parent).add_child(entity);
    let key_label = label(commands, entity, key, Size::Small, theme::INK);
    if spell {
        commands.entity(key_label).insert(Node {
            position_type: PositionType::Absolute,
            bottom: px(1),
            left: px(2),
            ..default()
        });
    }
    entity
}

/// Unknown values have no fill, so disconnected state cannot look like full health.
fn stat_bar(commands: &mut Commands, parent: Entity, stat: Stat) {
    let tint = stat.tint();
    let entity = commands
        .spawn((
            Node {
                height: px(14),
                padding: UiRect::horizontal(px(6)),
                border: UiRect::left(px(2)),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::INSET),
            BorderColor::all(tint),
        ))
        .id();
    commands.entity(parent).add_child(entity);
    let fill = commands
        .spawn((
            HudFill(stat),
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                height: percent(100),
                width: px(0),
                ..default()
            },
            BackgroundColor(tint.with_alpha(0.58)),
        ))
        .id();
    commands.entity(entity).add_child(fill);
    label(commands, entity, stat.label(), Size::Small, theme::INK);
    let value = label(commands, entity, "--", Size::Small, theme::INK);
    commands.entity(value).insert(HudLabel::Stat(stat));
}

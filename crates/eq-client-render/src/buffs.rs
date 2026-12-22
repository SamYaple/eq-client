//! Buff display and explicit right-click cancellation of a beneficial buff
//! in a received or modelled slot.
use super::{online::OnlineState, spell_icons, spellbook::SpellNames, windows};
use crate::controls_base::{Button, Interaction};
use crate::{
    skinned::Shows,
    theme::{self, Size},
};
use bevy::prelude::*;
use eq_client_core::{
    buffs::{
        BuffCommand, BuffTracker, Shown, TimeLeft,
        cancel::{Placement, Request},
    },
    qol::Fix,
    stamp::Stamped,
};
use std::{collections::BTreeMap, time::Instant};

#[derive(Component)]
pub(super) struct Panel;
#[derive(Component)]
pub(super) struct Body;
#[derive(Component)]
pub(super) struct Entry(u32);
#[derive(Component)]
pub(super) struct Unplaced(u16);
#[derive(Component)]
pub(super) struct Hint;

/// One ordinary own-buff display resolution, separate from spell authority.
pub(super) struct Presentation<'a> {
    names: &'a SpellNames,
    spell: u32,
    missing: bool,
}

pub(super) enum Icon {
    Spell(u32),
    Missing,
}

impl Icon {
    pub(super) fn image(self, art: &mut crate::sheets::Art) -> Option<ImageNode> {
        match self {
            Self::Spell(index) => art.spell(index),
            Self::Missing => art.unknown_buff(),
        }
    }
}

impl Presentation<'_> {
    pub(super) fn label(&self) -> String {
        if self.missing {
            "Unknown Spell".into()
        } else {
            self.names.label(self.spell)
        }
    }

    pub(super) fn icon(&self) -> Option<Icon> {
        if self.missing {
            Some(Icon::Missing)
        } else {
            self.names.icon(self.spell).map(Icon::Spell)
        }
    }

    fn beneficial(&self) -> Option<bool> {
        if self.missing {
            Some(false)
        } else {
            self.names.beneficial(self.spell)
        }
    }
}

fn resolve(names: &SpellNames, spell: u32, received: bool) -> Presentation<'_> {
    Presentation {
        names,
        spell,
        missing: received && (1..10_000).contains(&spell) && names.missing_buff_definition(spell),
    }
}

pub(super) fn presentation<'a>(names: &'a SpellNames, shown: Shown<'_>) -> Presentation<'a> {
    resolve(names, shown.spell_id(), matches!(shown, Shown::Slot(..)))
}

/// A right press binds the effect and its available cancellation evidence.
/// Releasing over a replacement, another control or another admission drops it.
#[derive(Resource, Default)]
pub(crate) struct BuffPress(Option<(Entity, Selection)>);

impl BuffPress {
    /// Discards a canceled script's press before a native release can use it.
    pub(crate) fn cancel(&mut self) {
        self.0 = None;
    }

    pub(crate) fn cancel_target(&mut self, entity: Entity) {
        if self.0.as_ref().is_some_and(|(target, _)| *target == entity) {
            self.cancel();
        }
    }
}

enum Selection {
    Slot(Stamped<Request>),
    Unplaced {
        session_id: u64,
        spell: u16,
        landed: Instant,
    },
}

impl Selection {
    fn from_shown(
        shown: Shown<'_>,
        world: &eq_client_core::world::ClientWorld,
        names: &SpellNames,
        outbox: &crate::outbox::Outbox,
    ) -> Option<Self> {
        if let Shown::Slot(slot, _) | Shown::Modelled(slot, _) = shown
            && !world.buffs().cancellation_slot_known(slot)
        {
            return None;
        }
        Some(match shown {
            Shown::Slot(slot, buff) => {
                let stamp = outbox.peek(world)?;
                Self::Slot(stamp.on(Request {
                    revision: world.buffs().revision(),
                    slot,
                    spell_id: buff.spell_id,
                    beneficial: names.beneficial(buff.spell_id),
                    cancellable: cancellable(names, buff.spell_id),
                    placement: eq_client_core::buffs::cancel::Placement::Received,
                }))
            }
            Shown::Modelled(slot, effect) => {
                let stamp = outbox.peek(world)?;
                let spell_id = u32::from(effect.spell_id);
                Self::Slot(stamp.on(Request {
                    revision: world.buffs().revision(),
                    slot,
                    spell_id,
                    beneficial: names.beneficial(spell_id),
                    cancellable: cancellable(names, spell_id),
                    placement: Placement::Modelled(
                        world.buffs().modelled_record(effect.spell_id)?.clone(),
                    ),
                }))
            }
            Shown::Unplaced(effect) => Self::Unplaced {
                session_id: world.session_id()?,
                spell: effect.spell_id,
                landed: world.buffs().landed(effect.spell_id)?,
            },
        })
    }
}

pub(super) fn shown_buff<'a>(
    buffs: &'a BuffTracker,
    entry: Option<&Entry>,
    unplaced: Option<&Unplaced>,
    shows: Option<&Shows>,
) -> Option<Shown<'a>> {
    if let Some(&Entry(slot)) = entry {
        return buffs
            .slots()?
            .get(&slot)
            .map(|buff| Shown::Slot(slot, buff));
    }
    if let Some(&Unplaced(spell)) = unplaced {
        // A landing the program would slot shows at its modelled slot.
        let effect = buffs.effects().get(&spell)?;
        return Some(
            buffs
                .slot_of(spell)
                .map_or(Shown::Unplaced(effect), |slot| {
                    Shown::Modelled(slot, effect)
                }),
        );
    }
    let &Shows::Buff(window, button) = shows? else {
        return None;
    };
    buffs.in_window(window, button)
}

#[allow(clippy::type_complexity)]
pub(super) fn cancel(
    mouse: Res<ButtonInput<MouseButton>>,
    online: Res<OnlineState>,
    names: Res<SpellNames>,
    outbox: ResMut<crate::outbox::Outbox>,
    buttons: Query<(
        Entity,
        &Interaction,
        Option<&Entry>,
        Option<&Unplaced>,
        Option<&Shows>,
    )>,
    (mut selected, inspection): (ResMut<BuffPress>, Option<Res<crate::spell_info::Gesture>>),
    mut chat: ResMut<crate::chat::ChatState>,
) {
    let world = online.world();
    if inspection.as_deref().is_some_and(|gesture| gesture.right) {
        selected.cancel();
        return;
    }
    if mouse.just_pressed(MouseButton::Right) {
        selected.cancel();
        for (entity, interaction, entry, unplaced, shows) in &buttons {
            if *interaction == Interaction::None {
                continue;
            }
            let Some(selection) = shown_buff(world.buffs(), entry, unplaced, shows)
                .and_then(|buff| Selection::from_shown(buff, world, &names, &outbox))
            else {
                continue;
            };
            selected.0 = Some((entity, selection));
            break;
        }
    }
    if mouse.just_released(MouseButton::Right) {
        let Some((entity, selection)) = selected.0.take() else {
            return;
        };
        let Ok((_, interaction, entry, unplaced, shows)) = buttons.get(entity) else {
            return;
        };
        if *interaction == Interaction::None {
            return;
        }
        let (stamp, request) = match selection {
            Selection::Slot(Stamped {
                stamp,
                command: request,
            }) => (stamp, request),
            Selection::Unplaced {
                session_id,
                spell,
                landed,
            } => {
                // Only a buff the player could otherwise cancel is refused
                // for its unknown slot; others stay silent, as a slotted
                // harmful or protected effect would be refused for its kind.
                if world.session_id() == Some(session_id)
                    && names.beneficial(u32::from(spell)) == Some(true)
                    && cancellable(&names, u32::from(spell)) == Some(true)
                    && world.buffs().landed(spell) == Some(landed)
                    && matches!(
                        shown_buff(world.buffs(), entry, unplaced, shows),
                        Some(Shown::Unplaced(effect)) if effect.spell_id == spell
                    )
                {
                    chat.refuse(format!(
                        "Cannot cancel {}: its current buff slot is unknown.",
                        names.label(u32::from(spell))
                    ));
                }
                return;
            }
        };
        let check = (|| {
            anyhow::ensure!(
                world.session_id() == Some(stamp.session_id),
                "The zone visit changed"
            );
            anyhow::ensure!(
                world.buffs().cancellation_slot_known(request.slot),
                "The selected buff slot is uncertain"
            );
            anyhow::ensure!(
                names.beneficial(request.spell_id) == request.beneficial,
                "Spell data changed; select the buff again"
            );
            anyhow::ensure!(
                cancellable(&names, request.spell_id) == request.cancellable,
                "Spell effects changed; select the buff again"
            );
            if let Placement::Modelled(record) = &request.placement {
                let spell = u16::try_from(request.spell_id)?;
                anyhow::ensure!(
                    world.buffs().slot_of(spell) == Some(request.slot)
                        && world.buffs().modelled_record(spell) == Some(record),
                    "The selected buff slot changed or is unavailable"
                );
            }
            request.check(world.buffs().revision(), world.buffs().slots())
        })();
        if let Err(error) = check {
            chat.refuse(format!("Buff cancellation refused: {error}"));
            return;
        }
        let _ = outbox.send(
            world,
            eq_client_core::ClientCommand::Buff(stamp.on(BuffCommand::Cancel(request))),
        );
    }
    if !mouse.pressed(MouseButton::Right) {
        selected.cancel();
    }
}

/// Ordinary cancellation excludes effect 101.
/// Missing mechanics never become permission to cancel.
fn cancellable(names: &SpellNames, spell: u32) -> Option<bool> {
    Some(
        !names
            .mechanics(spell)?
            .effects
            .iter()
            .any(|effect| effect.id == 101),
    )
}

/// Rebuilds only buff content, keeping the title bar and its saved layout
/// intact. Where the skin draws the window, it keeps only the frame, which
/// the skin fills.
#[allow(clippy::too_many_arguments)]
pub(super) fn update(
    mut commands: Commands,
    online: Res<OnlineState>,
    (shown, skinned): (Res<windows::Shown>, Res<crate::skinned::Skinned>),
    mut panels: Query<(Entity, &mut Node), With<Panel>>,
    bodies: Query<Entity, With<Body>>,
    mut previous: Local<Option<BTreeMap<u32, eq_client_core::Buff>>>,
    mut previous_effects: Local<BTreeMap<u16, eq_client_core::SpellEffect>>,
    mut previous_modelled: Local<BTreeMap<u32, u16>>,
) {
    // The player closes and opens the window from the selector.
    let display = if shown.is_open(windows::WindowId::Effects) {
        Display::Flex
    } else {
        Display::None
    };
    for (_, mut node) in &mut panels {
        if node.display != display {
            node.display = display;
        }
    }
    let Some(buffs) = online.world().buffs().slots() else {
        for (entity, _) in &panels {
            commands.entity(entity).despawn();
        }
        *previous = None;
        previous_effects.clear();
        previous_modelled.clear();
        return;
    };
    if previous.as_ref() == Some(buffs)
        && *previous_effects == *online.world().buffs().effects()
        && *previous_modelled == *online.world().buffs().modelled()
        && !panels.is_empty()
    {
        return;
    }
    *previous = Some(buffs.clone());
    previous_effects.clone_from(online.world().buffs().effects());
    previous_modelled.clone_from(online.world().buffs().modelled());
    if skinned.has(windows::WindowId::Effects) {
        if panels.is_empty() {
            let frame = windows::frame(
                &mut commands,
                windows::WindowId::Effects,
                Node {
                    display,
                    ..default()
                },
            );
            commands.entity(frame).insert(Panel);
        }
        return;
    }
    let body = if let Ok(body) = bodies.single() {
        commands.entity(body).despawn_children();
        body
    } else {
        let frame = windows::frame(
            &mut commands,
            windows::WindowId::Effects,
            Node {
                width: px(242),
                padding: UiRect::all(px(6)),
                row_gap: px(4),
                flex_direction: FlexDirection::Column,
                display,
                ..default()
            },
        );
        commands.entity(frame).insert(Panel);
        let body = commands
            .spawn((
                Body,
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    ..default()
                },
            ))
            .id();
        commands.entity(frame).add_child(body);
        body
    };
    content(&mut commands, body, buffs, online.world().buffs());
}

/// Builds icons from occupied server slots without renumbering holes.
/// The own list's order: received and modelled buffs together in slot
/// order, as the program holds them, a modelled one by its spell; then
/// those without a slot, as they landed.
pub(crate) fn drawn_order(
    buffs: &BTreeMap<u32, eq_client_core::Buff>,
    tracker: &eq_client_core::buffs::BuffTracker,
) -> (Vec<(u32, Option<u16>)>, Vec<u16>) {
    let mut slotted: Vec<(u32, Option<u16>)> = buffs.keys().map(|slot| (*slot, None)).collect();
    slotted.extend(
        tracker
            .modelled()
            .iter()
            .filter(|(slot, _)| !buffs.contains_key(slot))
            .map(|(slot, spell)| (*slot, Some(*spell))),
    );
    slotted.sort_unstable_by_key(|(slot, _)| *slot);
    let unslotted = tracker
        .unslotted()
        .map(|(effect, _)| effect.spell_id)
        .collect();
    (slotted, unslotted)
}

fn content(
    commands: &mut Commands,
    body: Entity,
    buffs: &BTreeMap<u32, eq_client_core::Buff>,
    tracker: &eq_client_core::buffs::BuffTracker,
) {
    let long_slots = tracker.long_slots();
    let shows = |slot: u32| {
        crate::skinned::Shows::Buff(
            if slot < long_slots {
                eq_client_core::buffs::EffectWindow::Long
            } else {
                eq_client_core::buffs::EffectWindow::Short
            },
            if slot < long_slots {
                slot
            } else {
                slot - long_slots
            },
        )
    };
    let button = || {
        (
            Button,
            Node {
                width: px(42),
                height: px(42),
                border: UiRect::all(px(1)),
                ..default()
            },
            BorderColor::all(theme::EDGE),
            BackgroundColor(theme::INSET),
        )
    };
    let caption = |slot: u32| {
        (
            Text::new((u64::from(slot) + 1).to_string()),
            theme::font(Size::Caption),
            Node {
                position_type: PositionType::Absolute,
                bottom: px(0),
                right: px(2),
                ..default()
            },
        )
    };
    let (slotted, unslotted) = drawn_order(buffs, tracker);
    commands.entity(body).with_children(|parent| {
        parent
            .spawn(Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(3),
                row_gap: px(3),
                ..default()
            })
            .with_children(|grid| {
                for &(slot, modelled) in &slotted {
                    match modelled {
                        None => grid
                            .spawn((Entry(slot), shows(slot), button()))
                            .with_children(|icon| {
                                icon.spawn(spell_icons::artwork(
                                    spell_icons::Source::Buff(slot),
                                    36.0,
                                ));
                                icon.spawn(caption(slot));
                            }),
                        Some(spell) => grid
                            .spawn((Unplaced(spell), shows(slot), button()))
                            .with_children(|icon| {
                                icon.spawn(spell_icons::artwork(
                                    spell_icons::Source::Effect(spell),
                                    36.0,
                                ));
                                icon.spawn(caption(slot));
                            }),
                    };
                }
                for &spell in &unslotted {
                    grid.spawn((Unplaced(spell), button()))
                        .with_children(|icon| {
                            icon.spawn(spell_icons::artwork(
                                spell_icons::Source::Effect(spell),
                                36.0,
                            ));
                        });
                }
            });
        parent.spawn((
            Hint,
            Text::new(if slotted.is_empty() && unslotted.is_empty() {
                "No active buffs"
            } else {
                "Hover an effect for details"
            }),
            theme::font(Size::Body),
            TextColor(theme::INK),
        ));
    });
}

/// Says what the hovered buff is and how long it has left, about, where the
/// quality-of-life fix counts it down ([`Fix::BuffTimeLeft`]), and otherwise
/// the duration the server gave without pretending it is a countdown.
pub(super) fn hover(
    (online, options): (Res<OnlineState>, Res<crate::options::OptionsState>),
    names: Res<SpellNames>,
    entries: Query<(&Entry, &Interaction)>,
    effects: Query<(&Unplaced, &Interaction)>,
    mut hints: Query<&mut Text, With<Hint>>,
    real: crate::real_clock::RealClock,
) {
    let now = real.now();
    let qol = &options.options.qol;
    let buffs = online.world().buffs();
    let hovered = entries
        .iter()
        .find(|(_, interaction)| **interaction != Interaction::None)
        .and_then(|(entry, _)| Some((entry.0, buffs.slots()?.get(&entry.0)?)));
    let text = hovered.map_or_else(
        || {
            if let Some((entry, _)) = effects
                .iter()
                .find(|(_, interaction)| **interaction != Interaction::None)
            {
                let effect = buffs.effects().get(&entry.0);
                let landed = buffs.landed(entry.0);
                return effect_details(entry.0, (effect, landed), &names, (qol, now));
            }
            if online
                .world()
                .buffs()
                .slots()
                .is_some_and(BTreeMap::is_empty)
                && online.world().buffs().effects().is_empty()
            {
                "No active buffs".into()
            } else {
                "Hover an effect for details".into()
            }
        },
        |(slot, buff)| details(buff, buffs.time_left(slot, now), &names, qol),
    );
    for mut hint in &mut hints {
        if hint.0 != text {
            hint.0.clone_from(&text);
        }
    }
}

/// What an effect without a slot is: its spell, its duration, counted down
/// from when it landed where the quality-of-life fix counts buffs down, and
/// its bonuses as the spell file has them for the caster's level.
fn effect_details(
    spell: u16,
    (effect, landed): (Option<&eq_client_core::SpellEffect>, Option<Instant>),
    names: &SpellNames,
    (qol, now): (&eq_client_core::qol::Settings, Instant),
) -> String {
    let spell = u32::from(spell);
    let duration =
        effect.and_then(|effect| names.mechanics(spell)?.base_duration(effect.caster_level));
    let level = effect.map(|effect| effect.caster_level);
    let duration = match duration.zip(landed) {
        Some((duration, landed)) if qol.on(Fix::BuffTimeLeft) => {
            time_left_label(base_time_left(duration, landed, now))
        }
        _ => base_duration_label(duration),
    };
    format!(
        "{}\n{duration}{}",
        names.label(spell),
        resource_hint(names.mechanics(spell), level)
    )
}

/// What a buff in a slot is: its spell, how long it has left where the
/// quality-of-life fix counts buffs down, or else the duration the server
/// last gave, and its bonuses as the spell file has them.
fn details(
    buff: &eq_client_core::Buff,
    left: Option<TimeLeft>,
    names: &SpellNames,
    qol: &eq_client_core::qol::Settings,
) -> String {
    let duration = match left {
        Some(left) if qol.on(Fix::BuffTimeLeft) => time_left_label(left),
        _ => format!("Server duration: {} ticks", buff.duration_ticks),
    };
    format!(
        "{}\n{duration}{}",
        resolve(names, buff.spell_id, true).label(),
        resource_hint(
            names.mechanics(buff.spell_id),
            Some(u16::from(buff.caster_level))
        )
    )
}

/// What is left at `now` of a spell's own duration, counted from when it
/// landed: the spell file's formula, as `EQEmu` reckons it, which the
/// server keeps to unless it gives the buff a slot of its own.
fn base_time_left(
    duration: eq_client_assets::spells::BaseDuration,
    landed: Instant,
    now: Instant,
) -> TimeLeft {
    use eq_client_assets::spells::BaseDuration;
    match duration {
        BaseDuration::Ticks(ticks) => TimeLeft::of_ticks(i64::from(ticks), landed, now),
        BaseDuration::Permanent | BaseDuration::Aura => TimeLeft::Lasting,
    }
}

/// How long a buff has left, in this client's words: about, since the
/// server's ticks do not keep to the client's clock.
fn time_left_label(left: TimeLeft) -> String {
    match left {
        TimeLeft::Lasting => "No time limit".into(),
        TimeLeft::About(left) if left.is_zero() => "About to fade".into(),
        TimeLeft::About(left) => {
            let seconds = left.as_secs();
            let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
            if hours > 0 {
                format!("About {hours}h {minutes}m left")
            } else if minutes > 0 {
                format!("About {minutes}m {seconds}s left")
            } else {
                format!("About {seconds}s left")
            }
        }
    }
}

/// The buff window owns its normal picture instead of the XML's sample.
#[derive(Component)]
struct BuffFrame(eq_client_assets::sidl::ButtonLook);

/// Unresolved spell classification must not inherit the XML sample's colour.
const fn normal_frame(beneficial: Option<bool>) -> Option<&'static str> {
    match beneficial {
        Some(true) => Some("BlueIconBackground"),
        Some(false) => Some("RedIconBackground"),
        None => None,
    }
}

/// Custom interaction states take precedence over the semantic normal picture.
fn frame_state(
    look: &eq_client_assets::sidl::ButtonLook,
    interaction: Interaction,
    greyed: bool,
) -> Option<&eq_client_assets::sidl::Piece> {
    if greyed {
        look.disabled.as_ref()
    } else {
        match interaction {
            Interaction::Pressed => look.pressed_flyby.as_ref().or(look.pressed.as_ref()),
            Interaction::Hovered => look.flyby.as_ref(),
            Interaction::None => None,
        }
    }
}

type BuffFrames<'w, 's> = Query<
    'w,
    's,
    (
        &'static Shows,
        &'static BuffFrame,
        &'static Interaction,
        Has<crate::skinned::Greyed>,
        &'static mut ImageNode,
    ),
>;

/// Resolves the current buff's normal art independently of slot provenance.
/// Only texture/rectangle change; tint, alpha, layout and child icons are retained.
fn frames(
    online: Res<OnlineState>,
    names: Res<SpellNames>,
    mut art: crate::sheets::Art,
    mut buttons: BuffFrames,
) {
    for (shows, BuffFrame(look), interaction, greyed, mut image) in &mut buttons {
        let Shows::Buff(window, index) = *shows else {
            continue;
        };
        let normal = normal_frame(
            online
                .world()
                .buffs()
                .in_window(window, index)
                .and_then(|shown| presentation(&names, shown).beneficial()),
        );
        let wanted = frame_state(look, *interaction, greyed)
            .and_then(|piece| art.cut(piece))
            .or_else(|| normal.and_then(|name| art.named(name)))
            .unwrap_or_else(|| ImageNode {
                image: bevy::image::TRANSPARENT_IMAGE_HANDLE,
                ..default()
            });
        if image.image != wanted.image || image.rect != wanted.rect {
            image.image = wanted.image;
            image.rect = wanted.rect;
        }
    }
}

/// Fills the effects windows' numbered buff-name labels through the feature's
/// presentation pass. The skin toolkit leaves these words to their owner.
fn skinned_labels(
    online: Res<OnlineState>,
    names: Res<SpellNames>,
    mut labels: Query<(&Shows, &mut Text)>,
) {
    for (shows, mut text) in &mut labels {
        let Shows::BuffName(window, index) = *shows else {
            continue;
        };
        let wanted = online
            .world()
            .buffs()
            .in_window(window, index)
            .map_or_else(String::new, |shown| presentation(&names, shown).label());
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
}

/// Names the buff under the pointer in the skin's effects windows, as the
/// client's own window does.
pub(super) fn skinned_details(
    (online, options): (Res<OnlineState>, Res<crate::options::OptionsState>),
    names: Res<SpellNames>,
    mut buttons: Query<(
        &crate::skinned::Shows,
        &Interaction,
        &mut crate::tooltip::Tooltip,
    )>,
    real: crate::real_clock::RealClock,
) {
    let now = real.now();
    let qol = &options.options.qol;
    let buffs = online.world().buffs();
    for (shows, interaction, mut tooltip) in &mut buttons {
        let crate::skinned::Shows::Buff(window, button) = *shows else {
            continue;
        };
        if *interaction == Interaction::None {
            continue;
        }
        let text = match buffs.in_window(window, button) {
            Some(eq_client_core::buffs::Shown::Slot(slot, buff)) => {
                details(buff, buffs.time_left(slot, now), &names, qol)
            }
            Some(
                eq_client_core::buffs::Shown::Modelled(_, effect)
                | eq_client_core::buffs::Shown::Unplaced(effect),
            ) => effect_details(
                effect.spell_id,
                (Some(effect), buffs.landed(effect.spell_id)),
                &names,
                (qol, now),
            ),
            None => String::new(),
        };
        if tooltip.0 != text {
            tooltip.0 = text;
        }
    }
}

/// Opens the skin's short effects window while the player has a short
/// effect, such as a song, and closes it with the last one. Without the
/// skin's effects window, or a client known to have the short one, the
/// client's own lists them with the rest.
pub(super) fn short_window(
    (online, settings): (Res<OnlineState>, Res<crate::ViewerSettings>),
    skinned: Res<crate::skinned::Skinned>,
    mut shown: ResMut<windows::Shown>,
) {
    let id = windows::WindowId::ShortEffects;
    // Only the client generations known to have the window open it.
    let wanted = settings.0.installed_client.short_effects()
        && skinned.has(windows::WindowId::Effects)
        && online.world().buffs().has_short();
    if wanted != shown.is_open(id) {
        if wanted {
            shown.open(id);
        } else {
            shown.close(id);
        }
    }
}

/// Shows unmodified local bonuses without presenting them as server-confirmed totals.
fn resource_hint(
    mechanics: Option<&eq_client_assets::spells::Mechanics>,
    level: Option<u16>,
) -> String {
    let Some((mechanics, level)) = mechanics.zip(level.filter(|level| *level != 0)) else {
        return "\nBonuses unavailable".into();
    };
    let projection = mechanics.resource_projection(|effect| effect.base_magnitude(level));
    let stats = projection.modifiers;
    let mut lines = Vec::new();
    let attributes = [
        ("STR", stats.strength),
        ("STA", stats.stamina),
        ("DEX", stats.dexterity),
        ("AGI", stats.agility),
        ("INT", stats.intelligence),
        ("WIS", stats.wisdom),
        ("CHA", stats.charisma),
    ]
    .into_iter()
    .filter(|(_, value)| *value != 0)
    .map(|(label, value)| format!("{label} {value:+}"))
    .collect::<Vec<_>>();
    if !attributes.is_empty() {
        lines.push(attributes.join(" | "));
    }
    for (label, value) in [
        ("Max HP", stats.hit_points),
        ("Max mana", stats.mana),
        ("Max endurance", stats.endurance),
    ] {
        if value != 0 {
            lines.push(format!("{label} {value:+}"));
        }
    }
    let mut hint = if lines.is_empty() {
        String::new()
    } else {
        format!("\nBase bonuses (estimate)\n{}", lines.join("\n"))
    };
    if !projection.unresolved.is_empty() {
        hint.push_str("\nSome effects unavailable");
    }
    hint
}

/// Keeps local formula estimates distinct from remaining time reported by the server.
fn base_duration_label(duration: Option<eq_client_assets::spells::BaseDuration>) -> String {
    use eq_client_assets::spells::BaseDuration;
    match duration {
        Some(BaseDuration::Ticks(ticks)) => {
            format!("Local base: {ticks} ticks\nRemaining time unavailable")
        }
        Some(BaseDuration::Permanent) => "Local base: permanent".into(),
        Some(BaseDuration::Aura) => "Local base: aura".into(),
        None => "Duration unavailable".into(),
    }
}

/// Registers the buff windows: they follow the world's buffs, then take the
/// pointer, show their details and the short window and cancel on a click,
/// after the spellbook's scribe prompt and before the spell icons, the logs
/// and the options' session report in the frame's presentation.
pub(crate) struct BuffsPlugin;

impl Plugin for BuffsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (update, (hover, skinned_details, short_window, cancel))
                .chain()
                .after(crate::spellbook::scribe_presentation)
                .before(crate::spell_icons::update)
                .before(crate::logs::write)
                .before(crate::options::tell_session)
                .in_set(crate::Stage::Present),
        );
        // The normal art follows skin construction and button states. It must
        // not join the earlier buff group, which precedes spell icon updates.
        app.add_systems(
            Update,
            (frames, skinned_labels)
                .in_set(crate::Slot::Fill)
                .in_set(crate::Stage::Present),
        );
    }
}

/// How an effects window binds its skin's buttons: `Buff0` on are its slots
/// in order, each shown only while it holds a buff, as the official client
/// leaves an empty slot blank; hovering one names its buff.
pub(crate) struct Skin(pub(crate) eq_client_core::buffs::EffectWindow);

/// The buff whose name a label of an effects window shows, by the label's
/// number (`EQType`): 500 on for the long window's buttons and 600 on for
/// the short one's, as the skins that name their buffs number them. Other
/// windows' labels keep their own numbering.
pub(crate) const fn effect_label(kind: u32) -> Option<(eq_client_core::buffs::EffectWindow, u32)> {
    use eq_client_core::buffs::EffectWindow;
    match kind {
        500..=599 => Some((EffectWindow::Long, kind - 500)),
        600..=699 => Some((EffectWindow::Short, kind - 600)),
        _ => None,
    }
}

impl crate::skinned::SkinWindow for Skin {
    fn resizing(&self) -> Option<crate::skinned::Resizing> {
        (self.0 == eq_client_core::buffs::EffectWindow::Long)
            .then_some(crate::skinned::Resizing::Declared)
    }

    fn holds_stacked(&self) -> bool {
        true
    }

    fn numbered(
        &self,
        kind: u32,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Shows> {
        // Either effects window reads the number alike.
        effect_label(kind).map(|(window, index)| crate::skinned::Shows::BuffName(window, index))
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::{Bound, Shows};
        let window = self.0;
        let index = id.strip_prefix("Buff")?.parse::<u32>().ok()?;
        Some(
            Bound::new(("Buff", window, index), move |drawn, site| {
                drawn.insert((
                    Shows::Buff(window, index),
                    BuffFrame(site.button.look.clone()),
                    ImageNode {
                        image: bevy::image::TRANSPARENT_IMAGE_HANDLE,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                    Visibility::Hidden,
                    Interaction::default(),
                    crate::tooltip::Tooltip::default(),
                ));
            })
            .look(crate::skinned::Look::Bare)
            .stacked(Some(index))
            .sets_picture()
            .inside(move |inner, site, _| {
                let (place, size) = crate::skinned::buff_icon_place(site.button, site.area);
                inner.spawn(crate::spell_icons::artwork_at(
                    crate::spell_icons::Source::Window(window, index),
                    place,
                    size,
                ));
            }),
        )
    }
}

#[cfg(test)]
mod tests;

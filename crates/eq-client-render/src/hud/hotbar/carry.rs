//! Hotkeys on the cursor, as the official client puts a control on a
//! hotbutton: holding the left button on a spell gem, a hotbutton, an
//! Actions window button or a worn or carried item with a click effect picks
//! its hotkey up, and a click on a hotbutton puts it down there.
//!
//! Titanium dispatches its held-button notification after more than 750ms
//! (0x4a9741, 0x5b0050, 0x5bb040). Its hotbar handler 0x51550d picks up a
//! nonempty stored shortcut and clears/persists its source slot; placing one
//! replaces the destination and carries its old shortcut, independent of whether
//! either action can activate. Native snippets and installed art stay external.
//!
//! Releasing on the original hotbutton keeps the shortcut on the cursor;
//! releasing on another places it there. Dragging a hotbar shortcut off the bar,
//! clicking elsewhere with one carried, or Escape discards only the shortcut.
//! Changing profile/layout or losing input ownership cancels the gesture. The
//! cursor artwork is this client's presentation and still needs visual acceptance.
//!
//! Each control says what a hold picks up from it where it is built, with
//! [`Pickable`], and the systems that act on its clicks read them through
//! [`crate::clicks::Clicks`]. A quick click on such a control acts when the
//! button is let go, so a hold never clicks too. A press with something else
//! on the cursor acts at once, putting it down, as on an item's place; a
//! press with Shift, Ctrl or Alt, or on a control with nothing to pick up,
//! clicks as every button does, when let go over it, or at once on a control
//! that acts on the press ([`crate::clicks::OnPress`]).
use super::{Action, Bindings};
use crate::abilities::AbilityButton;
use bevy::{prelude::*, ui::RelativeCursorPosition};
use eq_client_core::{inventory::InventorySlot, world::ClientWorld};
use std::time::{Duration, Instant};

/// How long the left button is held on a control before its hotkey comes
/// onto the cursor. Titanium dispatches strictly after 750ms (0x4a9741).
pub(crate) const HOLD: Duration = Duration::from_millis(750);

/// The keys that bypass hotkey pickup, such as Shift-click on a stack.
const MODIFIERS: [KeyCode; 6] = [
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::AltLeft,
    KeyCode::AltRight,
];

/// What a control gives the action bar, held or bound with Ctrl and a
/// number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// A spell gem, from 0: its spell, while it holds one.
    Gem(u8),
    /// A hotbutton, from 0: its stored shortcut, even when its action is
    /// temporarily unusable. Picking it up removes only this binding.
    Slot(usize),
    /// An Actions window ability button: the ability it holds now.
    Ability(AbilityButton),
    /// An inventory place: the item there, while it is worn or carried (not
    /// in the bank, on the cursor, in a trade or a world container) and has a
    /// click effect.
    Item(InventorySlot),
    /// An Actions window button that always does the same.
    Fixed(Action),
}

impl Source {
    /// What the control gives now, if anything: the one rule for what goes
    /// on the action bar, whether a hold picks it up or a key binds it.
    pub(crate) fn binding(
        self,
        world: &ClientWorld,
        bindings: &Bindings,
        choices: &crate::abilities::Choices,
    ) -> Option<Action> {
        match self {
            Self::Gem(gem) => world.gem(usize::from(gem)).map(|_| Action::Gem(gem)),
            Self::Slot(index) => bindings.0.get(index).copied().flatten(),
            Self::Ability(button) => crate::abilities::assigned(world, choices, button),
            Self::Item(slot) => world
                .inventory()
                .items()
                .get(&slot)
                .filter(|item| {
                    (slot.is_equipment() || slot.is_carried()) && item.activation.effect.is_some()
                })
                .map(|item| Action::Item {
                    slot,
                    id: item.details.id,
                }),
            Self::Fixed(action) => Some(action),
        }
    }
}

/// A control a hold picks a hotkey up from, and what it gives.
#[derive(Component, Clone, Copy, Debug)]
#[require(RelativeCursorPosition)]
pub(crate) struct Pickable(pub(crate) Source);

/// A press under way on a control a hold picks up from.
#[derive(Clone, Copy, Debug)]
struct Held {
    entity: Entity,
    source: Source,
    hotkey: Action,
    since: Instant,
    /// Whether the hold has picked the hotkey up.
    picked: bool,
}

/// What the left button does to the controls a hold picks up from, frame by
/// frame ([`route`]).
#[derive(Resource, Default, Debug)]
pub(crate) struct Presses {
    held: Option<Held>,
    /// The control clicked this frame.
    clicked: Option<Entity>,
    taken: bool,
    editing: Option<Editing>,
}

/// The admission/profile and exact layout that own a pending/cursor operation.
/// A replacement cannot retarget the captured shortcut to a different layout.
#[derive(Debug)]
struct Editing {
    admission: Option<u64>,
    profile: Option<crate::profile_files::CharacterProfile>,
    slots: [Option<Action>; 10],
    layout_revision: u64,
}

impl Editing {
    fn capture(
        world: &ClientWorld,
        profile: &crate::profile_files::Profile,
        bindings: &Bindings,
    ) -> Self {
        Self {
            admission: world.session_id(),
            profile: profile.key(),
            slots: bindings.0,
            layout_revision: bindings.revision(),
        }
    }

    fn matches(
        &self,
        world: &ClientWorld,
        profile: &crate::profile_files::Profile,
        bindings: &Bindings,
    ) -> bool {
        self.admission == world.session_id()
            && self.layout_revision == bindings.revision()
            && self.slots == bindings.0
            && self
                .profile
                .as_ref()
                .map(|key| (key.character.as_str(), key.world.as_str()))
                == profile.names()
    }
}

impl Presses {
    /// Whether this frame's press went to the hotkey on the cursor, which it
    /// put down or threw away, so it does nothing else.
    pub(crate) const fn taken(&self) -> bool {
        self.taken
    }

    /// A mouse hold which Escape can cancel before any binding changes.
    pub(crate) const fn pending(&self) -> bool {
        self.held.is_some()
    }

    fn cancel(&mut self, carry: &mut Carry, button: &mut crate::clicks::LeftButton) {
        self.taken = true;
        self.held = None;
        self.clicked = None;
        self.editing = None;
        carry.0 = None;
        button.cancel();
    }

    /// Whether the hold rule clicked this control this frame.
    pub(crate) fn clicked(&self, control: Entity) -> bool {
        self.clicked == Some(control)
    }

    /// Withdraw a script-owned control without clearing another native
    /// control's hold, click, cursor shortcut or drag ownership.
    pub(crate) fn cancel_target(&mut self, control: Entity) {
        if self.held.is_some_and(|held| held.entity == control) {
            self.held = None;
            self.editing = None;
        }
        if self.clicked == Some(control) {
            self.clicked = None;
        }
    }
}

#[cfg(test)]
impl Carry {
    /// This hotkey on the cursor, as a hold puts it there.
    pub(crate) const fn holding(hotkey: Action) -> Self {
        Self(Some(hotkey))
    }
}

#[cfg(test)]
impl Presses {
    /// Takes the press under way back past the hold time, as if held that
    /// long.
    pub(crate) fn hold_past(&mut self) {
        if let Some(held) = self.held.as_mut() {
            held.since = held
                .since
                .checked_sub(HOLD + Duration::from_millis(1))
                .unwrap();
        }
    }
}

/// The hotkey riding the cursor.
#[derive(Resource, Default, Debug)]
pub(crate) struct Carry(Option<Action>);

/// The game cursor takes priority over an editable hotbar shortcut.
pub(crate) fn cursor_busy(world: &ClientWorld, hand: &crate::spellbook::BookHand) -> bool {
    world
        .inventory()
        .items()
        .contains_key(&InventorySlot::CURSOR)
        || crate::coins::on_cursor(world).is_some()
        || hand.held.is_some()
}

impl Carry {
    /// The hotkey on the cursor, if one is.
    pub(crate) const fn hotkey(&self) -> Option<Action> {
        self.0
    }

    /// Puts a hotkey on the cursor, as `/hotbutton` attaches the social it
    /// makes (0x4fd91e, read R45b), replacing whatever was there.
    pub(crate) const fn put(&mut self, hotkey: Action) {
        self.0 = Some(hotkey);
    }
}

/// A picture a hotkey shows on the cursor, by its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picture {
    /// A spell's icon.
    Spell(u32),
    /// An item's icon.
    Item(u32),
}

impl Picture {
    /// The picture, from the installation's art.
    pub(crate) fn image(self, art: &mut crate::sheets::Art) -> Option<ImageNode> {
        match self {
            Self::Spell(icon) => art.spell(icon),
            Self::Item(icon) => art.item(icon),
        }
    }
}

/// What the cursor shows of a hotkey: a gem's spell, with its icon, the
/// item it uses, with its picture, or else the words a hotbutton shows for
/// it. Inferred: what the official client shows there is not checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Face {
    pub(crate) picture: Option<Picture>,
    pub(crate) words: String,
}

impl Face {
    /// How a hotkey looks on the cursor now.
    pub(crate) fn of(
        hotkey: Action,
        world: &ClientWorld,
        names: &crate::spellbook::SpellNames,
    ) -> Self {
        let spell = match hotkey {
            Action::Gem(gem) => world.gem(usize::from(gem)),
            _ => None,
        };
        let item = match hotkey {
            Action::Item { slot, id } => world
                .inventory()
                .items()
                .get(&slot)
                .filter(|item| item.details.id == id),
            _ => None,
        };
        if let Some(spell) = spell {
            Self {
                picture: names.icon(spell).map(Picture::Spell),
                words: names.label(spell),
            }
        } else if let Some(item) = item {
            Self {
                picture: item.details.icon.map(Picture::Item),
                words: item.details.name.clone(),
            }
        } else {
            Self {
                picture: None,
                words: match hotkey {
                    Action::Gem(gem) => format!("Spell gem {}", gem + 1),
                    Action::Item { .. } => "Item shortcut".into(),
                    _ => super::caption_text(Some(hotkey), world, names),
                },
            }
        }
    }
}

/// The controls, with what a hold picks up from each that can.
type Controls<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Interaction,
        Option<&'static Pickable>,
        Has<crate::clicks::OnPress>,
        Option<&'static RelativeCursorPosition>,
        Has<crate::tooltip::ScriptPressed>,
    ),
>;

/// Decides what this frame's left button does with hotkeys: a hold picks one
/// up, a press with one on the cursor puts it down on a hotbutton or throws
/// it away, and a quick press says which control it clicked. Anything else
/// coming onto the cursor (an item, coins, a spell from the book) throws the
/// hotkey away, as a spell from the book gives way to them, and so does
/// leaving the world.
///
/// It reads the button's state, not `Interaction`: Bevy lets a held
/// control's `Interaction` go when the pointer leaves the window, and marks
/// the control under the pointer hovered when the button is let go, which is
/// how a hotbutton under a released hold is found.
#[allow(
    clippy::too_many_lines,
    reason = "keep ownership, pickup and release decisions in gesture order"
)]
pub(crate) fn route(
    (keys, real): (crate::keys::Keys, crate::real_clock::RealClock),
    mouse: Res<ButtonInput<MouseButton>>,
    (online, hand): (
        Res<crate::online::OnlineState>,
        Res<crate::spellbook::BookHand>,
    ),
    (profile, escape): (
        Res<crate::profile_files::Profile>,
        Res<crate::escape::Escape>,
    ),
    (mut bindings, choices): (ResMut<Bindings>, Res<crate::abilities::Choices>),
    (mut carry, mut presses, mut button): (
        ResMut<Carry>,
        ResMut<Presses>,
        ResMut<crate::clicks::LeftButton>,
    ),
    mut controls: Controls,
) {
    let now = real.now();
    presses.clicked = None;
    presses.taken = false;
    let world = online.world();
    let active = carry.0.is_some() || presses.pending();
    let busy = cursor_busy(world, &hand);
    let replaced = presses
        .editing
        .as_ref()
        .is_some_and(|editing| !editing.matches(world, &profile, &bindings));
    let focused = keys.window_focused();
    let can_edit = world.connected() && world.player().is_some();
    let unavailable = !focused || !can_edit;
    if active && (busy || replaced || unavailable || *escape == crate::escape::Escape::Hotbar) {
        presses.cancel(&mut carry, &mut button);
        return;
    }
    if !focused {
        return;
    }
    if mouse.just_pressed(MouseButton::Left) {
        let under = controls
            .iter()
            .filter(|(_, interaction, ..)| **interaction == Interaction::Pressed)
            .find_map(|(entity, _, pickable, on_press, ..)| {
                pickable.map(|pickable| (entity, pickable.0, on_press))
            });
        presses.held = None;
        presses.editing = None;
        if let Some(hotkey) = carry.0 {
            presses.taken = true;
            carry.0 = match under {
                Some((_, Source::Slot(index), _)) => put_down(&mut bindings, index, hotkey),
                _ => None,
            };
            if carry.0.is_some() {
                presses.editing = Some(Editing::capture(world, &profile, &bindings));
            }
            button.cancel();
            for (_, mut interaction, ..) in &mut controls {
                if *interaction == Interaction::Pressed {
                    *interaction = Interaction::Hovered;
                }
            }
        } else if let Some((entity, source, on_press)) = under {
            let plain = !keys.input.any_pressed(MODIFIERS);
            if plain
                && can_edit
                && !busy
                && let Some(hotkey) = source.binding(world, &bindings, &choices)
            {
                button.claim(entity);
                presses.held = Some(Held {
                    entity,
                    source,
                    hotkey,
                    since: now,
                    picked: false,
                });
                presses.editing = Some(Editing::capture(world, &profile, &bindings));
            } else if on_press || busy {
                button.claim(entity);
                presses.clicked = Some(entity);
            }
        }
    }
    let Some(mut held) = presses.held else {
        return;
    };
    let over_source =
        controls
            .get(held.entity)
            .ok()
            .map(|(_, interaction, _, _, relative, scripted)| {
                *interaction != Interaction::None
                    && (scripted || relative.is_some_and(RelativeCursorPosition::cursor_over))
            });
    // A layout switch can reuse the same entity for another social. Compare
    // the shortcut captured on press before turning a release into a click.
    if over_source.is_none()
        || matches!(held.source, Source::Fixed(Action::Social(_)))
            && controls
                .get(held.entity)
                .ok()
                .and_then(|(_, _, pickable, ..)| pickable.map(|p| p.0))
                != Some(held.source)
    {
        presses.cancel(&mut carry, &mut button);
        return;
    }
    let released = mouse.just_released(MouseButton::Left);
    // A reset/capture of the physical button is not a release and cannot click.
    if !mouse.pressed(MouseButton::Left) && !released {
        presses.cancel(&mut carry, &mut button);
        return;
    }
    // Also check the deadline on a release frame: a slow frame must not turn a
    // long hold into activation merely because no held frame was rendered.
    if !held.picked && expired(held.since, now) {
        if over_source != Some(true)
            || held.source.binding(world, &bindings, &choices) != Some(held.hotkey)
        {
            presses.cancel(&mut carry, &mut button);
            return;
        }
        held.picked = true;
        if let Source::Slot(index) = held.source {
            bindings.0[index] = None;
        }
        carry.0 = Some(held.hotkey);
        presses.editing = Some(Editing::capture(world, &profile, &bindings));
    }
    if !released {
        presses.held = Some(held);
        return;
    }
    presses.held = None;
    if !held.picked {
        if over_source == Some(true) {
            presses.clicked = Some(held.entity);
        }
        presses.editing = None;
        return;
    }
    presses.taken = true;
    button.cancel();
    if let Some(hotkey) = carry.0 {
        let over = controls
            .iter()
            .find_map(
                |(_, interaction, pickable, _, relative, scripted)| match pickable {
                    Some(Pickable(Source::Slot(index)))
                        if *interaction != Interaction::None
                            && (scripted
                                || relative.is_some_and(RelativeCursorPosition::cursor_over)) =>
                    {
                        Some(*index)
                    }
                    _ => None,
                },
            );
        match over {
            Some(index) if held.source != Source::Slot(index) => {
                carry.0 = put_down(&mut bindings, index, hotkey);
            }
            None if matches!(held.source, Source::Slot(_)) => carry.0 = None,
            _ => (),
        }
    }
    presses.editing = carry
        .0
        .map(|_| Editing::capture(world, &profile, &bindings));
}

fn expired(since: Instant, now: Instant) -> bool {
    now.saturating_duration_since(since) > HOLD
}

/// Places a shortcut and carries the exact previous binding, including one
/// whose current action cannot activate. This never moves an inventory item.
fn put_down(bindings: &mut Bindings, index: usize, hotkey: Action) -> Option<Action> {
    let lifted = bindings.0.get(index).copied().flatten();
    *bindings.0.get_mut(index)? = Some(hotkey);
    lifted
}

#[cfg(test)]
#[path = "../tests/hotbar_carry_pointer_tests.rs"]
pub(crate) mod pointer_tests;

#[cfg(test)]
#[path = "../tests/hotbar_carry.rs"]
mod tests;

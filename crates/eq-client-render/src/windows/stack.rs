//! Which windows are open and which is in front: the floating windows stack
//! in the order the player last clicked or opened them, Escape closes the top
//! one, and the windows the player opens and closes do so from the selector
//! or their key, the same way for each.
use super::{
    pointer::{Point, Pointer},
    registry::{Layer, Toggle, WindowId},
};
use crate::controls_base::Interaction;
use crate::theme;
use bevy::prelude::*;
use eq_client_state::{ask, asks::Asks};
use std::collections::BTreeSet;

/// The floating windows from the back to the front.
#[derive(Resource)]
pub(crate) struct Stack(Vec<WindowId>);

impl Default for Stack {
    fn default() -> Self {
        Self(
            WindowId::ALL
                .into_iter()
                .filter(|id| id.describe().layer.stacked())
                .collect(),
        )
    }
}

impl Stack {
    /// Brings a window to the front.
    pub(crate) fn raise(&mut self, id: WindowId) {
        if self.0.last() == Some(&id) {
            return;
        }
        self.0.retain(|other| *other != id);
        self.0.push(id);
    }

    /// A detached chat group stays open across HUD rebuilds. Its membership
    /// determines when it joins or leaves the stack.
    pub(crate) fn sync_chat_groups(&mut self, groups: &super::Groups) {
        self.0
            .retain(|id| !matches!(id, WindowId::ChatGroup(_)) || groups.contains(*id));
        for id in groups.detached() {
            if !self.0.contains(&id) {
                self.0.push(id);
            }
        }
    }

    /// The windows from the front to the back.
    pub(crate) fn front_to_back(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.0.iter().rev().copied()
    }

    /// Where a floating window draws: in front of every window below it in
    /// the stack.
    pub(crate) fn z(&self, id: WindowId) -> i32 {
        self.z_among(id, |_| true)
    }

    /// As [`Self::z`], counting only the windows `drawn` holds: a window
    /// with no frame needs no place, so the windows drawn keep within
    /// their layer however many windows the client has.
    pub(crate) fn z_among(&self, id: WindowId, drawn: impl Fn(WindowId) -> bool) -> i32 {
        let popup = id.describe().layer == Layer::Popup;
        let place = self
            .0
            .iter()
            .copied()
            .filter(|other| (other.describe().layer == Layer::Popup) == popup)
            .filter(|other| *other == id || drawn(*other))
            .position(|other| other == id)
            .unwrap_or(0);
        let base = if popup { Layer::Popup } else { Layer::Floating };
        base.base() + i32::try_from(place).unwrap_or(0)
    }
}

/// The windows open now, whether the player or something else opened them,
/// and those the player hid.
#[derive(Resource)]
pub(crate) struct Shown {
    open: BTreeSet<WindowId>,
    /// Windows something else opens that the player hid ([`Toggle::Hides`]):
    /// hidden, open or not, until the player shows them again.
    hidden: BTreeSet<WindowId>,
    /// Windows the active character cannot use, independent of saved choices.
    unavailable: BTreeSet<WindowId>,
}

impl Default for Shown {
    /// The effects window starts open, as in the official client, and the
    /// hotbar and spell gems are always open. The group window starts open
    /// too: the official client builds it shown (eqgame.exe 0x50c35a) and
    /// shows it again from its saved open state (0x43ba81). So does the
    /// Actions window, whose constructor asks to be shown (0x5a3670).
    fn default() -> Self {
        Self {
            open: [
                WindowId::Player,
                WindowId::Target,
                WindowId::Compass,
                WindowId::Effects,
                WindowId::Group,
                WindowId::ActionsWindow,
                WindowId::Spells,
                WindowId::Actions,
            ]
            .into(),
            hidden: BTreeSet::new(),
            unavailable: BTreeSet::new(),
        }
    }
}

impl Shown {
    pub(crate) fn is_open(&self, id: WindowId) -> bool {
        self.open.contains(&id)
    }

    /// Whether the window shows: open, and not hidden by the player.
    pub(crate) fn displayed(&self, id: WindowId) -> bool {
        self.is_open(id) && !self.hidden.contains(&id) && !self.unavailable.contains(&id)
    }

    /// Re-evaluates character eligibility without changing the player's
    /// saved show/hide choice. Returns whether the eligibility changed.
    pub(crate) fn available(&mut self, id: WindowId, available: bool) -> bool {
        if available {
            self.unavailable.remove(&id)
        } else {
            self.unavailable.insert(id)
        }
    }

    pub(crate) fn open(&mut self, id: WindowId) {
        self.open.insert(id);
    }

    pub(crate) fn close(&mut self, id: WindowId) {
        self.open.remove(&id);
    }

    /// Hides a window something else opens, or shows it again.
    pub(crate) fn hide(&mut self, id: WindowId, hidden: bool) {
        if hidden {
            self.hidden.insert(id);
        } else {
            self.hidden.remove(&id);
        }
    }

    /// The player closes a window, with its close box, its Done button or
    /// Escape: one something else opens is hidden, any other closed.
    pub(crate) fn dismiss(&mut self, id: WindowId) {
        if id.describe().toggle == Toggle::Hides {
            self.hidden.insert(id);
        } else {
            self.open.remove(&id);
        }
    }

    /// Whether the player left the window showing: open, for one the
    /// player opens, and not hidden, for one something else opens.
    pub(crate) fn chosen(&self, id: WindowId) -> bool {
        if id.describe().toggle == Toggle::Hides {
            !self.hidden.contains(&id)
        } else {
            self.is_open(id)
        }
    }

    /// Leaves the window as the player chose it, as [`Self::chosen`] reads.
    pub(crate) fn choose(&mut self, id: WindowId, showing: bool) {
        if id.describe().toggle == Toggle::Hides {
            self.hide(id, !showing);
        } else if showing {
            self.open(id);
        } else {
            self.close(id);
        }
    }

    /// The open windows.
    pub(crate) fn ids(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.open.iter().copied()
    }

    /// The selector, a key or a slash command flips the window: one the
    /// player opens opens or closes, one something else opens is hidden or
    /// shown.
    fn toggle(&mut self, id: WindowId) {
        let windows = if id.describe().toggle == Toggle::Hides {
            &mut self.hidden
        } else {
            &mut self.open
        };
        if !windows.remove(&id) {
            windows.insert(id);
        }
    }
}

/// A selector button that opens and closes a window.
#[derive(Component, Clone, Copy)]
#[require(crate::skinned::Stands(selector_stands))]
pub(crate) struct SelectorButton(pub WindowId);

/// On while its window is open, and greyed out where it is not offered.
fn selector_stands(world: &World, button: Entity) -> crate::skinned::Standing {
    let Some(selector) = world.get::<SelectorButton>(button) else {
        return default();
    };
    let online = world.resource::<crate::online::OnlineState>();
    crate::skinned::Standing {
        greyed: !selector.offered(online.world()),
        ..crate::skinned::Standing::on(world.resource::<Shown>().displayed(selector.0))
    }
}

impl SelectorButton {
    pub(crate) fn offered(self, world: &eq_client_core::world::ClientWorld) -> bool {
        super::selector::allowed(self.0, world)
    }
}

/// A selector button's label: the window's name and its key.
#[derive(Component, Clone, Copy)]
pub(super) struct SelectorLabel(pub(super) WindowId);

/// Brings the window under a fresh click to the front: the frontmost of the
/// open floating windows the pointer is over.
pub(crate) fn raise(
    mouse: Res<ButtonInput<MouseButton>>,
    pointer: Pointer,
    frames: Query<
        (
            &WindowId,
            &Node,
            &UiGlobalTransform,
            &ComputedNode,
            &GlobalZIndex,
        ),
        With<super::Frame>,
    >,
    mut stack: ResMut<Stack>,
) {
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(Point { at: cursor, .. }) = pointer.point() else {
        return;
    };
    let front = frames
        .iter()
        .filter(|(id, node, transform, computed, _)| {
            id.describe().layer.stacked()
                && node.display != Display::None
                && super::contains(cursor, transform, computed)
        })
        .max_by_key(|(_, _, _, _, z)| z.0)
        .map(|(id, ..)| *id);
    if let Some(front) = front {
        stack.raise(front);
    }
}

/// The window frames whose layout changed this frame.
type ChangedFrames<'w, 's> =
    Query<'w, 's, (&'static WindowId, &'static Node), (With<super::Frame>, Changed<Node>)>;

/// Brings a floating window to the front when it opens, whoever opened it:
/// the player, or the server with a merchant, a corpse or a give window. The
/// newest window is the one Escape closes first.
pub(crate) fn raise_opened(
    frames: ChangedFrames,
    drawn: Query<&WindowId, With<super::Frame>>,
    shown: Res<Shown>,
    mut open: Local<BTreeSet<WindowId>>,
    mut stack: ResMut<Stack>,
) {
    // Restore player windows in logical order. A frame can arrive later
    // with its first snapshot or be rebuilt without a new opening.
    if shown.is_changed() {
        open.retain(|id| id.describe().toggle != Toggle::Opens || shown.displayed(*id));
        for id in shown.ids() {
            let description = id.describe();
            if description.toggle == Toggle::Opens
                && description.layer.stacked()
                && description.layer != Layer::Popup
                && shown.displayed(id)
                && open.insert(id)
            {
                stack.raise(id);
            }
        }
    }
    // A window whose frame is gone closed with it, so its next one is new.
    open.retain(|id| {
        id.describe().toggle == Toggle::Opens || drawn.iter().any(|other| other == id)
    });
    for (id, node) in &frames {
        let description = id.describe();
        // Inspectors raise when their contents are presented, including
        // updates to a panel that's already visible.
        if description.toggle == Toggle::Opens
            || !description.layer.stacked()
            || description.layer == Layer::Popup
            || matches!(id, WindowId::ChatGroup(_))
        {
            continue;
        }
        if node.display == Display::None {
            open.remove(id);
        } else if open.insert(*id) {
            stack.raise(*id);
        }
    }
}

/// Draws each floating window at its place in the stack.
pub(crate) fn restack(
    stack: Res<Stack>,
    online: Res<crate::online::OnlineState>,
    mut frames: Query<(&WindowId, &mut GlobalZIndex)>,
) {
    let in_world = online.shows_world();
    let drawn: std::collections::BTreeSet<WindowId> = frames.iter().map(|(id, _)| *id).collect();
    for (id, mut z) in &mut frames {
        let layer = id.describe().layer;
        if !layer.stacked() {
            continue;
        }
        let wanted = stack.z_among(*id, |other| drawn.contains(&other))
            + if layer == Layer::Tool && (!in_world || *id == WindowId::Confirmation) {
                Layer::Tool.base() - Layer::Floating.base()
            } else {
                0
            };
        if z.0 != wanted {
            z.0 = wanted;
        }
    }
}

/// Applies the order of popups raised after pointer routing, including frames
/// spawned during presentation.
pub(crate) fn restack_popups(stack: Res<Stack>, mut frames: Query<(&WindowId, &mut GlobalZIndex)>) {
    let drawn: std::collections::BTreeSet<WindowId> = frames.iter().map(|(id, _)| *id).collect();
    for (id, mut z) in &mut frames {
        if id.describe().layer != Layer::Popup {
            continue;
        }
        let wanted = stack.z_among(*id, |other| drawn.contains(&other));
        if z.0 != wanted {
            z.0 = wanted;
        }
    }
}

/// A window a slash command or a script opens or closes, waiting for
/// [`toggle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Toggled(pub(crate) WindowId);
ask!(Toggled, Replaces, Taken, AnyWorld);

/// Opens and closes the windows the player toggles, from the selector,
/// their key or a slash command, and closes one when Escape picks it; hides
/// and shows the ones something else opens the same way. A window shown
/// comes to the front.
pub(crate) fn toggle(
    keys: crate::keys::Keys,
    (escape, mut asks): (Res<crate::escape::Escape>, ResMut<Asks>),
    buttons: crate::clicks::Clicks<SelectorButton>,
    (mut latency, clock): (
        Option<ResMut<super::latency::Trace>>,
        crate::real_clock::RealClock,
    ),
    online: Res<crate::online::OnlineState>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
) {
    if let crate::escape::Escape::Close(id) = *escape
        && id.describe().toggle == Toggle::Opens
    {
        shown.close(id);
    }
    let typed = asks.take::<Toggled>().map(|Toggled(id)| id);
    let pressed = WindowId::ALL.into_iter().filter(|id| {
        id.describe().toggle != Toggle::Never
            && (*id != WindowId::AlternateAdvancement
                || crate::outbox::aa_window_available(online.world()))
            && (keys.pressed(crate::keys::Act::Toggle(*id))
                || typed == Some(*id)
                || buttons
                    .iter()
                    .any(|button| button.0 == *id && button.offered(online.world())))
    });
    for id in pressed.collect::<Vec<_>>() {
        let measured = latency
            .as_deref_mut()
            .filter(|_| {
                id == WindowId::Inventory
                    && typed != Some(id)
                    && *escape != crate::escape::Escape::Close(id)
            })
            .and_then(|trace| {
                trace.dispatch(
                    &keys,
                    shown.is_open(id),
                    buttons.iter().filter(|button| button.0 == id).count(),
                    &clock,
                )
            });
        shown.toggle(id);
        if let Some(dispatch) = measured {
            dispatch.changed(shown.is_open(id), &clock);
        }
        if shown.displayed(id) {
            stack.raise(id);
        }
    }
}

/// Hides the HUD windows the player hid, such as the hotbar, and shows them
/// again; a floating one has no frame while hidden (see
/// [`crate::item_slots::frames`]).
pub(crate) fn hide(
    shown: Res<Shown>,
    mut frames: Query<(&WindowId, &mut Node), With<super::Frame>>,
) {
    for (id, mut node) in &mut frames {
        let description = id.describe();
        if description.toggle != Toggle::Hides || description.layer != Layer::Hud {
            continue;
        }
        let wanted = if shown.displayed(*id) {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != wanted {
            node.display = wanted;
        }
    }
}

/// A window's name as the selector shows it: "Inventory" for "INVENTORY".
pub(super) fn name(window: WindowId) -> String {
    match window {
        WindowId::Player => return "Player".into(),
        WindowId::Target => return "Target".into(),
        WindowId::ShortEffects => return "Short effects".into(),
        _ => {}
    }
    let title = window.describe().title.to_lowercase();
    let mut letters = title.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// Lights the selector's buttons whose windows are open, and names each
/// window's key from the key map.
pub(crate) fn light_selector(
    shown: Res<Shown>,
    online: Res<crate::online::OnlineState>,
    map: Res<crate::keys::KeyMap>,
    mut buttons: Query<(&SelectorButton, &Interaction, &mut BackgroundColor)>,
    mut labels: Query<(&SelectorLabel, &mut Text)>,
) {
    for (SelectorLabel(window), mut text) in &mut labels {
        let wanted = map.named(crate::keys::Act::Toggle(*window), &name(*window));
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
    for (button, interaction, mut color) in &mut buttons {
        let wanted = theme::button(
            button.offered(online.world()),
            shown.displayed(button.0),
            *interaction,
        );
        if color.0 != wanted {
            color.0 = wanted;
        }
    }
}

#[cfg(test)]
mod tests;

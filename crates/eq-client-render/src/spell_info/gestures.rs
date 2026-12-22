use super::display;
use crate::controls_base::Interaction;
use crate::{
    buffs, hud,
    inventory::right_button::{Action, Press},
    items::ItemState,
    keys::Keys,
    online::OnlineState,
    purchases::Titles,
    spellbook,
};
use bevy::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    entity: Entity,
    session: u64,
    spell: Option<u32>,
    place: Option<u8>,
}

/// The same right-button clock used by item inspection. A completed hold
/// consumes its release even if the pointer is over a replacement control.
#[derive(Default)]
pub(crate) struct Pointer {
    press: Press<Target>,
    held: bool,
}

#[derive(Resource, Default)]
pub(crate) struct Gesture {
    pub(crate) left: bool,
    pub(crate) right: bool,
    pub(crate) book_tap: Option<u8>,
    pub(crate) handles_book: bool,
}

type Controls<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Interaction,
        Option<&'static hud::SpellGem>,
        Option<&'static spellbook::BookPlace>,
        Option<&'static spellbook::BookEntry>,
        Option<&'static buffs::Entry>,
        Option<&'static buffs::Unplaced>,
        Option<&'static crate::skinned::Shows>,
    ),
>;

pub(crate) fn input(
    (keys, mouse, real): (
        Keys,
        Res<ButtonInput<MouseButton>>,
        crate::real_clock::RealClock,
    ),
    (online, book): (Res<OnlineState>, Res<spellbook::BookView>),
    (names, strings, titles): (
        Res<spellbook::SpellNames>,
        Res<hud::messages::Messages>,
        Res<Titles>,
    ),
    controls: Controls,
    mut pointer: Local<Pointer>,
    mut gesture: ResMut<Gesture>,
    mut items: ResMut<ItemState>,
) {
    let world = online.world();
    gesture.book_tap = None;
    gesture.right = false;
    gesture.handles_book = crate::generations::dialect(world.generation()).book_gestures;
    let left = mouse.pressed(MouseButton::Left);
    let left_up = mouse.just_released(MouseButton::Left);
    if mouse.just_pressed(MouseButton::Left) || (!left && !left_up) {
        gesture.left = false;
    }
    if !gesture.handles_book || !world.connected() || !keys.has_keyboard() {
        *pointer = Pointer::default();
        gesture.left = false;
        if items.spell.as_ref().is_some_and(|s| s.transient) {
            items.spell = None;
        }
        return;
    }
    let alt = keys
        .input
        .any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let right_up = mouse.just_released(MouseButton::Right);
    if !(alt && mouse.just_pressed(MouseButton::Left)
        || mouse.pressed(MouseButton::Right)
        || right_up
        || pointer.held)
    {
        return;
    }
    let target = controls.iter().find_map(
        |(entity, interaction, gem, place, row, entry, unplaced, shows)| {
            if *interaction == Interaction::None
                || (mouse.just_pressed(MouseButton::Left) && *interaction != Interaction::Pressed)
            {
                return None;
            }
            let spell = if let Some(gem) = gem {
                world.gem(usize::from(gem.0))
            } else if let Some(place) = place {
                book.spell(world.spell_book(), place.0)
            } else if let Some(row) = row {
                book.row_spell(world.spell_book(), row.0)
            } else {
                buffs::shown_buff(world.buffs(), entry, unplaced, shows)
                    .map(eq_client_core::buffs::Shown::spell_id)
            };
            if spell.is_none() && place.is_none() {
                return None;
            }
            Some(Target {
                entity,
                session: world.session_id()?,
                spell,
                place: place.map(|p| p.0),
            })
        },
    );
    let inspect = if alt && mouse.just_pressed(MouseButton::Left) && target.is_some() {
        gesture.left = true;
        target.and_then(|target| target.spell).map(|id| (id, false))
    } else {
        let action = pointer.press.action(&mouse, real.now(), target);
        if pointer.held {
            gesture.right = true;
            if right_up || !mouse.pressed(MouseButton::Right) {
                pointer.held = false;
                if items.spell.as_ref().is_some_and(|s| s.transient) {
                    items.spell = None;
                }
            }
        }
        match action {
            Some(Action::Inspect(target)) if target.spell.is_some() => {
                pointer.held = true;
                gesture.right = true;
                target.spell.map(|id| (id, true))
            }
            Some(Action::Tap(target)) => {
                gesture.book_tap = target.place;
                None
            }
            _ => None,
        }
    };
    if let Some((id, transient)) = inspect
        && let Some(spell) = display(world, id, &names, &strings, &titles, transient)
    {
        items.show_spell(spell);
    }
}

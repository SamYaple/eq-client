//! The bandolier: `/bandolier` and the skin's Bandolier window
//! (`EQUI_BandolierWnd.xml`, screen `BandolierWnd`), as the Titanium program
//! has them (0x466428, 0x4db1a2, 0x4bf5ba).
//!
//! A set is a name and what the player wore in the primary, secondary, range
//! and ammo slots when they saved it. There are four. Every change is asked
//! of the session, which makes a swap's moves itself or refuses; the window
//! shows the sets the session tells.
//!
//! - `/bandolier add NAME` saves what is worn into the set of exactly that
//!   name, or else into the first empty one. `delete NAME` and
//!   `activate NAME` find a set by its name, letter case aside, or by its
//!   number from 0. Each takes one word, or several in quotes.
//! - The window's Add asks for a name, and saves into the highlighted row
//!   unless another set has exactly that name. Use swaps to the highlighted
//!   set and Delete empties it, neither asking first. The last button makes a
//!   hotbutton that runs `/bandolier` for the set.
//! - While Auto Swap is checked, picking a row swaps to its set.
//! - The four pictures are the highlighted set's items: green where the
//!   player carries the item, red where they do not. An empty place is white.
//!
//! Where it departs from the program: a name that no set has is refused, where
//! the program reads it as set 0 and deletes that (labelled departure
//! `bandolier-unknown-set`). `add` without a name is refused, where the
//! program saves a set it then shows as empty (labelled departure
//! `bandolier-needs-name`). The list's right-click menu, which repeats the
//! four buttons, and a click on a picture, whose meaning is not read, are left
//! out (labelled departure `bandolier-no-menu`).
use crate::chat::commands::{Handled, Line};
use crate::controls_base::Button;
use crate::{
    Slot, Stage,
    chat::{ChatState, Said, system_line},
    clicks::Clicks,
    hud::messages::Messages,
    online::OnlineState,
    options::OptionsState,
    outbox::{Needs, Outbox},
    skinned::{Bound, Listed, SkinId, Standing, Stands},
    text_entry::TextEntry,
    theme,
    tooltip::Tooltip,
    windows::{Shown, WindowId},
};
use bevy::prelude::*;
use eq_client_core::{
    Capability, ClientCommand,
    bandolier::{Bandolier, BandolierCommand, BeltItem, SET_ITEMS, SETS},
    options::Toggle,
    world::ClientWorld,
};
use eq_client_state::{ask, asks::Asks};

const WINDOW: WindowId = WindowId::Bandolier;

/// The command's words for what to do, with this client's own where the
/// installation lacks them.
const ADD: (u32, &str) = (9306, "add");
const DELETE: (u32, &str) = (9309, "delete");
const ACTIVATE: (u32, &str) = (9310, "Activate");
/// The command itself, as a hotbutton writes it.
const COMMAND: (u32, &str) = (9305, "/bandolier");
/// How the command is used, in colour 15.
const USAGE: (u32, &str) = (
    9329,
    "Usage: /bandolier add, delete or activate, then a set's name.",
);
const USAGE_COLOUR: u32 = 15;
/// An empty set's row.
const EMPTY: (u32, &str) = (9338, "(empty)");
/// Every set is taken.
const FULL: (u32, &str) = (9344, "All four bandolier sets are taken.");
/// What the window's Add asks.
const PROMPT: (u32, &str) = (9347, "Name the new bandolier set:");
/// The colour of what the program refuses.
const REFUSED_COLOUR: u32 = 10;
/// The longest name the window's Add takes.
const LONGEST: usize = 30;

const ROW_HEIGHT: f32 = 16.0;
/// What tints the skin's art of a picture's button, under the item's own
/// colours (0x4db1a2, 0x5bb2b0).
const CARRIED: Color = Color::srgb(0.0, 1.0, 0.0);
const MISSING: Color = Color::srgb(1.0, 0.0, 0.0);
const EMPTY_PLACE: Color = Color::WHITE;

/// A `/bandolier` with the words after it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Wanted(String);
ask!(Wanted, Waits, SessionEnds, TheirWorld);

/// `/bandolier`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let words = line.words("bandolier")?.to_owned();
    Some(line.ask(Wanted(words)))
}

/// The next word as the program's word reader takes it: a run in ' or "
/// whole, else up to a space; and what follows it.
fn next_word(words: &str) -> (&str, &str) {
    let words = words.trim_start();
    if let Some(quote) = words.chars().next().filter(|c| matches!(c, '\'' | '"')) {
        let rest = &words[1..];
        return rest.split_once(quote).unwrap_or((rest, ""));
    }
    words.split_once(char::is_whitespace).unwrap_or((words, ""))
}

/// The set a player means: the first of this name, letter case aside, or the
/// one of this number.
fn meant(bandolier: &Bandolier, word: &str) -> Option<u8> {
    bandolier
        .named()
        .find(|(_, set)| set.name.eq_ignore_ascii_case(word))
        .map(|(place, _)| place)
        .or_else(|| {
            word.parse()
                .ok()
                .filter(|place| bandolier.set(*place).is_some())
        })
}

/// Where a set of this name is saved: over the one of exactly the same name,
/// or else here.
fn saved_at(bandolier: &Bandolier, name: &str, otherwise: Option<u8>) -> Option<u8> {
    bandolier
        .named()
        .find(|(_, set)| set.name == name)
        .map(|(place, _)| place)
        .or(otherwise)
}

/// What a `/bandolier` comes to: a command, or the line that refuses it.
fn asked(
    words: &str,
    bandolier: &Bandolier,
    messages: Option<&Messages>,
) -> Result<BandolierCommand, Said> {
    let (what, rest) = next_word(words);
    let (name, _) = next_word(rest);
    let is = |word| what.eq_ignore_ascii_case(&text(word, messages));
    let usage = || said(USAGE, messages).typed(USAGE_COLOUR);
    if name.is_empty() {
        return Err(usage());
    }
    let find = || {
        meant(bandolier, name)
            .ok_or_else(|| Said::own(format!("You have no bandolier set named {name}.")))
    };
    if is(ADD) {
        let set = saved_at(bandolier, name, bandolier.vacant())
            .ok_or_else(|| said(FULL, messages).typed(REFUSED_COLOUR))?;
        let name = name.to_owned();
        Ok(BandolierCommand::Save { set, name })
    } else if is(DELETE) {
        find().map(|set| BandolierCommand::Clear { set })
    } else if is(ACTIVATE) {
        find().map(|set| BandolierCommand::Swap { set })
    } else {
        Err(usage())
    }
}

fn text((id, own): (u32, &str), messages: Option<&Messages>) -> String {
    messages.map_or_else(|| own.to_owned(), |messages| messages.text(id, own))
}

fn said((id, own): (u32, &str), messages: Option<&Messages>) -> Said {
    messages.map_or_else(|| Said::own(own), |messages| messages.said_text(id, own))
}

/// Why the session refused, in the program's line where it has one.
pub(crate) fn refusal(reason: &str, string_id: Option<u32>, messages: Option<&Messages>) -> Said {
    string_id.map_or_else(
        || Said::own(reason),
        |id| said((id, reason), messages).typed(REFUSED_COLOUR),
    )
}

/// Sends one command. A refusal is said in the chat.
fn send(world: &ClientWorld, outbox: &Outbox, command: BandolierCommand) {
    let request = command.name();
    if outbox
        .post(world, |stamp| ClientCommand::Bandolier(stamp.on(command)))
        .is_ok()
    {
        info!(request, "Bandolier request sent");
    }
}

/// The sets, or why there are none to use.
fn sets(world: &ClientWorld) -> Result<&Bandolier, &'static str> {
    if !world.in_world() {
        return Err("Use your bandolier once in the world.");
    }
    if !world.can(Capability::Bandoliers) {
        return Err("This server has no bandolier.");
    }
    match world.bandolier() {
        Bandolier::Untold => Err("The server has not told your bandolier sets yet."),
        Bandolier::Unknown => {
            Err("Your bandolier could not be read; it is read again when you zone.")
        }
        told @ Bandolier::Told(_) => Ok(told),
    }
}

/// Answers each `/bandolier`.
fn command(
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    (online, messages): (Res<OnlineState>, Option<Res<Messages>>),
    outbox: ResMut<Outbox>,
) {
    let world = online.world();
    let messages = messages.as_deref();
    for Wanted(words) in asks.take_all() {
        match sets(world)
            .map_err(Said::own)
            .and_then(|sets| asked(&words, sets, messages))
        {
            Ok(command) => send(world, &outbox, command),
            Err(line) if line.message_type == Some(USAGE_COLOUR) => {
                chat.history.push(system_line(line));
            }
            Err(line) => chat.refuse(line),
        }
    }
}

/// The row of the window's list that is highlighted.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Highlighted(u8);

/// A button of the window.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(Stands(control_stands))]
pub(crate) enum Control {
    Add,
    Delete,
    Use,
    HotButton,
    AutoSwap,
}

/// Auto Swap's box is checked while it is on.
fn control_stands(world: &World, button: Entity) -> Standing {
    Standing::on(
        world.get::<Control>(button) == Some(&Control::AutoSwap)
            && world
                .get_resource::<OptionsState>()
                .is_some_and(|options| options.on(Toggle::BandolierAutoSwap)),
    )
}

/// A row of the window's list, by its set.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Row(u8);

/// The line a hotbutton runs to swap to a set: its name, in quotes that the
/// command reads back whole, or its number where no quotes can hold it.
fn hot_button_line(place: u8, name: &str, messages: Option<&Messages>) -> String {
    let plain = !name.contains([' ', '\'', '"']);
    let word = if plain {
        name.to_owned()
    } else if let Some(quote) = ['"', '\''].into_iter().find(|quote| !name.contains(*quote)) {
        format!("{quote}{name}{quote}")
    } else {
        place.to_string()
    };
    let command = text(COMMAND, messages);
    let activate = text(ACTIVATE, messages);
    format!("{command} {activate} {word}")
}

/// Does what the window's rows and buttons say, and saves under the name
/// that was asked for.
fn buttons(
    (rows, controls): (Clicks<Row>, Clicks<Control>),
    (online, messages): (Res<OnlineState>, Option<Res<Messages>>),
    outbox: ResMut<Outbox>,
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    (mut highlighted, mut entry): (ResMut<Highlighted>, ResMut<TextEntry>),
    mut options: ResMut<OptionsState>,
) {
    let world = online.world();
    let messages = messages.as_deref();
    let bandolier = world.bandolier();
    for Row(place) in rows.iter() {
        highlighted.set_if_neq(Highlighted(*place));
        if options.on(Toggle::BandolierAutoSwap) && bandolier.set(*place).is_some() {
            send(world, &outbox, BandolierCommand::Swap { set: *place });
        }
    }
    let place = highlighted.0;
    if let Some(name) = entry.take_answer(WINDOW)
        && let Some(set) = saved_at(bandolier, &name, Some(place))
    {
        send(world, &outbox, BandolierCommand::Save { set, name });
    }
    for control in controls.iter() {
        if *control == Control::AutoSwap {
            let on = !options.on(Toggle::BandolierAutoSwap);
            options.options.set(Toggle::BandolierAutoSwap, on);
            continue;
        }
        let known = match sets(world) {
            Ok(known) => known,
            Err(reason) => {
                chat.refuse(reason);
                continue;
            }
        };
        if *control == Control::Add {
            entry.ask(WINDOW, text(PROMPT, messages), LONGEST);
            continue;
        }
        let Some(set) = known.set(place) else {
            chat.refuse("That bandolier set is empty.");
            continue;
        };
        match control {
            Control::Delete => send(world, &outbox, BandolierCommand::Clear { set: place }),
            Control::Use => send(world, &outbox, BandolierCommand::Swap { set: place }),
            Control::HotButton => {
                let line = hot_button_line(place, &set.name, messages);
                crate::socials::ask_button(&mut asks, &set.name, &line);
            }
            Control::Add | Control::AutoSwap => {}
        }
    }
}

/// Closes the window in a world without a bandolier, as after a login to
/// another server, and highlights the first row again for the next one.
pub(crate) fn window(
    online: Res<OnlineState>,
    mut shown: ResMut<Shown>,
    mut highlighted: ResMut<Highlighted>,
) {
    let world = online.world();
    if world.in_world() && !world.can(Capability::Bandoliers) {
        if shown.is_open(WINDOW) {
            shown.close(WINDOW);
        }
        highlighted.set_if_neq(Highlighted(0));
    }
}

/// The window's list of sets.
#[derive(Component, Clone, Debug)]
pub(crate) struct Rows {
    /// Each column's width, from the left.
    columns: Vec<f32>,
    /// What each row says and the row highlighted, as last drawn.
    drawn: Option<([String; SETS], u8)>,
}

/// Draws the four rows whenever a name or the highlight changes.
fn fill(
    mut commands: Commands,
    online: Res<OnlineState>,
    highlighted: Res<Highlighted>,
    messages: Option<Res<Messages>>,
    mut lists: Query<(Entity, &mut Rows)>,
) {
    if lists.is_empty() {
        return;
    }
    let bandolier = online.world().bandolier();
    let mut places = 0_u8..;
    let names: [String; SETS] = std::array::from_fn(|_| {
        places
            .next()
            .and_then(|place| bandolier.set(place))
            .map_or_else(|| text(EMPTY, messages.as_deref()), |set| set.name.clone())
    });
    let wanted = (names, highlighted.0);
    for (entity, mut list) in &mut lists {
        if list.drawn.as_ref() == Some(&wanted) {
            continue;
        }
        commands.entity(entity).despawn_children();
        for (place, name) in (0_u8..).zip(&wanted.0) {
            let row = commands
                .spawn((
                    Button,
                    Row(place),
                    SkinId {
                        window: WINDOW,
                        id: format!("WeaponSet_{}", place + 1),
                    },
                    Node {
                        height: px(ROW_HEIGHT),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(if place == wanted.1 {
                        theme::BUTTON
                    } else {
                        Color::NONE
                    }),
                    ChildOf(entity),
                ))
                .id();
            crate::list_cells::text(
                &mut commands,
                row,
                [name.clone()],
                list.columns.iter().copied(),
            );
        }
        list.drawn = Some(wanted.clone());
    }
}

/// The picture of one item of the highlighted set, by its place in the set.
#[derive(Component, Clone, Debug)]
pub(crate) struct Picture {
    place: usize,
    /// The item as last drawn, and whether the player carried it.
    drawn: Option<(BeltItem, bool)>,
}

/// Whether the player wears this item or has it in their packs, on the
/// cursor or in a bag.
fn carries(world: &ClientWorld, item: &BeltItem) -> bool {
    world.inventory().items().values().any(|held| {
        held.details.id == item.item_id
            && (held.slot.is_equipment()
                || held.slot.is_carried()
                || held.slot == eq_client_core::inventory::InventorySlot::CURSOR
                || held.slot.is_in_cursor_bag())
    })
}

/// Draws the highlighted set's items, each named by its button's tooltip.
fn pictures(
    mut commands: Commands,
    online: Res<OnlineState>,
    highlighted: Res<Highlighted>,
    mut art: crate::sheets::Art,
    mut pictures: Query<(&mut Picture, &mut ImageNode, &mut Node, &ChildOf)>,
    mut places: Query<&mut ImageNode, (With<Held>, Without<Picture>)>,
) {
    let world = online.world();
    let set = world.bandolier().set(highlighted.0);
    for (mut picture, mut image, mut node, button) in &mut pictures {
        let wanted = set
            .and_then(|set| set.items.get(picture.place)?.as_ref())
            .map(|item| (item.clone(), carries(world, item)));
        if picture.drawn == wanted {
            continue;
        }
        let button = button.parent();
        let tint = if let Some((item, carried)) = &wanted {
            *image = art.item(item.icon).unwrap_or_default();
            node.display = Display::Flex;
            commands.entity(button).insert(Tooltip(item.name.clone()));
            if *carried { CARRIED } else { MISSING }
        } else {
            node.display = Display::None;
            commands.entity(button).remove::<Tooltip>();
            EMPTY_PLACE
        };
        if let Ok(mut art) = places.get_mut(button) {
            art.color = tint;
        }
        picture.drawn = wanted;
    }
}

/// How the window binds its skin's list and buttons.
pub(crate) struct Skin;

/// A picture's button, by its place in the set.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct Held(usize);

impl crate::skinned::SkinWindow for Skin {
    fn list(&self, id: &str, _owner: WindowId) -> Option<Listed> {
        (id == "WeaponSetList").then(|| {
            Listed::carries(|columns| Rows {
                columns,
                drawn: None,
            })
        })
    }

    fn button(&self, id: &str, _owner: WindowId) -> Option<Bound> {
        let needs = |capability| Needs::Capability(capability);
        let bound = match id {
            "AddButton" => Bound::carries(Control::Add).and(needs(Capability::Bandoliers)),
            "DeleteButton" => Bound::carries(Control::Delete).and(needs(Capability::Bandoliers)),
            "UseButton" => Bound::carries(Control::Use).and(needs(Capability::BandolierSwap)),
            "MkHotButton" => Bound::carries(Control::HotButton),
            "AutoSwapButton" => {
                Bound::carries(Control::AutoSwap).and(needs(Capability::BandolierSwap))
            }
            _ => {
                let place = id.strip_prefix("DisplayButton")?.parse().ok()?;
                if place >= SET_ITEMS {
                    return None;
                }
                Bound::carries(Held(place)).inside(move |button, _, _| {
                    button.spawn((
                        Picture { place, drawn: None },
                        ImageNode::default(),
                        Node {
                            position_type: PositionType::Absolute,
                            width: percent(100),
                            height: percent(100),
                            display: Display::None,
                            ..default()
                        },
                        bevy::ui::FocusPolicy::Pass,
                    ));
                })
            }
        };
        Some(bound)
    }
}

/// The window's state, without its systems.
pub(crate) fn state(app: &mut App) {
    app.init_resource::<Highlighted>();
}

/// Registers `/bandolier` and the window.
pub(crate) struct BandolierPlugin;

impl Plugin for BandolierPlugin {
    fn build(&self, app: &mut App) {
        state(app);
        // Each runs once its slot's own systems have, so in a fixed order
        // against every one of them.
        app.add_systems(
            Update,
            (
                command
                    .in_set(Stage::Input)
                    .after(Slot::Answers)
                    .before(crate::combat::input),
                buttons
                    .in_set(Stage::Input)
                    .after(Slot::Buttons)
                    .before(crate::abilities::picker::right_click)
                    .before(crate::chat::slash_buttons::press),
                window
                    .in_set(Stage::Present)
                    .after(Slot::Opening)
                    .before(crate::resources::update),
                fill.in_set(Slot::Fill),
                pictures
                    .in_set(Stage::Present)
                    .after(Slot::Fill)
                    .before(crate::item_slots::contents),
            ),
        );
    }
}

#[cfg(test)]
mod tests;

//! The hotbar's bindings, kept per character; activating a binding uses the
//! normal command validators.
use crate::profile_files::CharacterProfile;
use crate::theme::{self, Size};
use bevy::prelude::*;
use eq_client_core::{
    hotbar::{Hotbar, Pages},
    qol::Fix,
    world::ClientWorld,
};
use std::time::Instant;
pub(crate) mod carry;
mod initial;
mod item_art;
#[cfg(test)]
mod item_tests;
pub(crate) mod page;
pub(crate) mod scripts;
pub(crate) use carry::{Pickable, Source};

pub(crate) use eq_client_core::hotbar::Binding as Action;
pub(crate) use item_art::update as item_artwork;

#[derive(Resource)]
pub(crate) struct Bindings(pub(crate) [Option<Action>; 10], page::State, scripts::Files);

impl Default for Bindings {
    fn default() -> Self {
        Self(
            Hotbar::default().0,
            page::State::default(),
            scripts::Files::default(),
        )
    }
}

pub(crate) use crate::profile_files::Store;

/// One file owner shared by the load before input and save after input.
#[derive(Resource, Default)]
pub(crate) struct Files(Store);

impl AsMut<crate::profile_files::Store> for Files {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.0
    }
}

/// Apply profile changes before page and action routing. The later persistence
/// system shares the same file owner and saves this frame's binding edits.
pub(crate) fn prepare(
    settings: Res<crate::ViewerSettings>,
    profile: Res<crate::profile_files::Profile>,
    bindings: ResMut<Bindings>,
    files: ResMut<Files>,
    real: crate::real_clock::RealClock,
    socials: Option<Res<crate::socials::State>>,
    online: Res<crate::online::OnlineState>,
) {
    persist(settings, profile, bindings, files, real, socials, online);
}

/// Loads the hotbar of whoever is playing, and saves a change to their own
/// file. A character with no file of their own starts from the official
/// client's hotbuttons, read from their ini in the installation, or from
/// the defaults; before a character enters, the defaults stand.
pub(crate) fn persist(
    settings: Res<crate::ViewerSettings>,
    profile: Res<crate::profile_files::Profile>,
    mut bindings: ResMut<Bindings>,
    mut files: ResMut<Files>,
    real: crate::real_clock::RealClock,
    socials: Option<Res<crate::socials::State>>,
    online: Res<crate::online::OnlineState>,
) {
    let store = &mut files.0;
    store.retry(real.now());
    if store.loaded && store.profile == profile.key() {
        if bindings.is_changed() {
            save(store, &bindings, real.now());
        }
        return;
    }
    if store.loaded {
        save(store, &bindings, real.now());
    } else {
        store.open(settings.0.settings_directory.as_ref());
    }
    store.loaded = false;
    store.profile = profile.key();
    let Some(CharacterProfile { world, character }) = store.profile.clone() else {
        bindings.load(&Pages::default());
        store.loaded_text(String::new());
        store.loaded = true;
        return;
    };
    let profile = CharacterProfile { world, character };
    let saved = match store.read_result(&crate::profile_files::exact_name("hotbar", &profile)) {
        Ok(Some(text)) => Some(text),
        Ok(None) => match store.read_result(&legacy_file_name(&profile)) {
            Ok(text) => text.map(|text| legacy_pages(&text).text()),
            Err(error) => {
                warn!("Could not read the character's legacy hotbar: {error}");
                bindings.load(&initial::EMPTY);
                return;
            }
        },
        Err(error) => {
            warn!("Could not read the character's hotbar: {error}");
            bindings.load(&initial::EMPTY);
            return;
        }
    };
    let hotbar = saved.as_ref().map_or_else(
        || initial::load(&settings.0, online.world(), &profile, socials.as_deref()),
        |text| Some(Pages::read(text, Pages::default())),
    );
    let Some(hotbar) = hotbar else {
        bindings.load(&initial::EMPTY);
        return;
    };
    bindings.load(&hotbar);
    bindings.2 = scripts::Files::read(saved.as_deref().unwrap_or_default());
    store.loaded_text(bindings.text());
    store.loaded = true;
}

/// Writes the hotbar to the profile's file when it changed since last time.
fn save(store: &mut Store, bindings: &Bindings, now: Instant) {
    let Some(profile) = &store.profile else {
        return;
    };
    let name = crate::profile_files::exact_name("hotbar", profile);
    store.save(name, bindings.text(), now);
}

fn legacy_file_name(profile: &CharacterProfile) -> String {
    crate::profile_files::name("hotbar", "hotbar.txt", Some(profile))
}

/// Preserve older bindings; legacy files cannot prove social/script ownership.
fn legacy_pages(text: &str) -> Pages {
    let mut pages = Pages::read(text, Pages::default());
    for page in &mut pages.0 {
        for slot in &mut page.0 {
            if matches!(slot, Some(Action::Social(_) | Action::Script(_))) {
                *slot = None;
            }
        }
    }
    pages
}

impl Bindings {
    /// Resolves the current gem binding without retaining a previously memorized spell.
    pub(crate) fn gem(&self, slot: usize) -> Option<usize> {
        match self.0.get(slot).copied().flatten()? {
            Action::Gem(gem) => Some(usize::from(gem)),
            Action::Find
            | Action::Sit
            | Action::Stand
            | Action::Item { .. }
            | Action::Ability(_)
            | Action::KnightAbility(_)
            | Action::Discipline(_)
            | Action::Attack
            | Action::RangedAttack
            | Action::Camp
            | Action::Invite
            | Action::Follow
            | Action::AcceptGroup
            | Action::Disband
            | Action::Social(_)
            | Action::Script(_) => None,
        }
    }
}

#[derive(Component)]
pub(crate) struct Slot(pub usize);
#[derive(Component)]
pub(crate) struct Caption(pub usize);
/// A slot's words, centred in its button, for what it holds with no
/// picture: Sit, Stand, Melee Attack, Camp, the group's kinds and the
/// abilities.
#[derive(Component)]
pub(crate) struct Words(pub usize);
/// The size a slot's words are drawn at now, and whether that size fits
/// yet ([`fit_words`]); the words stay hidden until it does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fit {
    size: Size,
    settled: bool,
}

impl Default for Fit {
    fn default() -> Self {
        Self {
            size: WORDS_LARGEST,
            settled: false,
        }
    }
}

/// The size a slot's words start from, before [`fit_words`] steps them down
/// to fit the button.
const WORDS_LARGEST: Size = Size::Heading;
#[derive(Component)]
pub(crate) struct Hint;

/// Builds ten bound action buttons in the requested five-by-two layout.
pub(super) fn spawn(commands: &mut Commands, root: Entity) {
    let frame = super::panel(commands, root, 244.0);
    crate::windows::titled(commands, frame, crate::windows::WindowId::Actions);
    for (row_index, keys) in [["1", "2", "3", "4", "5"], ["6", "7", "8", "9", "0"]]
        .into_iter()
        .enumerate()
    {
        let row = super::row(commands, frame, 4.0);
        for (column, key) in keys.into_iter().enumerate() {
            let index = row_index * 5 + column;
            let button = super::slot(commands, row, key, 40.0, true);
            commands
                .entity(button)
                .insert((
                    Button,
                    Slot(index),
                    Pickable(Source::Slot(index)),
                    crate::outbox::Needs::Nothing,
                ))
                .with_children(|button| contents(button, index, None));
        }
    }
    page::spawn(commands, frame);
    let hint = super::label(commands, frame, "", Size::Caption, theme::INK);
    commands.entity(hint).insert((
        Hint,
        Node {
            height: px(52),
            overflow: Overflow::clip(),
            ..default()
        },
    ));
}

/// What a slot's button shows of what it holds: the spell's icon or the
/// item's picture, a caption in the corner, or the words of a kind with no
/// picture centred in the button. In the skin's Hot Button window a picture
/// goes where the skin puts the button's own (`place`: its left, top and
/// size); in the client's own window, 30 pixels just inside the button.
pub(crate) fn contents(
    button: &mut ChildSpawnerCommands,
    index: usize,
    place: Option<(f32, f32, f32)>,
) {
    let spell = crate::spell_icons::Source::Action(index);
    if let Some((left, top, size)) = place {
        button.spawn(crate::spell_icons::artwork_at(spell, (left, top), size));
        button.spawn(item_art::artwork(index, (left, top, size)));
    } else {
        button.spawn(crate::spell_icons::artwork(spell, 30.0));
        button.spawn(item_art::artwork(index, (4.0, 4.0, 30.0)));
    }
    button.spawn((
        Caption(index),
        theme::text("", Size::Caption, theme::INK),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(1),
            right: px(2),
            ..default()
        },
        bevy::ui::FocusPolicy::Pass,
    ));
    button
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            bevy::ui::FocusPolicy::Pass,
        ))
        .with_child((
            Words(index),
            Fit::default(),
            Visibility::Hidden,
            theme::text("", WORDS_LARGEST, theme::INK),
            TextLayout::new(Justify::Center, LineBreak::WordBoundary),
            bevy::ui::FocusPolicy::Pass,
        ));
}

/// The first of the ten slots whose action the keys freshly pressed.
fn slot_pressed(keys: &crate::keys::Keys, act: fn(u8) -> crate::keys::Act) -> Option<usize> {
    (0..10u8)
        .find(|slot| keys.pressed(act(*slot)))
        .map(usize::from)
}

/// Resolves a slot's key or a click on its button into a typed action.
pub(crate) fn requested(
    world: &eq_client_core::world::ClientWorld,
    keys: &crate::keys::Keys,
    bindings: &Bindings,
    clicks: &crate::clicks::Clicks<Slot>,
) -> Option<Action> {
    let (slot, _) = action_slot(world, keys, clicks)?;
    bindings.0.get(slot).copied().flatten()
}

/// Returns a fresh hotbar press. Only the independent ability-reply guard
/// holds the bar; active and pending casts are checked by each command's row.
pub(crate) fn action_slot(
    world: &eq_client_core::world::ClientWorld,
    keys: &crate::keys::Keys,
    clicks: &crate::clicks::Clicks<Slot>,
) -> Option<(usize, Option<crate::keys::Act>)> {
    if world.ability_reply_pending() {
        return None;
    }
    requested_slot(keys, clicks)
}

/// The requested slot and its keyboard action, if it came from a key.
pub(crate) fn requested_slot(
    keys: &crate::keys::Keys,
    clicks: &crate::clicks::Clicks<Slot>,
) -> Option<(usize, Option<crate::keys::Act>)> {
    clicks.iter().next().map(|slot| (slot.0, None)).or_else(|| {
        let slot = slot_pressed(keys, crate::keys::Act::Slot)?;
        let key = crate::keys::Act::Slot(u8::try_from(slot).ok()?);
        Some((slot, Some(key)))
    })
}

/// The slash command a binding runs, as its Actions window button runs it:
/// the one table for both. None for a kind that sends its own request (a
/// gem's spell, an item, an ability, melee attack).
pub(crate) const fn command(action: Action) -> Option<&'static str> {
    match action {
        Action::Sit => Some("/sit"),
        Action::Stand => Some("/stand"),
        Action::RangedAttack => Some("/ranged"),
        Action::KnightAbility(eq_client_core::knights::KnightAbility::HarmTouch) => {
            Some("/harmtouch")
        }
        Action::KnightAbility(eq_client_core::knights::KnightAbility::LayOnHands) => {
            Some("/layonhands")
        }
        Action::Camp => Some("/camp"),
        Action::Invite => Some("/invite"),
        Action::Follow => Some("/follow"),
        Action::Disband => Some("/disband"),
        Action::Find
        | Action::Gem(_)
        | Action::Item { .. }
        | Action::Ability(_)
        | Action::Discipline(_)
        | Action::Attack
        | Action::AcceptGroup
        | Action::Social(_)
        | Action::Script(_) => None,
    }
}

/// Ctrl+number binds what the control under the pointer gives the action
/// bar, as a hold would pick it up ([`Source::binding`]); Ctrl+Shift+number
/// empties the slot.
pub(crate) fn update(
    keys: crate::keys::Keys,
    controls: Query<(&Interaction, &Pickable)>,
    (online, choices): (
        Res<crate::online::OnlineState>,
        Res<crate::abilities::Choices>,
    ),
    mut bindings: ResMut<Bindings>,
) {
    // This client's own bind and clear keys wait for the chat line to
    // close, though the line passes other chords on to the key map.
    if !keys.has_keyboard() {
        return;
    }
    if let Some(index) = slot_pressed(&keys, crate::keys::Act::ClearSlot) {
        bindings.0[index] = None;
    } else if let Some(index) = slot_pressed(&keys, crate::keys::Act::BindSlot)
        && let Some(binding) = controls
            .iter()
            .filter(|(interaction, _)| **interaction != Interaction::None)
            .find_map(|(_, pickable)| pickable.0.binding(online.world(), &bindings, &choices))
    {
        bindings.0[index] = Some(binding);
    }
}

/// A slot's button, as the client draws it or as the skin does: the
/// client's own shows readiness in its fill, the skin's in its disabled
/// look and what it holds in its tooltip.
type SlotButtons<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Interaction,
        &'static Slot,
        Option<&'static mut BackgroundColor>,
        (Has<crate::skinned::SkinButton>, Has<crate::skinned::Greyed>),
        Option<&'static mut crate::tooltip::Tooltip>,
    ),
>;

/// The hotbar's texts: a slot's corner caption or centred words, and the
/// window's detail line.
type Labels<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Text,
        Option<&'static Caption>,
        Option<&'static Words>,
        Option<&'static Hint>,
        Option<&'static page::Number>,
    ),
>;

/// Presents current bindings, spell identity and cooldowns independently of keyboard focus.
pub(crate) fn presentation(
    mut commands: Commands,
    (bindings, real): (Res<Bindings>, crate::real_clock::RealClock),
    (online, options): (
        Res<crate::online::OnlineState>,
        Res<crate::options::OptionsState>,
    ),
    (names, map): (Res<crate::spellbook::SpellNames>, Res<crate::keys::KeyMap>),
    socials: Option<Res<crate::socials::State>>,
    mut slots: SlotButtons,
    mut labels: Labels,
) {
    let now = real.now();
    let inventory = online.world().inventory();
    let qol = &options.options.qol;
    let hovered = slots
        .iter()
        .find(|(_, interaction, ..)| **interaction != Interaction::None)
        .map(|(_, _, slot, ..)| slot.0);
    for (entity, interaction, slot, color, (skinned, greyed), tooltip) in &mut slots {
        let gem = bindings.gem(slot.0).and_then(|gem| u8::try_from(gem).ok());
        let spell = gem.and_then(|gem| online.world().gem(usize::from(gem)));
        let missing_item = match bindings.0[slot.0] {
            Some(Action::Item { slot, id }) => bound_item(inventory, (slot, id), qol).is_none(),
            _ => false,
        };
        let missing_social = match bindings.0[slot.0] {
            Some(Action::Social(id)) => socials
                .as_deref()
                .and_then(|socials| socials.name(id))
                .is_none(),
            _ => false,
        };
        let empty = missing_item
            || missing_social
            || bindings.0[slot.0].is_none()
            || (bindings.gem(slot.0).is_some() && spell.is_none());
        let ability_waits = match bindings.0[slot.0] {
            Some(Action::Ability(ability)) => online.world().ability_wait(ability, now).is_some(),
            Some(Action::KnightAbility(_)) => online
                .world()
                .casting()
                .knight_wait(now)
                .is_some_and(|wait| !wait.is_zero()),
            Some(Action::Discipline(spell)) => {
                crate::disciplines::waits(online.world(), &names, spell, now)
            }
            _ => false,
        };
        let waiting = ability_waits
            || gem.zip(spell).is_some_and(|(gem, id)| {
                online.world().casting().pending.is_some()
                    || online.world().casting().cast.is_some()
                    || online.world().book_request_pending()
                    || !online
                        .world()
                        .casting()
                        .gem_wait(gem, id, names.linked_timer(id), now)
                        .is_some_and(|wait| wait.is_zero())
            });
        if skinned {
            let detail = (*interaction != Interaction::None).then(|| {
                let world = (online.world(), qol);
                hovered_detail(&bindings, Some(slot.0), world, (&names, &map), now)
            });
            present_skinned(&mut commands, entity, (waiting, greyed), tooltip, detail);
        } else if let Some(mut color) = color {
            color.0 = theme::readiness(*interaction != Interaction::None, empty, waiting);
        }
    }
    for (mut text, caption, words, hint, page) in &mut labels {
        // Written only when they change, so `fit_words` sees a change.
        let wanted = match (caption, words) {
            (Some(caption), _) => Some(faces(bindings.0[caption.0], online.world(), &names).0),
            (_, Some(words)) => {
                let action = bindings.0[words.0];
                if matches!(action, Some(Action::Script(_))) {
                    None // The runner's presentation owns this label, including idle.
                } else {
                    Some(if let Some(Action::Social(id)) = action {
                        socials
                            .as_deref()
                            .and_then(|socials| socials.name(id))
                            .unwrap_or("Social")
                            .to_owned()
                    } else {
                        faces(action, online.world(), &names).1
                    })
                }
            }
            _ => None,
        };
        if let Some(wanted) = wanted
            && text.0 != wanted
        {
            text.0 = wanted;
        }
        if hint.is_some() {
            text.0 = hovered_detail(
                &bindings,
                hovered,
                (online.world(), qol),
                (&names, &map),
                now,
            );
        }
        if page.is_some() {
            text.0 = (bindings.page() + 1).to_string();
        }
    }
}

/// A skinned slot's button: it lights itself under the pointer and shows a
/// running timer in its disabled look. The skin has no detail line, so the
/// hovered button's tooltip says what the client's own window says there,
/// in place of the skin's fixed words, written only when it changes.
fn present_skinned(
    commands: &mut Commands,
    entity: Entity,
    (waiting, greyed): (bool, bool),
    tooltip: Option<Mut<crate::tooltip::Tooltip>>,
    detail: Option<String>,
) {
    if waiting && !greyed {
        commands.entity(entity).insert(crate::skinned::Greyed);
    } else if !waiting && greyed {
        commands.entity(entity).remove::<crate::skinned::Greyed>();
    }
    match (tooltip, detail) {
        (Some(mut tooltip), Some(detail)) if tooltip.0 != detail => tooltip.0 = detail,
        (None, Some(detail)) => {
            commands
                .entity(entity)
                .insert(crate::tooltip::Tooltip(detail));
        }
        _ => {}
    }
}

/// Where a slot's button puts its words: in the corner, over a gem's spell
/// icon or an item's picture, or as the small mark of an empty slot or gem;
/// or centred in the button for a kind with no picture. Centred and sized
/// to fit, as Adam chose (10-20); what the official client draws on such a
/// hotbutton is not checked.
fn faces(
    action: Option<Action>,
    world: &ClientWorld,
    names: &crate::spellbook::SpellNames,
) -> (String, String) {
    let words = caption_text(action, world, names);
    match action {
        Some(Action::Gem(_) | Action::Item { .. }) | None => (words, String::new()),
        Some(
            Action::Find
            | Action::Sit
            | Action::Stand
            | Action::Ability(_)
            | Action::KnightAbility(_)
            | Action::Discipline(_)
            | Action::Attack
            | Action::RangedAttack
            | Action::Camp
            | Action::Invite
            | Action::Follow
            | Action::AcceptGroup
            | Action::Disband
            | Action::Social(_)
            | Action::Script(_),
        ) => (String::new(), words),
    }
}

/// A slot's centred words, with the size they are drawn at, what Bevy
/// measured of them, and the node they are centred in.
type SlotWords<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, Text>,
        &'static mut Fit,
        &'static mut TextFont,
        &'static mut Visibility,
        &'static bevy::text::TextLayoutInfo,
        &'static ChildOf,
    ),
    With<Words>,
>;

/// Draws each slot's words as large as fits its button, measured while
/// hidden and shown once at their final size: from [`WORDS_LARGEST`] down the
/// type scale, a step a frame while Bevy's measured text is wider or taller
/// than the button, and hidden again from the largest when the words change.
/// A button not laid out yet (a hidden window) waits until it is.
pub(crate) fn fit_words(mut words: SlotWords, areas: Query<&ComputedNode>) {
    for (text, mut fit, mut font, mut visibility, measured, parent) in &mut words {
        if text.is_changed() {
            fit.set_if_neq(Fit::default());
        } else if !fit.settled {
            let Ok(area) = areas.get(parent.parent()) else {
                continue;
            };
            let room = area.size * area.inverse_scale_factor();
            if room.x <= 0.0 || room.y <= 0.0 {
                continue;
            }
            let over = measured.size.x > room.x + 0.5 || measured.size.y > room.y + 0.5;
            match fit.size.smaller() {
                Some(smaller) if over => fit.size = smaller,
                _ => fit.settled = true,
            }
        }
        if font.font_size != theme::font(fit.size).font_size {
            *font = theme::font(fit.size);
        }
        visibility.set_if_neq(if fit.settled {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The words a slot's button shows for what it holds, which a hotkey with
/// no picture shows on the cursor too.
pub(crate) fn caption_text(
    action: Option<Action>,
    world: &ClientWorld,
    names: &crate::spellbook::SpellNames,
) -> String {
    match action {
        Some(Action::Gem(gem)) if world.gem(usize::from(gem)).is_some() => {
            format!("G{}", gem + 1)
        }
        Some(Action::Find) => "Find".into(),
        Some(Action::Sit) => "Sit".into(),
        Some(Action::Stand) => "Stand".into(),
        Some(Action::Item { .. }) => "Item".into(),
        Some(Action::Ability(ability)) => ability.name().into(),
        Some(Action::KnightAbility(ability)) => ability.name().into(),
        Some(Action::Discipline(spell)) => crate::disciplines::name(names, spell),
        Some(Action::Attack) => "Attack".into(),
        Some(Action::RangedAttack) => "Ranged".into(),
        Some(Action::Camp) => "Camp".into(),
        Some(Action::Invite) => "Invite".into(),
        Some(Action::Follow | Action::AcceptGroup) => "Follow".into(),
        Some(Action::Disband) => "Disband".into(),
        Some(Action::Social(_)) => "Social".into(),
        Some(Action::Script(_)) => "Script".into(),
        Some(Action::Gem(_)) | None => "-".into(),
    }
}

/// What the hovered slot holds, for the window's detail line.
fn hovered_detail(
    bindings: &Bindings,
    hovered: Option<usize>,
    (world, qol): (&ClientWorld, &eq_client_core::qol::Settings),
    (names, map): (&crate::spellbook::SpellNames, &crate::keys::KeyMap),
    now: std::time::Instant,
) -> String {
    let inventory = world.inventory();
    match hovered.and_then(|index| bindings.0[index]) {
        Some(Action::Gem(gem)) => match world.gem(usize::from(gem)) {
            Some(spell) => {
                let status = if world.casting().pending.is_some() {
                    "Awaiting cast acknowledgement".into()
                } else if world.casting().cast.is_some() {
                    "Casting".into()
                } else {
                    let remaining =
                        world
                            .casting()
                            .gem_wait(gem, spell, names.linked_timer(spell), now);
                    match remaining {
                        Some(wait) if wait.is_zero() => "Uses current target".into(),
                        Some(wait) => format!("Available in {:.1}s", wait.as_secs_f32()),
                        None => "Awaiting spell timing data".into(),
                    }
                };
                format!("{}\n{}\n{status}", names.label(spell), names.details(spell))
            }
            None => super::empty_gem(gem, map),
        },
        Some(Action::Find) => "Find\nUnavailable".into(),
        Some(Action::Sit) => "Sit down".into(),
        Some(Action::Stand) => "Stand up".into(),
        Some(Action::Attack) => "Melee attack\nTurns auto attack on or off".into(),
        Some(Action::RangedAttack) => {
            "Ranged attack\nFires or throws once at the current target".into()
        }
        Some(Action::Camp) => "Camp\nSits down and leaves the world".into(),
        Some(Action::Invite) => "Invite\nInvites the target into your group".into(),
        Some(Action::Follow) => "Follow\nFollows your target, a member of your group".into(),
        Some(Action::AcceptGroup) => "Follow\nAccepts a waiting group invitation".into(),
        Some(Action::Disband) => "Disband\nLeaves your group, or declines an invitation".into(),
        Some(Action::KnightAbility(ability)) => match world.casting().knight_wait(now) {
            Some(wait) if !wait.is_zero() => {
                // The server's own long reuse, for display only: the press
                // still goes once the program's local wait is over, and the
                // server decides (R49-29 b). This label is this client's.
                let estimated = match world.casting().knight_reuse_source() {
                    Some(eq_client_core::knights::ReuseSource::LocalEstimate) => " (estimated)",
                    Some(eq_client_core::knights::ReuseSource::Profile) | None => "",
                };
                format!(
                    "{}\nServer reuse {:.0}s{estimated}",
                    ability.name(),
                    wait.as_secs_f32().ceil()
                )
            }
            Some(_) => format!("{}\nUses the selected target", ability.name()),
            None => format!("{}\nRecovery unknown", ability.name()),
        },
        Some(Action::Discipline(spell)) => crate::disciplines::detail(world, names, spell, now),
        Some(Action::Social(_)) => "Social\nRuns the saved command lines".into(),
        Some(Action::Script(id)) => bindings.script_detail(id),
        Some(Action::Ability(ability)) => match world.ability_wait(ability, now) {
            Some(wait) => format!(
                "{}\nAvailable in {:.0}s",
                ability.name(),
                wait.as_secs_f32().ceil()
            ),
            None => format!("{}\nReady", ability.name()),
        },
        Some(Action::Item { slot, id }) => bound_item(inventory, (slot, id), qol).map_or_else(
            || {
                format!(
                    "Bound item unavailable\n{}; rebind after moving it",
                    slot.label()
                )
            },
            |item| {
                format!(
                    "{}\n{}; uses the current target or yourself",
                    item.details.name,
                    slot.label()
                )
            },
        ),
        None if hovered.is_some() => "Unassigned".into(),
        None => String::new(),
    }
}

/// The item a slot binding uses: what its place holds, if that has a click
/// effect, and never a different item later put in that place
/// ([`Fix::HotbarItemGuard`]).
fn bound_item<'a>(
    inventory: &'a eq_client_core::inventory::Inventory,
    (slot, id): (eq_client_core::inventory::InventorySlot, u32),
    qol: &eq_client_core::qol::Settings,
) -> Option<&'a eq_client_core::inventory::InventoryItem> {
    let guards = qol.on(Fix::HotbarItemGuard);
    inventory
        .items()
        .get(&slot)
        .filter(|item| (!guards || item.details.id == id) && item.activation.effect.is_some())
}

/// What a slot needs of the session for what it holds, as the command it
/// sends needs it (`ClientCommand::capability`): sitting and standing are
/// moves, an ability is one the server type lists, a gem's spell or an
/// item's click effect is a cast, melee attack is combat, camping is
/// camping, and inviting, following and disbanding are grouping. An empty
/// slot needs nothing.
pub(crate) fn need(action: Option<Action>) -> crate::outbox::Needs {
    use crate::outbox::Needs;
    use eq_client_core::Capability;
    match action {
        None | Some(Action::Social(_) | Action::Script(_)) => Needs::Nothing,
        Some(Action::Find) => Needs::Missing,
        Some(Action::Sit | Action::Stand) => Needs::Capability(Capability::Posture),
        Some(Action::Ability(ability)) => Needs::Ability(ability),
        Some(Action::KnightAbility(ability)) => Needs::KnightAbility(ability),
        Some(Action::Discipline(spell)) => Needs::Discipline(spell),
        Some(Action::Gem(_) | Action::Item { .. }) => Needs::Capability(Capability::Casting),
        Some(Action::Attack) => Needs::Capability(Capability::Combat),
        Some(Action::RangedAttack) => Needs::Capability(Capability::RangedCombat),
        Some(Action::Camp) => Needs::Capability(Capability::Camping),
        Some(Action::Invite | Action::Follow | Action::AcceptGroup | Action::Disband) => {
            Needs::Capability(Capability::Grouping)
        }
    }
}

/// Keeps what each slot needs of the session in step with its binding, in
/// the client's own bar and in the skin's alike ([`need`]).
pub(crate) fn needs(bindings: Res<Bindings>, mut slots: Query<(&Slot, &mut crate::outbox::Needs)>) {
    for (slot, mut needs) in &mut slots {
        let wanted = need(bindings.0[slot.0]);
        if *needs != wanted {
            *needs = wanted;
        }
    }
}

/// Item shortcuts share inventory validation, request IDs, cursor rules and worker feedback.
#[allow(clippy::too_many_arguments)]
pub(crate) fn item_actions(
    keys: crate::keys::Keys,
    bindings: Res<Bindings>,
    clicks: crate::clicks::Clicks<Slot>,
    (online, options): (
        Res<crate::online::OnlineState>,
        Res<crate::options::OptionsState>,
    ),
    sender: ResMut<crate::outbox::Outbox>,
    mut chat: ResMut<crate::chat::ChatState>,
    mut inventory: ResMut<crate::inventory::InventoryState>,
    (spells, settings): (
        Res<crate::spellbook::SpellNames>,
        Res<crate::ViewerSettings>,
    ),
) {
    if !keys.has_keyboard() {
        return;
    }
    let Some(Action::Item { slot, id }) = requested(online.world(), &keys, &bindings, &clicks)
    else {
        return;
    };
    // The inventory says its own refusals.
    if bound_item(online.world().inventory(), (slot, id), &options.options.qol).is_none() {
        chat.refuse("Bound item unavailable; rebind after moving it");
    } else {
        inventory.activate_shortcut(
            slot,
            (&online, &spells),
            &sender,
            online.world().target().selected,
            online.world().casting().holds_actions(),
            || {
                crate::invisibility::drop_before_cast(
                    online.world(),
                    &sender,
                    &spells,
                    settings.0.installed_client,
                )
            },
        );
    }
}

#[cfg(test)]
mod tests;

/// How the Hot Button window binds its skin's buttons: `HB_Button1` to
/// `HB_Button10` hold the action bar's slots and show what is bound, or
/// the empty face; the arrows turn its pages.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn label(
        &self,
        name: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        (name == "HB_CurrentPageLabel")
            .then(|| crate::skinned::Labelled::carries(page::Number).first())
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::{Bound, SkinButton};
        let nothing = crate::outbox::Needs::Nothing;
        let turns = |forward: bool| {
            Bound::makes(("HotbarPage", forward), move || page::Button(forward)).and(nothing)
        };
        match id {
            "HB_PageLeftButton" => Some(turns(false)),
            "HB_PageRightButton" => Some(turns(true)),
            _ => {
                let index = id
                    .strip_prefix("HB_Button")?
                    .parse::<usize>()
                    .ok()
                    .filter(|number| (1..=10).contains(number))?
                    - 1;
                Some(
                    Bound::new(("HotButton", index), move |drawn, site| {
                        drawn.insert((
                            Button,
                            Slot(index),
                            Pickable(Source::Slot(index)),
                            SkinButton(site.button.look.clone()),
                            nothing,
                        ));
                    })
                    .empty_face(index)
                    .inside(move |inner, site, _| {
                        contents(
                            inner,
                            index,
                            Some(crate::skinned::decal_place(site.button, site.area)),
                        );
                    }),
                )
            }
        }
    }
}

#[cfg(test)]
mod persist_tests {
    use super::*;
    use crate::online::{OnlineState, testing};

    fn enter(app: &mut App, name: &str) {
        let mut online = OnlineState::new(true);
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::WorldName {
                short_name: "ExampleWorld".into(),
            }],
        );
        let mut player = testing::player(7);
        player.name = name.into();
        testing::admit(&mut online, 1, player);
        app.insert_resource(online);
    }

    #[test]
    fn legacy_files_and_all_page_edits_stay_with_their_profile_before_page_input() {
        let directory = std::env::temp_dir().join(format!(
            "eq-hotbar-pages-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let first_profile = CharacterProfile {
            world: "ExampleWorld".into(),
            character: "First".into(),
        };
        let first_legacy = directory.join(legacy_file_name(&first_profile));
        let first = directory.join(crate::profile_files::exact_name("hotbar", &first_profile));
        let mut old = Hotbar::default();
        old.0[0] = Some(Action::Camp);
        old.0[1] = Some(Action::Social(1));
        std::fs::write(&first_legacy, old.text()).unwrap();
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .settings_directory = Some(directory.clone());
        app.add_systems(
            Update,
            (
                crate::profile_files::follow,
                prepare,
                page::input,
                carry::route,
                persist,
            )
                .chain(),
        );
        enter(&mut app, "First");
        app.update();
        assert_eq!(app.world().resource::<Bindings>().0[0], Some(Action::Camp));
        assert_eq!(app.world().resource::<Bindings>().0[1], None);
        {
            let mut bindings = app.world_mut().resource_mut::<Bindings>();
            bindings.select(9);
            bindings.0[0] = Some(Action::Sit);
        }
        app.update();
        assert!(
            std::fs::read_to_string(&first)
                .unwrap()
                .contains("page_10_slot_1 = sit")
        );
        enter(&mut app, "Second");
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ShiftLeft);
            keys.press(KeyCode::Digit2);
        }
        app.update();
        assert_eq!(app.world().resource::<Bindings>().page(), 1);
        assert_eq!(app.world().resource::<Bindings>().0, [None; 10]);
        let second = CharacterProfile {
            character: "Second".into(),
            ..first_profile
        };
        assert!(
            !directory
                .join(crate::profile_files::exact_name("hotbar", &second))
                .exists()
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        enter(&mut app, "First");
        app.update();
        assert_eq!(app.world().resource::<Bindings>().page(), 1);
        app.world_mut().resource_mut::<Bindings>().select(0);
        assert_eq!(app.world().resource::<Bindings>().0[0], Some(Action::Camp));
        {
            let mut bindings = app.world_mut().resource_mut::<Bindings>();
            bindings.select(9);
            assert_eq!(bindings.0[0], Some(Action::Sit));
            bindings.0[0] = None;
        }
        app.update();
        let saved = Pages::read(&std::fs::read_to_string(&first).unwrap(), Pages::default());
        assert_eq!(saved.0[0].0[0], Some(Action::Camp));
        assert_eq!(saved.0[9].0[0], None);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn aliased_legacy_hotbars_cannot_bind_another_profiles_first_social() {
        let profiles = ["Local A", "Local_A", "local_a"].map(|world| CharacterProfile {
            world: world.into(),
            character: "Example".into(),
        });
        assert_eq!(
            legacy_file_name(&profiles[0]),
            legacy_file_name(&profiles[1])
        );
        for prefix in ["socials", "hotbar"] {
            let names = profiles
                .each_ref()
                .map(|profile| crate::profile_files::exact_name(prefix, profile));
            assert_ne!(names[0], names[1]);
            assert!(!names[1].eq_ignore_ascii_case(&names[2]));
        }
        let mut foreign = Hotbar::default();
        foreign.0[0] = Some(Action::Social(1));
        foreign.0[1] = Some(Action::Camp);
        assert_eq!(
            legacy_pages(&foreign.text()).0[0].0[..2],
            [None, Some(Action::Camp)]
        );
    }

    #[test]
    fn each_character_keeps_their_own_hotbar() {
        let directory = std::env::temp_dir().join(format!(
            "eq-client-hotbar-{}-{}",
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .settings_directory = Some(directory.clone());
        app.init_resource::<Bindings>()
            .add_systems(Update, (crate::profile_files::follow, persist).chain());
        enter(&mut app, "Example");
        app.update();
        // Nothing is written until the player changes something.
        assert!(std::fs::read_dir(&directory).is_err());
        app.world_mut().resource_mut::<Bindings>().0[2] = None;
        app.update();
        let profile = CharacterProfile {
            world: "ExampleWorld".into(),
            character: "Example".into(),
        };
        let file = directory.join(crate::profile_files::exact_name("hotbar", &profile));
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("slot_3 = none")
        );
        // Another character starts from the defaults, and the first comes
        // back as they left it.
        enter(&mut app, "Another");
        app.update();
        assert_eq!(
            app.world().resource::<Bindings>().snapshot(),
            Pages::for_character(eq_client_core::GameDialect::Titanium, Some(1), 1).unwrap(),
        );
        enter(&mut app, "Example");
        app.update();
        assert_eq!(app.world().resource::<Bindings>().0[2], None);
        let _ = std::fs::remove_dir_all(&directory);
    }

    fn fresh_rogue(app: &mut App, race: u32, skills: Option<Vec<u32>>) {
        let mut online = OnlineState::new(true);
        testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::WorldName {
                short_name: "ExampleWorld".into(),
            }],
        );
        let mut player = testing::player(7);
        player.class = Some(9);
        player.race = race;
        player.skills = skills;
        testing::admit(&mut online, 1, player);
        app.insert_resource(online);
    }

    fn load_app() -> App {
        let mut app = crate::testing::app();
        app.init_resource::<Bindings>()
            .init_resource::<Files>()
            .add_systems(
                Update,
                (crate::profile_files::follow, prepare, persist).chain(),
            );
        app
    }

    #[test]
    fn fresh_rogue_hotbar_uses_class_then_race_without_training() {
        use eq_client_core::abilities::Ability;
        for skills in [None, Some(vec![0; 100]), Some(vec![50; 100])] {
            for (race, seventh, eighth) in [
                (1, Ability::Sneak, None),
                (6, Ability::Hide, None),
                (11, Ability::Sneak, Some(Action::Ability(Ability::Hide))),
            ] {
                let mut app = load_app();
                fresh_rogue(&mut app, race, skills.clone());
                app.update();
                let bindings = app.world().resource::<Bindings>();
                assert_eq!(bindings.0[0], Some(Action::Attack));
                assert_eq!(bindings.0[1..5], [None; 4]);
                assert_eq!(bindings.0[5], Some(Action::RangedAttack));
                assert_eq!(bindings.0[6], Some(Action::Ability(seventh)));
                assert_eq!(bindings.0[7], eighth);
                assert_eq!(bindings.0[8], Some(Action::Sit));
                let pages = bindings.snapshot();
                assert!(pages.text().contains("slot_10 = find\n"));
                assert!(pages.0[1..].iter().all(|page| page.0 == [None; 10]));
                assert_eq!(Pages::read(&pages.text(), Pages::default()), pages);
            }
        }
    }

    #[test]
    fn a_present_empty_installed_hotbar_does_not_request_fresh_defaults() {
        let installation = crate::profile_files::Scratch::new();
        std::fs::write(
            installation.0.join("Example_ExampleWorld.ini"),
            "[Abilities]\n",
        )
        .unwrap();
        let mut app = load_app();
        {
            let mut settings = app.world_mut().resource_mut::<crate::ViewerSettings>();
            settings.0.eq_directory = Some(installation.0.clone());
            settings.0.installed_client = eq_client_assets::ui::InstalledClient::Titanium;
        }
        fresh_rogue(&mut app, 11, None);
        app.update();
        assert!(
            app.world()
                .resource::<Bindings>()
                .snapshot()
                .0
                .iter()
                .all(|page| page.0 == [None; 10])
        );
    }

    #[test]
    fn cleared_pages_survive_training_reentry_and_profile_switches() {
        let directory = crate::profile_files::Scratch::new();
        let mut app = load_app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .settings_directory = Some(directory.0.clone());
        let choices =
            crate::abilities::choices::Choices::read("[Abilities]\nAbility1=29\nAbility2=-1\n");
        let manual = choices.text();
        app.insert_resource(choices);
        fresh_rogue(&mut app, 11, Some(vec![0; 100]));
        app.update();
        assert!(app.world().resource::<Files>().0.loaded);
        {
            let mut bindings = app.world_mut().resource_mut::<Bindings>();
            bindings.0[6] = None;
            bindings.0[7] = None;
            bindings.select(9);
            bindings.0[0] = Some(Action::Camp);
            bindings.select(0);
        }
        app.update();
        let saved = app.world().resource::<Bindings>().snapshot();
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [
                eq_client_core::WorldEvent::Skill {
                    skill_id: 42,
                    value: 1,
                },
                eq_client_core::WorldEvent::Skill {
                    skill_id: 29,
                    value: 1,
                },
            ],
        );
        app.update();
        assert_eq!(app.world().resource::<Bindings>().snapshot(), saved);
        assert_eq!(
            app.world()
                .resource::<crate::abilities::choices::Choices>()
                .text(),
            manual
        );
        enter(&mut app, "Another");
        app.update();
        fresh_rogue(&mut app, 11, Some(vec![50; 100]));
        app.update();
        assert_eq!(app.world().resource::<Bindings>().snapshot(), saved);
        assert_eq!(saved.0[0].0[6..8], [None; 2]);
        assert_eq!(saved.0[9].0[0], Some(Action::Camp));
    }

    #[test]
    fn unavailable_installed_hotbar_waits_and_recovers_without_seeding() {
        let installation = crate::profile_files::Scratch::new();
        let file = installation.0.join("Example_ExampleWorld.ini");
        // A directory at the exact file name creates a real read error on Windows.
        std::fs::create_dir(&file).unwrap();
        let mut app = load_app();
        {
            let mut settings = app.world_mut().resource_mut::<crate::ViewerSettings>();
            settings.0.eq_directory = Some(installation.0.clone());
            settings.0.installed_client = eq_client_assets::ui::InstalledClient::Titanium;
        }
        fresh_rogue(&mut app, 11, None);
        for _ in 0..2 {
            app.update();
            assert!(!app.world().resource::<Files>().0.loaded);
            assert_eq!(
                app.world().resource::<Bindings>().snapshot(),
                initial::EMPTY
            );
        }
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, "[HotButtons]\nPage10Button2=J29\n").unwrap();
        app.update();
        let bindings = app.world().resource::<Bindings>();
        assert_eq!(bindings.0, [None; 10]);
        assert_eq!(
            bindings.snapshot().0[9].0[1],
            Some(Action::Ability(eq_client_core::abilities::Ability::Hide))
        );
        assert!(app.world().resource::<Files>().0.loaded);
    }

    #[test]
    fn missing_installed_file_seeds_but_an_unread_program_keeps_general_defaults() {
        let installation = crate::profile_files::Scratch::new();
        for generation in [
            eq_client_core::GameDialect::EqMac,
            eq_client_core::GameDialect::Rof2,
        ] {
            let mut app = load_app();
            app.world_mut()
                .resource_mut::<crate::ViewerSettings>()
                .0
                .eq_directory = Some(installation.0.clone());
            fresh_rogue(&mut app, 11, None);
            testing::generation(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                generation,
            );
            app.update();
            assert_eq!(
                app.world().resource::<Bindings>().snapshot(),
                Pages::default()
            );
        }
        let mut app = load_app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(installation.0.clone());
        fresh_rogue(&mut app, 11, None);
        app.update();
        assert_eq!(
            app.world().resource::<Bindings>().snapshot(),
            Pages::for_character(eq_client_core::GameDialect::Titanium, Some(9), 11).unwrap()
        );
    }
}

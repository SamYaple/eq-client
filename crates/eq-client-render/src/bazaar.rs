//! Explicit read-only Bazaar requests through the ordinary UI and outbox.
//! Opening, resetting and refreshing the local trader list send nothing.
use crate::chat::commands::{Handled, Line};
use crate::controls_base::Button;
use crate::keys::{Holder, Keyboard};
use crate::{
    chat::ChatState,
    clicks::Clicks,
    keys::Typing,
    online::OnlineState,
    outbox::Outbox,
    real_clock::RealClock,
    skinned::{Greyed, SkinId},
    windows::{Shown, Stack, WindowId},
};
#[cfg(test)]
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
#[cfg(test)]
use eq_client_core::GameDialect;
use eq_client_core::{
    bazaar::BazaarCommand,
    world::{BazaarRequest, ClientWorld},
};
use eq_client_state::{ask, asks::Asks};
use std::time::Instant;

mod choices;
mod editor;
pub(crate) mod fit;
use editor::{edit, focus};
pub(crate) use editor::{native_focus, spawn as editor_field};
mod form;
#[cfg(test)]
mod reopen_tests;
#[cfg(test)]
mod tests;
mod view;

/// A `/bazaar`, waiting to open the search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Open;
ask!(Open, Replaces, SessionEnds, AnyWorld);

/// `/bazaar`, where the server's client has the search.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    if !line.online.world().bazaar_ui_supported() {
        return None;
    }
    line.words("bazaar").map(|_| line.ask(Open))
}
pub(crate) use form::{Field, Form};
#[cfg(test)]
pub(crate) use tests::online as test_online;
#[cfg(test)]
pub(crate) use view::window;
pub(crate) use view::{Rows, Words};

/// Authored combo identities, independent of their order in a skin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Filter {
    Trader,
    ItemType,
    Class,
    Race,
    Stat,
    Slot,
}

impl Filter {
    const ALL: [Self; 6] = [
        Self::Trader,
        Self::ItemType,
        Self::Class,
        Self::Race,
        Self::Stat,
        Self::Slot,
    ];

    const fn index(self) -> Option<usize> {
        match self {
            Self::Trader => None,
            Self::ItemType => Some(0),
            Self::Class => Some(1),
            Self::Race => Some(2),
            Self::Stat => Some(3),
            Self::Slot => Some(4),
        }
    }

    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Trader => "BZR_PlayersCombobox",
            Self::ItemType => "BZR_ItemTypeCombobox",
            Self::Class => "BZR_ClassSlotCombobox",
            Self::Race => "BZR_RaceSlotCombobox",
            Self::Stat => "BZR_StatSlotCombobox",
            Self::Slot => "BZR_ItemSlotCombobox",
        }
    }

    pub(crate) fn of(owner: WindowId, id: Option<&str>) -> Option<Self> {
        (owner == WindowId::BazaarSearch).then_some(())?;
        Self::ALL.into_iter().find(|filter| Some(filter.id()) == id)
    }
}

/// Only the Search/Welcome buttons send requests; the others change local input.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Query,
    Welcome,
    Reset,
    RefreshTraders,
}

impl Action {
    pub(crate) fn named(id: &str) -> Option<Self> {
        Some(match id {
            "BZR_QueryButton" => Self::Query,
            "BZR_WelcomeButton" => Self::Welcome,
            "BZR_Default" => Self::Reset,
            "BZR_UpdatePlayerButton" => Self::RefreshTraders,
            _ => return None,
        })
    }

    /// Why this button does nothing now, in words for the player; none
    /// when it acts. Painting and pressing share it.
    fn blocked(self, form: &Form, world: &ClientWorld, now: Instant) -> Option<String> {
        match self {
            Self::Query => world
                .bazaar_blocked(BazaarRequest::Search, now)
                .map(str::to_owned)
                .or_else(|| (!form.input.ready).then(|| "Wait for the paste to finish.".to_owned()))
                .or_else(|| match form.criteria() {
                    Ok(criteria) => world.bazaar_search_blocked(&criteria, now),
                    Err(error) => Some(error.to_string()),
                }),
            Self::Welcome => world
                .bazaar_blocked(BazaarRequest::Welcome, now)
                .map(str::to_owned),
            // Nothing is sent, and the window is closed without the support.
            Self::Reset | Self::RefreshTraders => None,
        }
    }
}

impl crate::skinned::Chooses for Filter {
    fn listed(&self, _authored: &[String]) -> Vec<String> {
        Vec::new()
    }

    fn choices(&self, world: &mut World, _authored: &[String]) -> Option<Vec<String>> {
        let choices = world.try_resource_scope(|world, mut form: Mut<Form>| {
            world.get_resource::<OnlineState>().map(|online| {
                form.open_choices(
                    *self,
                    online.world(),
                    world.get_resource::<crate::hud::messages::Messages>(),
                )
            })
        });
        Some(choices.flatten().unwrap_or_default())
    }

    fn choose(&self, world: &mut World, index: usize, _choice: &str) {
        world.try_resource_scope(|world, mut form: Mut<Form>| {
            if let Some(online) = world.get_resource::<OnlineState>() {
                form.choose(*self, index, online.world());
            }
        });
    }

    fn chosen(&self, world: &World, _drop_down: &crate::skinned::DropDown) -> Option<String> {
        let online = world.get_resource::<OnlineState>()?;
        Some(world.get_resource::<Form>()?.chosen(
            *self,
            online.world(),
            world.get_resource::<crate::hud::messages::Messages>(),
        ))
    }
}

/// Forget queued UI work at the same admission/connection boundary as the form.
fn follow(
    mut commands: Commands,
    mut form: ResMut<Form>,
    online: Res<OnlineState>,
    shown: Res<Shown>,
    mut asks: ResMut<Asks>,
    mut typing: ResMut<Typing>,
    mut dropdowns: Query<(&mut crate::skinned::DropDown, &crate::skinned::SkinId)>,
) {
    if form.follow(online.connection_revision, online.world()) {
        asks.withdraw::<Open>();
        typing.set(Holder::Bazaar, false);
        for (mut dropdown, id) in &mut dropdowns {
            if id.window == WindowId::BazaarSearch {
                dropdown.clear(&mut commands);
            }
        }
    }
    if !shown.displayed(WindowId::BazaarSearch) {
        form.hidden();
    }
}

/// `/bazaar` opens; the ordinary window key separately toggles.
fn open(
    mut asks: ResMut<Asks>,
    online: Res<OnlineState>,
    mut shown: ResMut<Shown>,
    mut stack: ResMut<Stack>,
    mut form: ResMut<Form>,
) {
    if asks.take::<Open>().is_some() && online.world().bazaar_ui_supported() {
        if !shown.displayed(WindowId::BazaarSearch) {
            form.hidden();
        }
        shown.open(WindowId::BazaarSearch);
        stack.raise(WindowId::BazaarSearch);
    }
}

/// Observe actual visibility after window routing, before any button request.
/// Skin/frame rebuilds and an already-visible `/bazaar` preserve the drafts.
fn reopen(
    shown: Res<Shown>,
    online: Res<OnlineState>,
    mut form: ResMut<Form>,
    escape: Res<crate::escape::Escape>,
) {
    let current = shown.displayed(WindowId::BazaarSearch)
        && online.world().in_world()
        && online.world().bazaar_ui_supported();
    // The ordinary window router can close and reopen on the same frame
    // (Escape plus the toggle key). Keep that actual close observable.
    if *escape == crate::escape::Escape::Close(WindowId::BazaarSearch) {
        form.hidden();
    }
    form.show(current);
}

fn input(
    actions: Clicks<Action>,
    shown: Res<Shown>,
    mut form: ResMut<Form>,
    mut online: ResMut<OnlineState>,
    outbox: ResMut<Outbox>,
    mut chat: ResMut<ChatState>,
    real: RealClock,
) {
    let submitted = std::mem::take(&mut form.submit).then_some(Action::Query);
    if !shown.displayed(WindowId::BazaarSearch) {
        return;
    }
    for action in submitted.into_iter().chain(actions.iter().copied()) {
        if let Some(why) = action.blocked(&form, online.world(), real.now()) {
            // The skins show no status line, so the chat says it.
            chat.refuse(why);
            continue;
        }
        match action {
            Action::Reset => form.reset(),
            Action::RefreshTraders => form.refresh_traders(),
            Action::Query | Action::Welcome => {
                let result = if action == Action::Query {
                    form.criteria()
                        .map(|criteria| BazaarCommand::Search { criteria })
                } else {
                    Ok(BazaarCommand::Welcome)
                };
                let result = result.and_then(|command| {
                    online
                        .submit_bazaar(command, &outbox)
                        .map_err(anyhow::Error::msg)
                });
                form.feedback = result.err().map(|error| error.to_string());
                if let Some(why) = form.feedback.clone() {
                    chat.refuse(why);
                }
            }
        }
    }
}

/// Establish disabled state before the shared skin painter, from the click gate.
fn availability(
    mut commands: Commands,
    form: Res<Form>,
    online: Res<OnlineState>,
    real: RealClock,
    buttons: Query<(Entity, &Action, Has<Greyed>)>,
) {
    for (entity, action, greyed) in &buttons {
        let enabled = action.blocked(&form, online.world(), real.now()).is_none();
        if enabled && greyed {
            commands.entity(entity).remove::<Greyed>();
        }
        if !enabled && !greyed {
            commands.entity(entity).insert(Greyed);
        }
    }
}

pub(super) fn install(app: &mut App) {
    editor::install(app);
    app.init_resource::<Form>()
        .add_systems(
            Update,
            follow
                .after(crate::online::tick)
                .in_set(crate::Stage::Receive),
        )
        .add_systems(
            Update,
            (focus, editor::synchronize, edit)
                .chain()
                .in_set(Keyboard::Claims(Holder::Bazaar)),
        )
        .add_systems(
            Update,
            open.in_set(crate::Stage::Route)
                .before(crate::safe_lock::mirror),
        )
        .add_systems(
            Update,
            reopen
                .in_set(crate::Stage::Input)
                .after(crate::raid::capture_target)
                .before(crate::dialogs::buttons),
        )
        .add_systems(Update, input.in_set(crate::Slot::Buttons))
        .add_systems(Update, view::window.in_set(crate::Slot::Frames))
        .add_systems(
            Update,
            availability
                .after(crate::skinned::apply)
                .after(crate::readouts::show)
                .before(crate::skinned::buttons)
                .in_set(crate::Stage::Present),
        )
        .add_systems(
            Update,
            (editor::synchronize, view::fill)
                .chain()
                .in_set(crate::Slot::Fill),
        );
}

/// Bind an authored or fallback field to the ordinary input and script identity.
pub(crate) fn bind_field(
    boxed: &mut bevy::ecs::system::EntityCommands,
    owner: WindowId,
    id: Option<&str>,
) {
    if let Some(field) = Field::of(owner, id) {
        boxed.insert((
            Button,
            field,
            SkinId {
                window: owner,
                id: field.id().into(),
            },
        ));
    }
}

/// How the Bazaar search window binds its skin: Done closes it, the form's
/// buttons act, and every other button is one the client lacks.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn resizing(&self) -> Option<crate::skinned::Resizing> {
        Some(crate::skinned::Resizing::Declared)
    }

    fn min_height(&self, screen: &eq_client_assets::sidl::Screen) -> Option<f32> {
        fit::minimum_height(screen)
    }

    fn client(&self, area: &mut bevy::ecs::system::EntityCommands<'_>) {
        area.insert(fit::Client);
    }

    fn text_box(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        boxed: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        bind_field(boxed, owner, id);
    }
    fn text_words(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if let Some(field) = Field::of(owner, id) {
            words.insert(Words(field));
        }
    }
    /// One line in the height left by the authored border. Keep horizontal
    /// clipping and the existing local editor; omit multiline vertical
    /// padding.
    fn text_line(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        frame: &mut ChildSpawnerCommands<'_>,
        client: eq_client_assets::ui::Area,
        ink: Color,
    ) -> bool {
        let Some(field) = Field::of(owner, id) else {
            return false;
        };
        editor_field(
            frame,
            field,
            crate::skinned::at(client.x + 4.0, client.y, client.width - 8.0, client.height),
            crate::theme::font(crate::theme::Size::Body),
            ink,
        );
        true
    }

    fn drop_down(
        &self,
        id: &str,
        owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Choice> {
        Filter::of(owner, Some(id)).map(crate::skinned::choice)
    }
    fn list(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Listed> {
        (id == "BZR_ItemList").then(|| crate::skinned::Listed::carries(Rows::new))
    }
    fn resizes_lists(&self) -> bool {
        true
    }

    fn button(&self, id: &str, owner: WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::Bound;
        Some(if id == "BZR_DoneButton" {
            crate::skinned::closes(owner)
        } else {
            Action::named(id).map_or_else(Bound::nothing, Bound::carries)
        })
    }
}

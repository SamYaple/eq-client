//! The player's options ([`eq_client_state::options`]), and the renderer's
//! side of them: the Options window's controls, and telling the session.
use bevy::prelude::*;
use eq_client_core::corpses::CorpseCommand;
use eq_client_core::options::Toggle;
pub(crate) use eq_client_state::options::*;

mod session_choices;
pub(crate) use session_choices::MovementSync;
pub(crate) use session_choices::tell as tell_choices;

/// An Options window checkbox: a click turns its option the other way.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(crate::skinned::Stands(option_stands))]
pub(crate) struct OptionCheckbox(pub(crate) Toggle);

/// Checked while its option is on.
fn option_stands(world: &World, button: Entity) -> crate::skinned::Standing {
    let on = world
        .get::<OptionCheckbox>(button)
        .is_some_and(|checkbox| world.resource::<OptionsState>().on(checkbox.0));
    crate::skinned::Standing::on(on)
}

/// A server-owned corpse auto-consent checkbox.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(crate::skinned::Stands(consent_stands))]
pub(crate) struct AutoConsent(pub(crate) eq_client_core::corpses::ConsentAudience);

/// Checked while the server consents its audience.
fn consent_stands(world: &World, button: Entity) -> crate::skinned::Standing {
    let online = world.resource::<crate::online::OnlineState>();
    let on = world
        .get::<AutoConsent>(button)
        .and_then(|consent| consent.checked(online.world()));
    crate::skinned::Standing::on(on.unwrap_or(false))
}

impl AutoConsent {
    pub(crate) fn checked(self, world: &eq_client_core::world::ClientWorld) -> Option<bool> {
        world
            .requested_auto_consent(self.0)
            .or_else(|| world.corpse_auto_consent(self.0))
    }
}

/// Sends a corpse auto-consent preference through the current visit.
pub(crate) fn corpse_auto_consent(
    clicks: crate::clicks::Clicks<AutoConsent>,
    online: Res<crate::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
) {
    let world = online.world();
    for &control in clicks.iter() {
        if !crate::outbox::Needs::AutoConsent(control.0).offered(world) {
            continue;
        }
        if let Some(before) = control.checked(world) {
            let _ = outbox.post(world, |stamp| {
                eq_client_core::ClientCommand::Corpse(stamp.on(CorpseCommand::SetAutoConsent {
                    audience: control.0,
                    enabled: !before,
                }))
            });
        }
    }
}

/// A Filters page button: a click steps its kind to the next mode the
/// generation's packet takes for it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(crate::skinned::Stands(filter_stands))]
pub(crate) struct FilterButton(pub(crate) eq_client_core::filters::FilterCategory);

/// On while its kind shows every line.
fn filter_stands(world: &World, button: Entity) -> crate::skinned::Standing {
    let on = world.get::<FilterButton>(button).is_some_and(|filter| {
        let filters = &world.resource::<OptionsState>().options.chat_filters;
        filters.get(filter.0) == eq_client_core::filters::FilterMode::Show
    });
    crate::skinned::Standing::on(on)
}

/// A Filters page label: it says its kind's mode.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FilterValue(pub(crate) eq_client_core::filters::FilterCategory);

/// The Filters page's note: it says when a change reaches this server.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FilterNote;

/// The Filters page's note, for a session that reads a change at once
/// (`ServerFiltersAtOnce` offered) or one that reads it only at zone-in.
pub(crate) const fn filter_note(at_once: bool) -> &'static str {
    if at_once {
        "A change is sent to this server at once."
    } else {
        "A change reaches this server at the next zone."
    }
}

/// Steps a kind's server filter when its Filters page button is clicked.
/// The session hears the change from [`tell_session`].
pub(crate) fn step_filters(
    clicks: crate::clicks::Clicks<FilterButton>,
    online: Res<crate::online::OnlineState>,
    mut state: ResMut<OptionsState>,
) {
    let dialect = online.world().generation();
    for FilterButton(category) in clicks.iter() {
        if let Some(next) = state.options.chat_filters.next(*category, dialect) {
            state.options.chat_filters.set(*category, next);
        }
    }
}

/// Says each kind's mode on the Filters page, and hides the rows of kinds
/// the playing generation's packet has no word for.
pub(crate) fn show_filters(
    online: Res<crate::online::OnlineState>,
    state: Res<OptionsState>,
    mut buttons: Query<(&FilterButton, &mut Visibility)>,
    mut labels: Query<(&FilterValue, &mut Text)>,
    mut notes: Query<&mut Text, (With<FilterNote>, Without<FilterValue>)>,
) {
    let note = filter_note(
        online
            .world()
            .can(eq_client_core::Capability::ServerFiltersAtOnce),
    );
    for mut text in &mut notes {
        if text.0 != note {
            note.clone_into(&mut text.0);
        }
    }
    let dialect = online.world().generation();
    let taken =
        |category: eq_client_core::filters::FilterCategory| !category.modes(dialect).is_empty();
    for (FilterButton(category), mut visibility) in &mut buttons {
        let wanted = if taken(*category) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
    for (FilterValue(category), mut text) in &mut labels {
        let words = if taken(*category) {
            eq_client_core::chat_filters::mode_words(state.options.chat_filters.get(*category))
        } else {
            ""
        };
        if text.0 != words {
            words.clone_into(&mut text.0);
        }
    }
}

/// Checkbox clicks and bound shortcuts change the same character option.
pub(crate) fn toggle(
    clicks: crate::clicks::Clicks<OptionCheckbox>,
    keys: crate::keys::Keys,
    online: Res<crate::online::OnlineState>,
    mut state: ResMut<OptionsState>,
) {
    let mut flip = |toggle| {
        if let Toggle::Qol(fix) = toggle
            && state.forced(fix)
        {
            return;
        }
        if crate::outbox::Needs::of(toggle).is_none_or(|needs| needs.offered(online.world())) {
            let on = state.on(toggle);
            state.options.set(toggle, !on);
        }
    };
    for OptionCheckbox(toggle) in clicks.iter() {
        flip(*toggle);
    }
    if keys.input.get_just_pressed().next().is_some() {
        for fix in eq_client_core::qol::Fix::settings() {
            if keys.pressed(crate::keys::Act::ToggleQol(fix)) {
                flip(Toggle::Qol(fix));
            }
        }
    }
}

/// Tells each admission what the session may eat and drink on its own, and
/// tells it again when the player changes that.
pub(crate) fn tell_session(
    online: Res<crate::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    mut state: ResMut<OptionsState>,
) {
    tell_admission(online.world(), &outbox, &mut state);
}

/// A skin's checkbox for an option: a click turns it the other way, and it
/// is greyed where the session does not offer what it is for.
pub(crate) fn skin_checkbox(toggle: Toggle) -> crate::skinned::Bound {
    let bound = crate::skinned::Bound::carries(OptionCheckbox(toggle));
    match crate::outbox::Needs::of(toggle) {
        Some(needs) => bound.and(needs),
        None => bound,
    }
}

#[cfg(test)]
mod tests;

//! One movable place for the action in progress, with a progress bar.
//!
//! Casting, spellbook changes and camping each report elsewhere too; this bar
//! only mirrors their state so timing is visible in the same spot every time.
//! Where the skin is installed, its casting window shows casts instead, and
//! this bar keeps the spellbook's changes, which no skin window shows that
//! is known yet, and a camp's countdown, which the official client says in
//! the chat alone ([`Fix::CampCountdown`]).

use crate::theme::{self, Size};
use bevy::prelude::*;
use eq_client_core::{BookActionStatus, qol::Fix};
use std::time::{Duration, Instant};

/// Legacy preparation estimate for callers without a worker gauge. Native
/// memorization uses received points; this does not model Titanium scribing.
const BOOK_PREPARATION: Duration = Duration::from_secs(5);
/// Matches the server's camp preparation time.
const CAMP_PREPARATION: Duration = Duration::from_secs(30);
/// How long an interrupted cast stays on the bar once nothing is in progress.
const INTERRUPTED: Duration = Duration::from_secs(3);

/// Labels for requests whose progress is reported only as a generic status.
#[derive(Resource, Default)]
pub(crate) struct ActionRequests {
    /// The latest spellbook request.
    pub(crate) book: Option<BookRequest>,
}

/// What a spellbook request does: memorize a spell or scribe a scroll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BookChange {
    Memorize,
    Scribe,
}

/// A spellbook request: when it was queued, its words for the bar, what it
/// does and the spell it does it to.
#[derive(Clone, Debug)]
pub(crate) struct BookRequest {
    pub(crate) since: Instant,
    pub(crate) label: String,
    pub(crate) change: BookChange,
    pub(crate) spell: u32,
    pub(crate) receipt: crate::outbox::BookEditReceipt,
    pub(crate) began: bool,
}

impl BookRequest {
    fn active_status(
        &self,
        world: &eq_client_core::world::ClientWorld,
    ) -> Option<BookActionStatus> {
        (world.in_world() && self.receipt.belongs_to(world.session_id())).then_some(())?;
        self.receipt.status()
    }
}

#[derive(Component)]
pub(crate) struct ActionBar;
#[derive(Component)]
pub(crate) struct ActionLabel;
#[derive(Component)]
pub(crate) struct ActionFill;

/// What the bar shows: a label and a completed fraction, or None while waiting.
#[derive(Debug, PartialEq)]
pub(super) struct Shown {
    pub(super) label: String,
    pub(super) progress: Option<f32>,
}

/// Builds the hidden, movable bar above the bottom HUD. The shared window
/// owner restores explicit placements and keeps the unsaved bottom-centre anchor.
pub(crate) fn spawn(commands: &mut Commands) {
    let id = crate::windows::WindowId::ActionProgress;
    let frame = crate::windows::frame(
        commands,
        id,
        Node {
            width: px(300),
            padding: UiRect::all(px(6)),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            display: Display::None,
            ..default()
        },
    );
    commands
        .entity(frame)
        .insert((
            GlobalZIndex(12),
            // Rebuilt with the rest of the HUD at each zone entry.
            super::HudRoot,
            ActionBar,
            Visibility::Hidden,
            crate::windows::PositionLocked,
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new(""),
                theme::font(Size::Label),
                TextColor(theme::INK),
                ActionLabel,
            ));
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        height: px(8),
                        border_radius: BorderRadius::all(px(2)),
                        ..default()
                    },
                    BackgroundColor(theme::WELL),
                ))
                .with_child((
                    Node {
                        width: percent(0),
                        height: percent(100),
                        border_radius: BorderRadius::all(px(2)),
                        ..default()
                    },
                    BackgroundColor(theme::CAST),
                    ActionFill,
                ));
        });
    crate::windows::drag_anywhere(commands, frame, id);
}

/// How far `since` has come towards `total` by `now`, from 0 to 1.
fn fraction(since: Instant, total: Duration, now: Instant) -> f32 {
    (now.saturating_duration_since(since).as_secs_f32() / total.as_secs_f32()).min(1.0)
}

/// How far the spellbook's memorization or scribe has come, from 0 to 1,
/// for the gauge that shows that change: the sitting before it goes out,
/// then all of it while the server answers. None while none is under way.
pub(crate) fn book_progress(
    world: &eq_client_core::world::ClientWorld,
    requests: &ActionRequests,
    change: BookChange,
    now: Instant,
) -> Option<f32> {
    let request = requests
        .book
        .as_ref()
        .filter(|request| request.change == change)?;
    match request.active_status(world)? {
        BookActionStatus::Preparing => Some(preparation_progress(world, request, now)),
        BookActionStatus::AwaitingReply => Some(1.0),
        _ => None,
    }
}

fn preparation_progress(
    world: &eq_client_core::world::ClientWorld,
    request: &BookRequest,
    now: Instant,
) -> f32 {
    if request.change == BookChange::Memorize
        && let Some(progress) = world
            .memorization_progress()
            .filter(|progress| progress.spell_id == request.spell)
    {
        return progress.fraction();
    }
    fraction(request.since, BOOK_PREPARATION, now)
}

/// How far the player's cast has come, from 0 to 1: nothing while the
/// server has not begun it.
pub(crate) fn cast_progress(
    world: &eq_client_core::world::ClientWorld,
    now: Instant,
) -> Option<f32> {
    let (_, started, duration) = world.casting().cast?;
    Some(fraction(
        started,
        duration.max(Duration::from_millis(1)),
        now,
    ))
}

/// Titanium's cast gauge reads remaining integer thousandths on its millisecond
/// clock. A visual deadline never settles the authoritative cast or its hold.
pub(crate) fn titanium_cast_remaining(
    world: &eq_client_core::world::ClientWorld,
    now: Instant,
) -> Option<f32> {
    let (_, started, duration) = world.casting().cast?;
    let duration = duration.as_millis();
    let elapsed = now.saturating_duration_since(started).as_millis();
    if duration == 0 || elapsed > duration {
        return None;
    }
    let value = u16::try_from((duration - elapsed) * 1000 / duration).expect("gauge thousandths");
    Some(f32::from(value) / 1000.0)
}

fn cast_window_visible(
    world: &eq_client_core::world::ClientWorld,
    client: eq_client_assets::ui::InstalledClient,
    now: Instant,
) -> bool {
    if crate::generations::installed(client).cast_window_by_remaining {
        titanium_cast_remaining(world, now).is_some()
    } else {
        cast_spell(world).is_some()
    }
}

/// The spell the player casts, begun or waiting for the server.
pub(crate) fn cast_spell(world: &eq_client_core::world::ClientWorld) -> Option<u32> {
    let casting = world.casting();
    casting
        .cast
        .map(|(spell, ..)| u32::from(spell))
        .or(casting.pending)
}

/// Whether the skin's casting window shows casts: wherever the skin is
/// installed, for a client generation known to have that window.
pub(crate) fn skin_shows_casts(settings: &crate::ViewerSettings) -> bool {
    settings.0.eq_directory.is_some() && settings.0.installed_client.casting_window()
}

/// Chooses the most specific action in progress, then a cast just
/// interrupted. Where the skin's casting window shows casts, only the
/// spellbook's changes and a camp stay here. A camp counts down here as a
/// quality-of-life fix ([`Fix::CampCountdown`]).
pub(super) fn current(
    world: &eq_client_core::world::ClientWorld,
    requests: &ActionRequests,
    (names, messages): (&crate::spellbook::SpellNames, &super::messages::Messages),
    now: Instant,
    skin_shows_casts: bool,
    qol: &eq_client_core::qol::Settings,
) -> Option<Shown> {
    let cast = || {
        if let Some(progress) = cast_progress(world, now) {
            let spell = cast_spell(world).unwrap_or_default();
            return Some(Shown {
                label: format!("Casting {}", names.label(spell)),
                progress: Some(progress),
            });
        }
        world.casting().pending.map(|spell| Shown {
            label: format!("Casting {} (waiting for server)", names.label(spell)),
            progress: None,
        })
    };
    let book = || {
        let status = world.book_action();
        let book = requests
            .book
            .as_ref()
            .filter(|request| request.active_status(world).as_ref() == status);
        let book_label = || book.map_or("Changing spells", |request| request.label.as_str());
        match status {
            Some(BookActionStatus::Preparing) => Some(Shown {
                label: if world
                    .memorization_progress()
                    .is_some_and(|progress| progress.approximate)
                {
                    format!("{} (approximate)", book_label())
                } else {
                    book_label().into()
                },
                progress: book.map(|request| preparation_progress(world, request, now)),
            }),
            Some(BookActionStatus::Submitted | BookActionStatus::AwaitingReply) => Some(Shown {
                label: format!("{} (waiting for server)", book_label()),
                progress: None,
            }),
            _ => None,
        }
    };
    let camp = || {
        if !qol.on(Fix::CampCountdown) {
            return None;
        }
        let eq_client_core::world::Camp {
            since, logging_out, ..
        } = world.camp()?;
        Some(if logging_out {
            Shown {
                label: "Logging out".into(),
                progress: None,
            }
        } else {
            let left = CAMP_PREPARATION.saturating_sub(now.saturating_duration_since(since));
            Shown {
                label: format!("Camping ({}s)", left.as_secs()),
                progress: Some(fraction(since, CAMP_PREPARATION, now)),
            }
        })
    };
    let interrupted = || {
        let recent = |at: Instant| now.saturating_duration_since(at) < INTERRUPTED;
        world
            .casting()
            .interrupted
            .filter(|(at, _)| recent(*at))
            .map(|(_, reason)| Shown {
                label: messages.interruption(reason).words.text,
                progress: Some(0.0),
            })
    };
    if skin_shows_casts {
        return book().or_else(camp);
    }
    cast().or_else(book).or_else(camp).or_else(interrupted)
}

/// Opens the skin's casting window while the player casts, and closes it
/// when the cast ends, as the official client shows its own.
pub(crate) fn cast_window(
    settings: Res<crate::ViewerSettings>,
    online: Res<crate::online::OnlineState>,
    mut shown: ResMut<crate::windows::Shown>,
    real: crate::real_clock::RealClock,
) {
    let id = crate::windows::WindowId::CastBar;
    let wanted = skin_shows_casts(&settings)
        && cast_window_visible(online.world(), settings.0.installed_client, real.now());
    if wanted != shown.is_open(id) {
        if wanted {
            shown.open(id);
        } else {
            shown.close(id);
        }
    }
}

type Bars<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Node,
        &'static mut Visibility,
        Has<crate::windows::PositionLocked>,
    ),
    (With<ActionBar>, Without<ActionFill>),
>;

/// Shows or hides the bar and moves its fill; waiting states pulse at full width.
pub(crate) fn update(
    (mut commands, mut bars): (Commands, Bars),
    state: (
        Res<crate::online::OnlineState>,
        Res<ActionRequests>,
        Res<crate::ViewerSettings>,
        Res<crate::options::OptionsState>,
    ),
    definitions: (
        Res<crate::spellbook::SpellNames>,
        Res<super::messages::Messages>,
    ),
    time: Res<Time<Real>>,
    mut labels: Query<&mut Text, With<ActionLabel>>,
    mut fills: Query<(&mut Node, &mut BackgroundColor), With<ActionFill>>,
    real: crate::real_clock::RealClock,
) {
    let (online, requests, settings, options) = state;
    let (names, messages) = definitions;
    let shown = current(
        online.world(),
        &requests,
        (&names, &messages),
        real.now(),
        skin_shows_casts(&settings),
        &options.options.qol,
    );
    for (entity, mut node, mut visibility, locked) in &mut bars {
        if shown.is_some() {
            visibility.set_if_neq(Visibility::Inherited);
            if locked {
                commands
                    .entity(entity)
                    .remove::<crate::windows::PositionLocked>();
            }
        } else {
            visibility.set_if_neq(Visibility::Hidden);
            if !locked {
                commands
                    .entity(entity)
                    .insert(crate::windows::PositionLocked);
            }
        }
        let display = if shown.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    let Some(shown) = shown else {
        return;
    };
    for mut text in &mut labels {
        if text.0 != shown.label {
            text.0.clone_from(&shown.label);
        }
    }
    for (mut node, mut color) in &mut fills {
        let (width, tint) = shown.progress.map_or_else(
            || {
                let pulse = 0.35 + 0.25 * (time.elapsed_secs() * 4.0).sin().abs();
                (100.0, theme::awaiting(pulse))
            },
            |progress| (progress * 100.0, theme::CAST),
        );
        node.width = percent(width);
        color.0 = tint;
    }
}

#[cfg(test)]
mod tests;

//! Window placements and chat groups kept between runs. As the official client keeps layouts per
//! character, each character on each world has its own file in the user's
//! settings directory; a shared file covers the screens before a character
//! enters and seeds characters that have none yet.
use super::layout::{Layouts, Saved};
use crate::profile_files::{CharacterProfile, Store as Files};
use bevy::prelude::*;
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    time::{Duration, Instant},
};

/// Changed placements are written at most this often, and never mid-drag.
const SAVE_INTERVAL: Duration = Duration::from_secs(1);
const HEADER: &str = "# eq-client window layouts v2";
const SHARED: &str = "windows.txt";

/// Placement-specific scheduling around the shared profile persistence state.
#[derive(Resource, Default)]
pub(crate) struct Store {
    files: Files,
    since_check: Duration,
}

impl AsMut<crate::profile_files::Store> for Store {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.files
    }
}

/// Loads the current character's window layout and saves changes to their file.
pub(super) fn persist(
    (time, windows, real): (
        Res<Time<Real>>,
        Query<&Window, With<bevy::window::PrimaryWindow>>,
        crate::real_clock::RealClock,
    ),
    (settings, profile): (
        Res<crate::ViewerSettings>,
        Res<crate::profile_files::Profile>,
    ),
    (mut drag, mut exits): (ResMut<super::DragState>, MessageReader<AppExit>),
    mut layouts: ResMut<Layouts>,
    mut store: ResMut<Store>,
    mut frames: Query<(&mut super::Frame, &mut Node)>,
    mut chat: Option<ResMut<crate::chat::ChatState>>,
) {
    let exiting = exits.read().count() > 0;
    if exiting {
        drag.active = None;
        drag.cursor = None;
    }
    if drag.active.is_none() {
        store.files.retry(real.now());
    }
    if !store.files.loaded || profile.is_changed() {
        for (mut frame, mut node) in &mut frames {
            frame.clear_size(&mut node);
        }
        if store.files.loaded {
            save(
                &mut store,
                &layouts,
                chat.as_ref().map(|chat| &chat.groups),
                real.now(),
            );
        } else {
            store.files.open(settings.0.settings_directory.as_ref());
        }
        store.files.profile = profile.key();
        let own = store.files.read(&file_name(store.files.profile.as_ref()));
        let seeded = own.is_none();
        if store.files.directory.is_some() {
            let text = own.or_else(|| store.files.read(SHARED)).unwrap_or_default();
            layouts.0 = decode(&text);
            if let Some(chat) = &mut chat {
                chat.groups = crate::chat::Groups::read(&text);
            }
        } else {
            for saved in layouts.0.values_mut() {
                saved.size = None;
            }
        }
        // A character this client has not placed windows for yet starts where
        // the official client last put them.
        if seeded
            && let Some(CharacterProfile { world, character }) = &store.files.profile
            && let Some(official) = settings.0.official_settings()
            && let Ok(window) = windows.single()
        {
            seed(
                &mut layouts.0,
                &official.window_positions(character, world),
                Vec2::new(window.width(), window.height()),
            );
        }
        let text = profile_text(&layouts, chat.as_ref().map(|chat| &chat.groups));
        store.files.loaded_text(text);
        store.since_check = Duration::ZERO;
        return;
    }
    store.since_check += time.delta();
    if (store.since_check >= SAVE_INTERVAL || exiting) && drag.active.is_none() {
        store.since_check = Duration::ZERO;
        save(
            &mut store,
            &layouts,
            chat.as_ref().map(|chat| &chat.groups),
            real.now(),
        );
    }
}

/// Places the windows the official client placed for a character, where
/// this client has no placement of its own: at the position it saved for
/// this screen size, or else scaled from the largest screen it saved one for.
fn seed(
    layouts: &mut BTreeMap<super::WindowId, Saved>,
    positions: &[eq_client_assets::ui::WindowPosition],
    viewport: Vec2,
) {
    if viewport.min_element() <= 0.0 {
        return;
    }
    for id in super::WindowId::ALL
        .into_iter()
        .chain(super::WindowId::bags())
    {
        let Some(name) = id.section() else {
            continue;
        };
        if layouts.contains_key(&id) || !id.describe().persists {
            continue;
        }
        let saved: Vec<_> = positions
            .iter()
            .filter(|position| position.window.eq_ignore_ascii_case(&name))
            .filter(|position| position.screen.0 > 0 && position.screen.1 > 0)
            .collect();
        let size = |position: &&eq_client_assets::ui::WindowPosition| {
            UVec2::new(position.screen.0, position.screen.1)
        };
        let Some(position) = saved
            .iter()
            .find(|position| size(position).as_vec2() == viewport)
            .or_else(|| {
                saved.iter().max_by_key(|position| {
                    u64::from(position.screen.0) * u64::from(position.screen.1)
                })
            })
        else {
            continue;
        };
        #[allow(clippy::cast_precision_loss, reason = "screen positions are small")]
        let at =
            Vec2::new(position.x as f32, position.y as f32) * viewport / size(position).as_vec2();
        layouts.insert(
            id,
            Saved {
                size: None,
                entity: Entity::PLACEHOLDER,
                edges: [px(at.x), px(at.y), Val::Auto, Val::Auto],
                margin: UiRect::ZERO,
                position_type: PositionType::Absolute,
                minimized: false,
                placed: true,
            },
        );
    }
}

/// Writes the placements to the profile's file when they changed since last time.
fn save(store: &mut Store, layouts: &Layouts, groups: Option<&crate::chat::Groups>, now: Instant) {
    let name = file_name(store.files.profile.as_ref());
    store.files.save(name, profile_text(layouts, groups), now);
}

fn profile_text(layouts: &Layouts, groups: Option<&crate::chat::Groups>) -> String {
    let mut text = encode_placements(&layouts.0, groups);
    if let Some(groups) = groups {
        groups.write(&mut text);
    }
    text
}

/// The shared file, or the profile's own.
fn file_name(profile: Option<&CharacterProfile>) -> String {
    crate::profile_files::name("windows", SHARED, profile)
}

/// One line per window: four edges, four margins, positioning, whether it is
/// minimized, then a tab and the window's name.
#[cfg(test)]
fn encode(layouts: &BTreeMap<super::WindowId, Saved>) -> String {
    encode_placements(layouts, None)
}

fn encode_placements(
    layouts: &BTreeMap<super::WindowId, Saved>,
    groups: Option<&crate::chat::Groups>,
) -> String {
    let mut text = format!("{HEADER}\n");
    for (id, saved) in layouts {
        // Windows left where they open follow the client's defaults instead.
        if !saved.placed
            || !id.describe().persists
            || (matches!(id, super::WindowId::ChatGroup(_))
                && groups
                    .is_some_and(|groups| !groups.contains(*id) || groups.is_conversation(*id)))
        {
            continue;
        }
        let key = id.key();
        let UiRect {
            left,
            right,
            top,
            bottom,
        } = saved.margin;
        let values: Vec<String> = saved
            .edges
            .iter()
            .chain(&[left, right, top, bottom])
            .map(|value| length(*value))
            .collect();
        let position = if saved.position_type == PositionType::Absolute {
            "absolute"
        } else {
            "relative"
        };
        let state = if saved.minimized { "minimized" } else { "open" };
        let size = saved.size.filter(|size| size.valid()).map_or_else(
            || "default".to_owned(),
            |size| {
                format!(
                    "size:{:016x}:{}:{}",
                    size.scope, size.dimensions.x, size.dimensions.y
                )
            },
        );
        let _ = writeln!(
            text,
            "{} {position} {state} {size}\t{key}",
            values.join(" ")
        );
    }
    text
}

/// Reads [`encode`]'s lines, skipping any it cannot understand. A window
/// saved under its old title, before windows had ids, keeps its placement.
fn decode(text: &str) -> BTreeMap<super::WindowId, Saved> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let (fields, key) = line.split_once('\t')?;
            let fields: Vec<&str> = fields.split_whitespace().collect();
            let [l, t, r, b, ml, mr, mt, mb, position, state, rest @ ..] = fields.as_slice() else {
                return None;
            };
            if rest.len() > 1 {
                return None;
            }
            let size = rest.first().and_then(|field| parse_size(field));
            let value = |field: &str| parse_length(field);
            let saved = Saved {
                entity: Entity::PLACEHOLDER,
                edges: [value(l)?, value(t)?, value(r)?, value(b)?],
                margin: UiRect {
                    left: value(ml)?,
                    right: value(mr)?,
                    top: value(mt)?,
                    bottom: value(mb)?,
                },
                position_type: match *position {
                    "absolute" => PositionType::Absolute,
                    "relative" => PositionType::Relative,
                    _ => return None,
                },
                minimized: match *state {
                    "minimized" => true,
                    "open" => false,
                    _ => return None,
                },
                placed: true,
                size,
            };
            Some((super::WindowId::saved_under(key)?, saved))
        })
        .collect()
}

fn parse_size(field: &str) -> Option<super::resize::Size> {
    let mut parts = field.strip_prefix("size:")?.split(':');
    let size = super::resize::Size {
        scope: u64::from_str_radix(parts.next()?, 16).ok()?,
        dimensions: Vec2::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?),
    };
    (parts.next().is_none() && size.valid()).then_some(size)
}

fn length(value: Val) -> String {
    match value {
        Val::Auto => "auto".into(),
        Val::Px(v) => format!("{v}px"),
        Val::Percent(v) => format!("{v}%"),
        Val::Vw(v) => format!("{v}vw"),
        Val::Vh(v) => format!("{v}vh"),
        Val::VMin(v) => format!("{v}vmin"),
        Val::VMax(v) => format!("{v}vmax"),
    }
}

fn parse_length(text: &str) -> Option<Val> {
    if text == "auto" {
        return Some(Val::Auto);
    }
    let number = |suffix: &str| {
        text.strip_suffix(suffix)?
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
    };
    // Longer suffixes first, so "vmin" is not read as a number ending in "min".
    number("vmin")
        .map(Val::VMin)
        .or_else(|| number("vmax").map(Val::VMax))
        .or_else(|| number("px").map(Val::Px))
        .or_else(|| number("vw").map(Val::Vw))
        .or_else(|| number("vh").map(Val::Vh))
        .or_else(|| number("%").map(Val::Percent))
}

#[cfg(test)]
mod tests;

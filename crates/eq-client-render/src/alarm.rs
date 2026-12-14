//! The Alarm window, as the Titanium program shows it (read eq-ka8): at the
//! first world entry of each run of the program, while the character's
//! Show Alarm Window option is on, it asks after how long to warn the
//! player.
//!
//! - Set Time reads its hours and minutes boxes as whole numbers (a
//!   negative one counts as 0, and 60 minutes or more carry into the
//!   hours), arms the alarm that many real minutes from now, keeps the
//!   option off when "Do not show this window again." is checked and on
//!   otherwise, and closes.
//! - Skip keeps the option the same way and closes, arming nothing.
//! - When the time passes the quest chime plays (sound 141, `EndQuest.WAV`)
//!   and a box with only an OK button says eqstr 6685, "Your session (%1
//!   hours and %2 minutes) has ended."; nothing is said in the chat, and
//!   the alarm is disarmed.
//!
//! The program keeps the option as `ShowAlarmWindow` in `[Defaults]` of
//! `eqclient.ini`; this client starts from that and keeps it per character,
//! never writing the installation's file. There is no `/alarm`: the window
//! offers itself only once a run, not on zoning nor after another
//! character enters. `/played` tells the time this run has lasted and,
//! while the alarm is armed, the time left ([`crate::whereabouts`]).
use crate::keys::Holder;
use crate::{
    keys::{Typing, search},
    online::OnlineState,
    options::OptionsState,
    windows::{Shown, Stack, WindowId},
};
use bevy::{
    clipboard::{Clipboard, ClipboardRead},
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};
use eq_client_core::options::Toggle;
use std::time::{Duration, Instant};

const WINDOW: WindowId = WindowId::Alarm;
/// The most characters a time box takes, which keeps its number in range.
const LONGEST: usize = 6;
/// The quest chime, by its number in the installation's numbers file.
const CHIME: u32 = 141;
/// "Your session (%1 hours and %2 minutes) has ended."
const ENDED: u32 = 6685;
/// This client's words for it, where the installation lacks the line.
const ENDED_WORDS: &str = "Your session (%1 hours and %2 minutes) has ended.";

/// One of the window's two time boxes.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    /// `ALRW_HoursEditbox`.
    Hours,
    /// `ALRW_MinutesEditbox`.
    Minutes,
}

impl Field {
    /// The box a skin's edit box is, by its screen ID.
    pub(crate) fn of(owner: WindowId, id: Option<&str>) -> Option<Self> {
        match (owner, id) {
            (WINDOW, Some("ALRW_HoursEditbox")) => Some(Self::Hours),
            (WINDOW, Some("ALRW_MinutesEditbox")) => Some(Self::Minutes),
            _ => None,
        }
    }
}

/// The words shown in a time box.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Words(pub(crate) Field);

/// A button of the skin's Alarm window (`EQUI_AlarmWnd.xml`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    /// "Do not show this window again."
    NeverAgain,
    /// Skip: closes the window, arming nothing.
    Skip,
    /// Set Time: arms the alarm and closes the window.
    SetTime,
}

impl Control {
    /// The control a skin's button is, by its screen ID.
    pub(crate) fn of(id: &str) -> Option<Self> {
        Some(match id {
            "ALRW_NeverShowAgainCheckbox" => Self::NeverAgain,
            "ALRW_CancelButton" => Self::Skip,
            "ALRW_OkButton" => Self::SetTime,
            _ => return None,
        })
    }
}

/// The alarm and its window.
#[derive(Resource, Debug)]
pub(crate) struct Alarm {
    /// When this run of the program started, which `/played`'s "This
    /// session" counts from.
    launched: Instant,
    /// When the alarm goes off, with the hours and minutes it was set for.
    armed: Option<(Instant, u64, u64)>,
    /// Whether the window was offered this run, at the first world entry.
    offered: bool,
    /// The hours box's words.
    hours: String,
    /// The minutes box's words.
    minutes: String,
    /// Whether "Do not show this window again." is checked.
    never: bool,
    /// The box that has the keyboard.
    focus: Option<Field>,
}

impl Default for Alarm {
    fn default() -> Self {
        Self::launched_at(Instant::now())
    }
}

impl Alarm {
    /// A run of the program that started at `launched`.
    pub(crate) fn launched_at(launched: Instant) -> Self {
        Self {
            launched,
            armed: None,
            offered: false,
            hours: "0".to_owned(),
            minutes: "0".to_owned(),
            never: false,
            focus: None,
        }
    }

    /// How long this run has lasted at `now`.
    pub(crate) fn session(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.launched)
    }

    /// How long until the alarm goes off at `now`, while it is armed.
    pub(crate) fn left(&self, now: Instant) -> Option<Duration> {
        self.armed.map(|(at, ..)| at.saturating_duration_since(now))
    }

    /// Whether a button shows as checked: only the "do not show" box.
    pub(crate) fn checked(&self, control: Control) -> Option<bool> {
        (control == Control::NeverAgain).then_some(self.never)
    }

    /// The words of a time box.
    fn words(&self, field: Field) -> &str {
        match field {
            Field::Hours => &self.hours,
            Field::Minutes => &self.minutes,
        }
    }

    /// Set Time: arms the alarm from the boxes, at `now`.
    fn set(&mut self, now: Instant) {
        let (hours, minutes) = normalized(whole(&self.hours), whole(&self.minutes));
        let after = Duration::from_secs((hours * 60 + minutes) * 60);
        self.armed = Some((now + after, hours, minutes));
    }

    /// The hours and minutes the alarm was set for, when it goes off at
    /// `now`, disarming it.
    fn ring(&mut self, now: Instant) -> Option<(u64, u64)> {
        let (at, hours, minutes) = self.armed?;
        (now >= at).then(|| {
            self.armed = None;
            (hours, minutes)
        })
    }
}

/// A box's words as a whole number, as the program reads them with `%d`:
/// leading blanks, a sign and the digits up to the first other character;
/// a negative number or none counts as 0.
fn whole(words: &str) -> u64 {
    let words = words.trim_start();
    let (negative, digits) = match words.as_bytes().first() {
        Some(b'-') => (true, &words[1..]),
        Some(b'+') => (false, &words[1..]),
        _ => (false, words),
    };
    let number = digits
        .bytes()
        .take_while(u8::is_ascii_digit)
        .fold(0_u64, |number, digit| {
            number
                .saturating_mul(10)
                .saturating_add(u64::from(digit - b'0'))
        });
    if negative { 0 } else { number }
}

/// The hours and minutes with 60 minutes or more carried into the hours.
const fn normalized(hours: u64, minutes: u64) -> (u64, u64) {
    (hours.saturating_add(minutes / 60), minutes % 60)
}

/// Offers the window at the first world entry of the run, while the
/// character's option is on; closes it on leaving the world.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn offer(
    mut alarm: ResMut<Alarm>,
    online: Res<OnlineState>,
    options: Res<OptionsState>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
) {
    let world = online.world();
    if !online.in_world() {
        alarm.focus = None;
        if shown.is_open(WINDOW) {
            shown.close(WINDOW);
        }
        return;
    }
    if std::mem::replace(&mut alarm.offered, true) {
        return;
    }
    // The character's own options, which may load later in this frame.
    let playing = crate::profile_files::playing(world);
    if options.of(playing.as_ref()).get(Toggle::ShowAlarmWindow) {
        shown.open(WINDOW);
        stack.raise(WINDOW);
    }
}

/// Skip and Set Time keep the option, as the box says, and close the
/// window; Set Time arms the alarm too. The box toggles.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn buttons(
    clicks: crate::clicks::Clicks<Control>,
    mut alarm: ResMut<Alarm>,
    mut options: ResMut<OptionsState>,
    mut shown: ResMut<Shown>,
    real: crate::real_clock::RealClock,
) {
    for control in clicks.iter() {
        match control {
            Control::NeverAgain => alarm.never = !alarm.never,
            Control::Skip | Control::SetTime => {
                if *control == Control::SetTime {
                    alarm.set(real.now());
                }
                options.options.set(Toggle::ShowAlarmWindow, !alarm.never);
                alarm.focus = None;
                shown.close(WINDOW);
            }
        }
    }
}

/// Plays the chime and shows the notice when the alarm goes off.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn ring(
    mut alarm: ResMut<Alarm>,
    mut asked: ResMut<crate::confirm::Asked>,
    mut sounds: Option<ResMut<crate::sounds::Sounds>>,
    messages: Option<Res<crate::hud::messages::Messages>>,
    real: crate::real_clock::RealClock,
) {
    let Some((hours, minutes)) = alarm.ring(real.now()) else {
        return;
    };
    if let Some(sounds) = sounds.as_deref_mut() {
        sounds.play_number(CHIME, None);
    }
    let arguments = [hours.to_string(), minutes.to_string()];
    let words = messages
        .as_deref()
        .and_then(|messages| messages.formatted(ENDED, &arguments))
        .unwrap_or_else(|| {
            ENDED_WORDS
                .replace("%1", &arguments[0])
                .replace("%2", &arguments[1])
        });
    asked.notify(words);
}

/// A click in a time box gives it the keyboard; a click anywhere else takes
/// it back.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn focus(
    mouse: Res<ButtonInput<MouseButton>>,
    boxes: Query<(&Field, &Interaction)>,
    shown: Res<Shown>,
    mut alarm: ResMut<Alarm>,
    mut typing: ResMut<Typing>,
) {
    if !shown.displayed(WINDOW) {
        alarm.focus = None;
    } else if mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        alarm.focus = boxes
            .iter()
            .find(|(_, interaction)| **interaction == Interaction::Pressed)
            .map(|(field, _)| *field);
    }
    typing.set(Holder::Alarm, alarm.focus.is_some());
    if typing.has(Holder::Alarm) {
        typing.composing = false;
        typing.set(Holder::Quantity, false);
        typing.set(Holder::MapSearch, false);
    }
}

/// Typing in the time box that has the keyboard; Enter or Escape gives it
/// back.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn keyboard(
    mut events: MessageReader<KeyboardInput>,
    mut alarm: ResMut<Alarm>,
    mut typing: ResMut<Typing>,
    keys: Res<ButtonInput<Key>>,
    clipboard: Option<ResMut<Clipboard>>,
    mut paste: Local<Option<ClipboardRead>>,
) {
    let alarm = &mut *alarm;
    let words = match alarm.focus {
        Some(Field::Hours) => &mut alarm.hours,
        Some(Field::Minutes) => &mut alarm.minutes,
        None => {
            events.clear();
            *paste = None;
            return;
        }
    };
    let typed: Vec<_> = events
        .read_with_id()
        .filter(|(_, id)| !typing.spell_search_captured(*id))
        .map(|(event, _)| event.clone())
        .collect();
    if let Some(finish) = search::edit_up_to(
        words,
        LONGEST,
        &typed,
        &keys,
        clipboard.map(ResMut::into_inner),
        &mut paste,
    ) {
        alarm.focus = None;
        typing.escape_consumed |= finish == search::Finish::Escape;
    }
}

/// The time boxes' words, with a caret in the one that has the keyboard.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn show(alarm: Res<Alarm>, mut words: Query<(&Words, &mut Text)>) {
    for (Words(field), mut text) in &mut words {
        let mut wanted = alarm.words(*field).to_owned();
        if alarm.focus == Some(*field) {
            wanted.push('|');
        }
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
}

/// Registers the alarm, counting this run from now.
pub(crate) fn install(app: &mut App) {
    app.init_resource::<Alarm>()
        .add_systems(
            Update,
            focus
                .in_set(crate::Stage::Typing)
                .before(crate::chat::input),
        )
        .add_systems(
            Update,
            keyboard
                .in_set(crate::Stage::Typing)
                .after(crate::chat::input),
        )
        .add_systems(
            Update,
            (offer, buttons, ring).chain().in_set(crate::Slot::Buttons),
        )
        .add_systems(Update, show.in_set(crate::Slot::Fill));
}

/// How the Alarm window binds its skin's buttons.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn text_box(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        boxed: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if let Some(field) = Field::of(owner, id) {
            boxed.insert((Button, field));
        }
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

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        Control::of(id).map(crate::skinned::Bound::carries)
    }
}

#[cfg(test)]
mod tests;

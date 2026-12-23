//! The Tip of the Day window, as the Titanium program shows it (read eq-1dl
//! follow-up 4; `EQUI_TipWnd.xml`, screen `TipWindow`).
//!
//! - It offers itself at the first zone entry after the character list,
//!   not on later zone changes, while the character's Show Tip of the Day
//!   option is on. The program keeps that option as `ShowTOTD` in `[Tips]`;
//!   this client starts from it and keeps it per character, never writing
//!   the installation's file.
//! - It shows one of the installation's tips (`help\tips\totd.txt`), picked
//!   at random. Show Another Tip picks again; with more than five tips the
//!   pick steps past the tip shown and the one before it.
//! - "Don't show any tips" shows the option turned off, and a click turns
//!   it over without closing the window. Close only closes it.
//! - A link in a tip opens the Help window on its page.
//! - The Help window's Reset Tips turns the option back on and shows the
//!   window with a new tip.
//! - Its "Don't show this tip again" box and label and its history are
//!   hidden, as the program hides them on this window.
//!
//! Not built: the program's context tips, the same window's second use,
//! which the program shows the first time a window opens or a thing
//! happens; and its refusal to show any tip in a zone with a certain zone
//! flag (0x1000000, not decoded here).
use crate::{
    help::{Run, Shows},
    online::OnlineState,
    options::OptionsState,
    windows::{Shown, Stack, WindowId},
};
use bevy::prelude::*;
use eq_client_core::options::Toggle;
use std::hash::{BuildHasher, Hasher};

#[cfg(test)]
mod tests;

const WINDOW: WindowId = WindowId::Tips;
/// The longest tip the program keeps, in characters; the rest of a longer
/// one is skipped.
const LONGEST: usize = 10_239;
/// A tip this short or shorter is dropped.
const SHORTEST: usize = 10;
/// With more tips than this, a pick steps past the tips shown last.
const FEW: usize = 5;

/// The tips in the file's text, in its order, each as STML (0x5648d8).
///
/// A line that starts with `###` ends a tip and starts the next; the text
/// before the first one is no tip. A tip is its lines, each ending in a
/// `<BR>`, up to [`LONGEST`] characters; one of [`SHORTEST`] characters or
/// fewer, its breaks counted, is dropped.
pub(crate) fn parse(text: &str) -> Vec<String> {
    let mut tips = Vec::new();
    let mut tip: Option<String> = None;
    let mut full = false;
    let mut finish = |tip: Option<String>| {
        if let Some(tip) = tip.filter(|tip| tip.chars().count() > SHORTEST) {
            tips.push(tip);
        }
    };
    // Read in text mode: a line ends at a line feed, any carriage return
    // before it dropped, and the file's last line end starts no line.
    for line in text.lines() {
        if line.starts_with("###") {
            finish(tip.replace(String::new()));
            full = false;
            continue;
        }
        let Some(tip) = tip.as_mut() else { continue };
        if full {
            continue;
        }
        let added = line.chars().count() + "<BR>".len();
        if tip.chars().count() + added > LONGEST {
            full = true;
            continue;
        }
        tip.push_str(line);
        tip.push_str("<BR>");
    }
    finish(tip);
    tips
}

/// A button of the skin's Tip of the Day window.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(crate::skinned::Stands(control_stands))]
pub(crate) enum Control {
    /// Close: hides the window.
    Close,
    /// Show Another Tip.
    Next,
    /// "Don't show any tips": the option, turned over.
    NoShow,
    /// "Don't show this tip again", which this window hides.
    NoShowThis,
}

/// Its box is checked while no tips show.
fn control_stands(world: &World, button: Entity) -> crate::skinned::Standing {
    let on = world.get::<Control>(button) == Some(&Control::NoShow)
        && !world
            .resource::<OptionsState>()
            .options
            .get(Toggle::ShowTipOfTheDay);
    crate::skinned::Standing::on(on)
}

impl Control {
    /// The control a skin's button is, by its screen ID.
    pub(crate) fn of(id: &str) -> Option<Self> {
        Some(match id {
            "CloseButton" => Self::Close,
            "NextTipButton" => Self::Next,
            "NoShowButton" => Self::NoShow,
            "NoShowThisButton" => Self::NoShowThis,
            _ => return None,
        })
    }
}

/// The window's tip text: the tip's runs are drawn as its spans.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Display;

/// The installation's tips and the one shown.
#[derive(Resource, Default, Debug)]
pub(crate) struct Tips {
    /// The tips, once the installation's file was read.
    file: Option<Vec<String>>,
    /// The tip shown, by its place in the file.
    current: Option<usize>,
    /// The tip shown before it.
    previous: Option<usize>,
    /// The tip's runs.
    runs: Vec<Run>,
    /// Bumped with each tip, so the box draws it again.
    revision: u64,
}

impl Shows for Tips {
    fn runs(&self) -> &[Run] {
        &self.runs
    }

    fn revision(&self) -> u64 {
        self.revision
    }
}

impl Tips {
    /// Tips read from a file's text.
    #[cfg(test)]
    pub(crate) fn of(text: &str) -> Self {
        Self {
            file: Some(parse(text)),
            ..Self::default()
        }
    }

    /// Reads the installation's tips the first time they are needed.
    fn load(&mut self, directory: Option<&std::path::Path>) {
        if self.file.is_none()
            && let Some(directory) = directory
        {
            let text = crate::help::read_latin1(directory, &["help", "tips", "totd.txt"]);
            if text.is_none() {
                warn!("No tips: the installation has no help\\tips\\totd.txt");
            }
            self.file = Some(text.as_deref().map(parse).unwrap_or_default());
        }
    }

    /// The tip shown, by its place in the file.
    #[cfg(test)]
    pub(crate) const fn current(&self) -> Option<usize> {
        self.current
    }

    /// Picks the tip to show from a random number (0x5642f7): the number
    /// modulo the count, stepped past the tip shown and the one before it
    /// when there are more than [`FEW`] tips. False when there is none.
    pub(crate) fn pick(&mut self, roll: u64) -> bool {
        let Some(tips) = self.file.as_deref().filter(|tips| !tips.is_empty()) else {
            return false;
        };
        let count = tips.len();
        let mut index = usize::try_from(roll % count as u64).unwrap_or(0);
        if count > FEW {
            while Some(index) == self.current || Some(index) == self.previous {
                index = (index + 1) % count;
            }
        }
        self.previous = self.current;
        self.current = Some(index);
        self.runs = crate::help::parse(&tips[index]);
        self.revision += 1;
        true
    }
}

/// A random number for a pick.
fn roll() -> u64 {
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

/// Shows the window with a new tip, when there is one.
fn show(
    tips: &mut Tips,
    shown: &mut Shown,
    stack: &mut Stack,
    directory: Option<&std::path::Path>,
) {
    tips.load(directory);
    if tips.pick(roll()) {
        shown.open(WINDOW);
        stack.raise(WINDOW);
    }
}

/// Offers the window at the first zone entry after the character list,
/// while the character's option is on.
fn offer(
    online: Res<OnlineState>,
    options: Res<OptionsState>,
    settings: Res<crate::ViewerSettings>,
    mut tips: ResMut<Tips>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
    mut from_list: Local<Option<bool>>,
) {
    let world = online.world();
    // Without a character the player is at the character list (or not yet
    // there); a zone change keeps the character.
    if world.player().is_none() {
        *from_list = Some(true);
        if shown.is_open(WINDOW) {
            shown.close(WINDOW);
        }
        return;
    }
    if !online.in_world() || *from_list != Some(true) {
        return;
    }
    *from_list = Some(false);
    // The character's own options, which may load later in this frame.
    let playing = crate::profile_files::playing(world);
    if options.of(playing.as_ref()).get(Toggle::ShowTipOfTheDay) {
        show(
            &mut tips,
            &mut shown,
            &mut stack,
            settings.0.eq_directory.as_deref(),
        );
    }
}

/// The window's buttons, and the Help window's Reset Tips.
fn buttons(
    (clicks, resets): (
        crate::clicks::Clicks<Control>,
        crate::clicks::Clicks<crate::help::Control>,
    ),
    mut tips: ResMut<Tips>,
    mut options: ResMut<OptionsState>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
    settings: Res<crate::ViewerSettings>,
) {
    let directory = settings.0.eq_directory.as_deref();
    for control in clicks.iter() {
        match control {
            Control::Close => shown.close(WINDOW),
            Control::Next => show(&mut tips, &mut shown, &mut stack, directory),
            Control::NoShow => {
                let on = options.options.get(Toggle::ShowTipOfTheDay);
                options.options.set(Toggle::ShowTipOfTheDay, !on);
            }
            Control::NoShowThis => {}
        }
    }
    if resets
        .iter()
        .any(|control| *control == crate::help::Control::Tips)
    {
        options.options.set(Toggle::ShowTipOfTheDay, true);
        show(&mut tips, &mut shown, &mut stack, directory);
    }
}

/// Registers the window.
pub(crate) fn install(app: &mut App) {
    app.init_resource::<Tips>()
        .add_systems(
            Update,
            (offer, buttons).chain().in_set(crate::Slot::Buttons),
        )
        .add_systems(
            Update,
            crate::help::draw::<Tips, Display>.in_set(crate::Slot::Fill),
        );
}

/// How the Tip of the Day window binds its skin's buttons. It hides its
/// "Don't show this tip again" box, which only the context tips show.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn text_words(
        &self,
        id: Option<&str>,
        _owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if id == Some("Display") {
            words.insert(Display);
        }
    }

    /// The window hides its history, which only the context tips show
    /// (read eq-1dl follow-up 4).
    fn leaves_out_list(&self, id: &str) -> bool {
        id == "History"
    }

    /// The window hides its "Don't show this tip again" label with its
    /// box (read eq-1dl follow-up 4).
    fn leaves_out_label(&self, name: &str) -> bool {
        name == "TIP_NoShowThisLabel"
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        let control = Control::of(id)?;
        let bound = crate::skinned::Bound::carries(control);
        Some(if control == Control::NoShowThis {
            bound.and(Visibility::Hidden)
        } else {
            bound
        })
    }
}

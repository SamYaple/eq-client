//! The Help window's Quick Help page, as the Titanium program shows it
//! (read eq-1dl). Its help is not a window of its own: it is the first tab
//! of the Help/Customer Service window (`EQUI_TicketWindow.xml`, screen
//! `TicketWindow`).
//!
//! - The selector's Help button toggles the window. Opening it shows
//!   `help\help.html` on its first tab.
//! - The pages are STML. A link loads its page in the same box, and Back
//!   steps back through the pages read. Contents loads `help.html` again.
//! - The title label stays blank, because the program never sets it.
//! - The other three tabs are the server's petition pages, which the
//!   program only offers when the server asks for them; here they are
//!   drawn; petition commands can toggle this window, selecting Knowledge Base
//!   or Open Tickets on opening. Ticket management requests are not implemented here.
//! - Reset Tips turns the tips back on and shows the Tip of the Day window
//!   ([`crate::tips`]).
//! - A link in a tip opens this window on its page.
//!
//! The pages use `<br>`, `<c "#RRGGBB">` colours, `<a href="file:///help/
//! page.html">` links and the context tips' `<a WndNotify="1000,
//! page.html">`. Any other tag the pages carry, such as a `<name>` in a
//! command's syntax, is shown as text.
use crate::windows::{Shown, Stack, WindowId};
use bevy::prelude::*;
use eq_client_state::{ask, asks::Asks};
use std::path::Path;

const WINDOW: WindowId = WindowId::Help;
/// The contents page, which the window opens on.
const CONTENTS: &str = "help.html";
/// The page text's colour where no `<c>` sets one, as an STML box starts.
const INK: [u8; 3] = [255, 255, 255];

ask!(PetitionAction, Waits, ZoneEntered, AnyWorld);

/// Petition commands share a window, with different opening pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PetitionAction {
    /// `/petition` opens Knowledge Base or closes the window, ignoring words.
    /// This is the service entry point, not a ticket submission.
    PetitionEntry,
    View,
    Delete,
}

/// Named pages, resolved against the skin rather than its authored tab order.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum TicketTab {
    Help,
    KnowledgeBase,
    NewTicket,
    OpenTickets,
}

impl TicketTab {
    const fn name(self) -> &'static str {
        match self {
            Self::Help => "HelpPage",
            Self::KnowledgeBase => "KnowledgeBasePage",
            Self::NewTicket => "NewTicketPage",
            Self::OpenTickets => "OpenTicketsPage",
        }
    }

    fn of(name: &str) -> Option<Self> {
        match name {
            "HelpPage" => Some(Self::Help),
            "KnowledgeBasePage" => Some(Self::KnowledgeBase),
            "NewTicketPage" => Some(Self::NewTicket),
            "OpenTicketsPage" => Some(Self::OpenTickets),
            _ => None,
        }
    }
}

/// The program removes these three named service pages in text mode. Keep
/// ordinary Help and any unrelated custom page; do not guess management actions.
fn text_mode_screen(screen: &mut eq_client_assets::sidl::Screen) {
    for (_, element) in &mut screen.pieces {
        if let eq_client_assets::sidl::Element::Tabs(tabs) = element {
            tabs.pages
                .retain(|page| matches!(TicketTab::of(&page.name), None | Some(TicketTab::Help)));
        }
    }
}

type TicketInputs<'w> = (ResMut<'w, Asks>, ResMut<'w, crate::skinned::Tabs>);

/// Adds text to the last run when it has the same look, else as a run.
fn push(runs: &mut Vec<Run>, text: &str, color: [u8; 3], link: Option<&String>) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = runs.last_mut()
        && last.color == color
        && last.link.as_ref() == link
    {
        last.text.push_str(text);
    } else {
        runs.push(Run {
            text: text.to_owned(),
            color,
            link: link.cloned(),
        });
    }
}

/// A run of a page's text in one colour, maybe a link to another page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) text: String,
    pub(crate) color: [u8; 3],
    /// The page it links to, by its file name in the help folder.
    pub(crate) link: Option<String>,
}

/// A page's runs, read from its STML.
pub(crate) fn parse(markup: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut colors = vec![INK];
    let mut link: Option<String> = None;
    let mut in_title = false;
    let mut rest = markup;
    while !rest.is_empty() {
        let (text, tag) = match rest.find('<') {
            Some(start) => {
                let end = rest[start..].find('>').map(|end| start + end + 1);
                match end {
                    Some(end) => (&rest[..start], Some(&rest[start..end])),
                    None => (rest, None),
                }
            }
            None => (rest, None),
        };
        rest = &rest[text.len() + tag.map_or(0, str::len)..];
        if !in_title {
            let color = *colors.last().unwrap_or(&INK);
            push(&mut runs, &entities(&collapse(text)), color, link.as_ref());
        }
        let Some(tag) = tag else { continue };
        let inner = tag[1..tag.len() - 1].trim();
        let (name, attributes) = inner
            .split_once(char::is_whitespace)
            .map_or((inner, ""), |(name, rest)| (name, rest.trim()));
        match name.to_ascii_lowercase().as_str() {
            "br" => {
                let color = *colors.last().unwrap_or(&INK);
                push(&mut runs, "\n", color, link.as_ref());
            }
            "p" => {
                let color = *colors.last().unwrap_or(&INK);
                push(&mut runs, "\n\n", color, link.as_ref());
            }
            "c" => colors.push(color_of(attributes).unwrap_or(*colors.last().unwrap_or(&INK))),
            "/c" => {
                if colors.len() > 1 {
                    colors.pop();
                }
            }
            "a" => link = target(attributes),
            "/a" => link = None,
            "title" => in_title = true,
            "/title" => in_title = false,
            "html" | "/html" | "head" | "/head" | "body" | "/body" | "b" | "/b" | "/p" => {}
            // A placeholder such as `<name>` in a command's syntax.
            _ => {
                let color = *colors.last().unwrap_or(&INK);
                push(&mut runs, tag, color, link.as_ref());
            }
        }
    }
    for run in &mut runs {
        // Each line starts where its text starts, as a break leaves it.
        run.text = run.text.replace("\n ", "\n").replace(NBSP, " ");
    }
    runs
}

/// A non-breaking space, kept apart from blanks until lines are set.
const NBSP: char = '\u{a0}';

/// A text's named entities as their characters, as the dialogs' STML reads
/// them; `&nbsp;` is a space that is neither collapsed nor trimmed. Any
/// other `&` stays as written.
fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let named = after.find(';').and_then(|end| {
            let c = match after[..end].to_ascii_lowercase().as_str() {
                "nbsp" => NBSP,
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => return None,
            };
            Some((c, end + 1))
        });
        if let Some((c, length)) = named {
            out.push(c);
            rest = &after[length..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// A text's runs of blanks and line ends as one space each, as in any STML.
fn collapse(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    let mut blank = false;
    for c in text.chars() {
        if c.is_whitespace() {
            if !blank {
                collapsed.push(' ');
            }
            blank = true;
        } else {
            collapsed.push(c);
            blank = false;
        }
    }
    collapsed
}

/// The colour of a `<c "#RRGGBB">` or `<c #RRGGBB>`.
fn color_of(attributes: &str) -> Option<[u8; 3]> {
    let hex = attributes.trim().trim_matches('"').strip_prefix('#')?;
    let value = u32::from_str_radix(hex.get(..6)?, 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    Some([r, g, b])
}

/// The page a link names: `href="file:///help/page.html"`, or the context
/// tips' `WndNotify="1000,page.html"`.
fn target(attributes: &str) -> Option<String> {
    let (key, value) = attributes.split_once('=')?;
    let value = value.trim().trim_matches('"');
    let page = if key.trim().eq_ignore_ascii_case("href") {
        value.rsplit('/').next()?
    } else if key.trim().eq_ignore_ascii_case("wndnotify") {
        value.split_once(',')?.1.trim()
    } else {
        return None;
    };
    (!page.is_empty()).then(|| page.to_owned())
}

/// The pages read and the one shown.
#[derive(Resource, Default, Debug)]
pub(crate) struct Help {
    /// The page shown, by its file name.
    page: Option<String>,
    /// Its runs.
    runs: Vec<Run>,
    /// The pages read before it, the last most recent.
    history: Vec<String>,
    /// The page the window last opened on, which Contents loads again.
    home: Option<String>,
    /// Bumped with each page, so the box draws it again.
    revision: u64,
}

/// The most pages Back keeps. The program keeps every page loaded until
/// the window is built again (read eq-1dl follow-up 5); this client keeps
/// the latest ones.
const KEPT: usize = 1024;

/// What an STML box shows: its runs, and a number that changes with them.
pub(crate) trait Shows: Resource {
    fn runs(&self) -> &[Run];
    fn revision(&self) -> u64;
}

impl Shows for Help {
    fn runs(&self) -> &[Run] {
        &self.runs
    }

    fn revision(&self) -> u64 {
        self.revision
    }
}

impl Help {
    /// Loads a page from the help folder under `directory`, keeping the one
    /// shown for Back. A page the folder lacks changes nothing.
    fn go(&mut self, page: &str, directory: Option<&Path>) {
        let Some(markup) = directory.and_then(|directory| read_page(directory, page)) else {
            warn!(page, "No such help page");
            return;
        };
        if let Some(shown) = self.page.take() {
            if self.history.len() == KEPT {
                self.history.remove(0);
            }
            self.history.push(shown);
        }
        self.show(page.to_owned(), &markup);
    }

    /// Back: the page read before this one.
    fn back(&mut self, directory: Option<&Path>) {
        while let Some(page) = self.history.pop() {
            if let Some(markup) = directory.and_then(|directory| read_page(directory, &page)) {
                self.show(page, &markup);
                return;
            }
        }
    }

    fn show(&mut self, page: String, markup: &str) {
        self.page = Some(page);
        self.runs = parse(markup);
        self.revision += 1;
    }
}

/// A page from the installation's help folder, its name matched as
/// Windows matches it, whatever its case; its bytes read as Latin-1.
fn read_page(directory: &Path, page: &str) -> Option<String> {
    read_latin1(&directory.join("help"), &[page])
}

/// A file under `folder` by the names of the folders down to it and its
/// own, each matched as Windows matches it, whatever its case; its bytes
/// read as Latin-1.
pub(crate) fn read_latin1(folder: &Path, names: &[&str]) -> Option<String> {
    let mut path = folder.to_path_buf();
    for name in names {
        let entry = std::fs::read_dir(&path).ok()?.flatten().find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(name)
        })?;
        path = entry.path();
    }
    let bytes = std::fs::read(path).ok()?;
    Some(bytes.iter().map(|&byte| char::from(byte)).collect())
}

/// A button of the window's Quick Help page.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    /// `HPBackButton`.
    Back,
    /// `HPContents`.
    Contents,
    /// `HPTipsButton`: Reset Tips.
    Tips,
}

impl Control {
    /// The control a skin's button is, by its screen ID.
    pub(crate) fn of(id: &str) -> Option<Self> {
        Some(match id {
            "HPBackButton" => Self::Back,
            "HPContents" => Self::Contents,
            "HPTipsButton" => Self::Tips,
            _ => return None,
        })
    }
}

/// The Quick Help page's text: its runs are drawn as its spans.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Page;

/// A span of the page that links to another page.
#[derive(Component, Clone, Debug)]
pub(crate) struct Link(pub(crate) String);

/// Runs the window's pages as the program does (read eq-1dl follow-up 5):
/// each opening loads `help.html` and makes it the page Contents loads; a
/// link in a tip opens the window on its page and makes that the one. Each
/// page loaded goes on the Back history, the one already shown included;
/// the history lasts until the player is back at the character list, where
/// the program builds the window again.
fn follow(
    clicks: crate::clicks::Clicks<Control>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
    (settings, online): (Res<crate::ViewerSettings>, Res<crate::online::OnlineState>),
    mut help: ResMut<Help>,
    (mut clicked, mut opened): (MessageReader<Clicked>, MessageReader<Opened>),
    (mut was_open, mut opening, mut ticket_mode): (
        Local<bool>,
        Local<Option<String>>,
        Local<Option<bool>>,
    ),
    (mut asks, mut chosen): TicketInputs,
) {
    if online.world().player().is_none() && (help.page.is_some() || help.home.is_some()) {
        *help = Help::default();
    }
    let directory = settings.0.eq_directory.as_deref();
    // Input precedes frame construction. Resolve the name when the skin
    // has built the current frame, even on the first open after a close.
    let mut choose = |wanted: TicketTab| chosen.request(WINDOW, wanted.name());
    let mode = online.world().petition_form() == eq_client_core::reports::PetitionForm::Window;
    if *ticket_mode != Some(mode) {
        choose(TicketTab::Help);
        *ticket_mode = Some(mode);
    }
    let mut ticket_opened = false;
    for action in asks.take_all::<PetitionAction>() {
        if shown.displayed(WINDOW) {
            shown.close(WINDOW);
        } else {
            shown.open(WINDOW);
            stack.raise(WINDOW);
            ticket_opened = true;
            match action {
                PetitionAction::PetitionEntry => choose(TicketTab::KnowledgeBase),
                PetitionAction::View => choose(TicketTab::OpenTickets),
                PetitionAction::Delete => {}
            }
        }
    }
    let open = shown.displayed(WINDOW);
    if let Some(Opened(page)) = opened.read().last() {
        choose(TicketTab::Help);
        if open {
            help.home = Some(page.clone());
            help.go(page, directory);
        } else {
            *opening = Some(page.clone());
            shown.open(WINDOW);
            stack.raise(WINDOW);
        }
    }
    if open && !*was_open {
        if !ticket_opened {
            choose(TicketTab::Help);
        }
        let page = opening.take().unwrap_or_else(|| CONTENTS.to_owned());
        help.go(&page, directory);
        help.home = Some(page);
    }
    *was_open = open;
    if !open {
        clicked.clear();
        return;
    }
    for control in clicks.iter() {
        match control {
            Control::Back => help.back(directory),
            Control::Contents => {
                let home = help.home.clone();
                help.go(home.as_deref().unwrap_or(CONTENTS), directory);
            }
            // The Tip of the Day window answers it.
            Control::Tips => {}
        }
    }
    for Clicked(page) in clicked.read() {
        help.go(page, directory);
    }
}

/// A link clicked in the page, naming the page it loads.
#[derive(Message, Clone, Debug)]
pub(crate) struct Clicked(pub(crate) String);

impl From<String> for Clicked {
    fn from(page: String) -> Self {
        Self(page)
    }
}

/// A link clicked in a tip, naming the page the window opens on.
#[derive(Message, Clone, Debug)]
pub(crate) struct Opened(pub(crate) String);

impl From<String> for Opened {
    fn from(page: String) -> Self {
        Self(page)
    }
}

/// A box's text entities, with the font its spans take.
type Pages<'w, 's, P> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Text,
        Option<&'static TextFont>,
        Option<&'static Children>,
    ),
    With<P>,
>;

/// Draws what `R` shows as the spans of the text marked `P`, the links
/// underlined.
pub(crate) fn draw<R: Shows, P: Component>(
    mut commands: Commands,
    help: Res<R>,
    mut pages: Pages<P>,
    mut drawn: Local<Option<u64>>,
    added: Query<(), Added<P>>,
) {
    if *drawn == Some(help.revision()) && added.is_empty() {
        return;
    }
    *drawn = Some(help.revision());
    for (entity, mut text, font, children) in &mut pages {
        text.0.clear();
        if let Some(children) = children {
            for child in children {
                commands.entity(*child).despawn();
            }
        }
        let font = font.cloned().unwrap_or_default();
        commands.entity(entity).with_children(|spans| {
            for run in help.runs() {
                let [r, g, b] = run.color;
                let mut span = spans.spawn((
                    TextSpan::new(run.text.clone()),
                    font.clone(),
                    TextColor(Color::srgb_u8(r, g, b)),
                ));
                if let Some(page) = &run.link {
                    span.insert((Link(page.clone()), bevy::text::Underline));
                }
            }
        });
    }
}

/// A left click on a link's text in the box marked `P` loads its page: the
/// click is matched to the shaped text's runs, each wrapped part of a link
/// included.
#[allow(clippy::type_complexity)]
pub(crate) fn click<P: Component, M: Message + From<String>>(
    mouse: Res<ButtonInput<MouseButton>>,
    pointer: crate::windows::pointer::Pointer,
    pages: Query<
        (
            Entity,
            &UiGlobalTransform,
            &ComputedNode,
            &bevy::text::TextLayoutInfo,
            &bevy::text::ComputedTextBlock,
            &InheritedVisibility,
            Option<&bevy::ui::CalculatedClip>,
        ),
        With<P>,
    >,
    links: Query<&Link>,
    mut clicked: MessageWriter<M>,
    ui: crate::windows::pointer::PointerUi,
) {
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(cursor) = pointer.point().map(|point| point.at) else {
        return;
    };
    // Only the window in front of the pointer takes the click.
    let Some(front) = ui.top_at(cursor) else {
        return;
    };
    for (page, transform, node, layout, block, visible, clip) in &pages {
        if !visible.get()
            || node.is_empty()
            || clip.is_some_and(|c| !c.contains_point(cursor))
            || !ui.descends_from(page, front)
        {
            continue;
        }
        let Some(inverse) = transform.try_inverse() else {
            continue;
        };
        let point = inverse.transform_point2(cursor) - node.content_box().min;
        let hit = layout
            .run_geometry
            .iter()
            .filter(|run| run.bounds.contains(point))
            .find_map(|run| {
                links
                    .get(block.entities().get(run.section_index as usize)?.entity)
                    .ok()
            });
        if let Some(Link(page)) = hit {
            clicked.write(M::from(page.clone()));
            return;
        }
    }
}

/// Registers the Quick Help page.
pub(crate) fn install(app: &mut App) {
    app.init_resource::<Help>()
        .init_resource::<crate::skinned::Tabs>()
        .add_message::<Clicked>()
        .add_message::<Opened>()
        .add_systems(
            Update,
            (
                click::<Page, Clicked>,
                click::<crate::tips::Display, Opened>,
                follow,
            )
                .chain()
                .in_set(crate::Slot::Buttons),
        )
        .add_systems(Update, draw::<Help, Page>.in_set(crate::Slot::Fill));
}

/// How the Help window binds its skin's buttons.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn tabs(&self) -> Option<crate::skinned::TabRules> {
        Some(crate::skinned::TabRules::default())
    }

    /// Whether petitions are written in the window, as the server says.
    fn form(&self, world: Option<&eq_client_core::world::ClientWorld>) -> Option<bool> {
        Some(world.is_some_and(|world| {
            world.petition_form() == eq_client_core::reports::PetitionForm::Window
        }))
    }

    fn take_form(&self, in_window: bool, screen: &mut eq_client_assets::sidl::Screen) {
        if !in_window {
            text_mode_screen(screen);
        }
    }

    fn page(
        &self,
        page: &eq_client_assets::sidl::Page,
        viewport: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if let Some(page) = TicketTab::of(&page.name) {
            viewport.insert(page);
        }
    }

    fn text_words(
        &self,
        id: Option<&str>,
        _owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if id == Some("HPDisplay") {
            words.insert(Page);
        }
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        Control::of(id).map(crate::skinned::Bound::carries)
    }
}

#[cfg(test)]
mod tests;

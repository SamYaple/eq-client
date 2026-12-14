//! The Story window, as the Titanium program shows it (read eq-fdr): the
//! installation's storyline articles, `storyline\story*.txt`, newest first.
//!
//! - Each row shows the file's modified time as `ctime()` writes it and the
//!   article's title, its first line. Choosing a row shows the whole file
//!   in the Display box, the title included, as STML (the files use only
//!   `<br>`).
//! - The program remembers the newest article read (`LastRead`). When the
//!   window opens it chooses the oldest article newer than that, so each
//!   opening moves on to the next unread one; with none unread nothing is
//!   chosen. Choosing an article newer than `LastRead` moves it forward;
//!   it never moves back.
//! - "Automatically display when new item exists." opens the window when
//!   the UI is built at a world entry while an article is unread. The
//!   program also asks for the character's profile value at +0x11a4 to be
//!   above 1, taken here as their level (inferred).
//! - At that same world entry, while any article is unread, the chat says
//!   eqstr 3187 in colour 0xf, whatever the box says.
//!
//! The program keeps `LastRead` and `Automatic` in `[News]` of
//! `eqclient.ini` for the whole installation. This client starts from those
//! and keeps its own copy in its settings directory (`news.txt`), never
//! writing the installation's file. Its UI is not rebuilt by `/loadskin`,
//! so only a world entry checks for unread articles.
use crate::{
    online::OnlineState,
    profile_files::Store,
    windows::{Shown, Stack, WindowId},
};
use bevy::prelude::*;
use std::path::Path;

const WINDOW: WindowId = WindowId::Story;
/// The longest title the program keeps from an article's first line.
const LONGEST_TITLE: usize = 2047;
/// The file this client keeps `LastRead` and `Automatic` in.
const NEWS_FILE: &str = "news.txt";
/// "You have unread story-line article(s)..." (eqstr 3187), colour 0xf.
const UNREAD: u32 = 3187;
const UNREAD_COLOUR: u32 = 0xf;
const UNREAD_WORDS: &str = "You have unread story-line article(s). Press Alt-N to read them.";

/// One article.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Article {
    /// Its file's name in the storyline folder.
    file: String,
    /// Its first line.
    title: String,
    /// When its file was last changed, in seconds since 1970.
    modified: i64,
}

/// What the program keeps in `[News]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct News {
    /// The newest article read, by its file's time.
    pub(crate) last_read: i64,
    /// Whether the window opens itself for an unread article.
    pub(crate) automatic: bool,
}

impl Default for News {
    fn default() -> Self {
        // The program's defaults when the keys are missing (inferred: none
        // read, and nothing counts as read).
        Self {
            last_read: 0,
            automatic: true,
        }
    }
}

impl News {
    /// The text `news.txt` keeps.
    fn text(self) -> String {
        format!(
            "last_read = {:08X}\nautomatic = {}\n",
            self.last_read,
            u8::from(self.automatic)
        )
    }

    /// `news.txt`'s text, over `self` for what it lacks.
    fn read(mut self, text: &str) -> Self {
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "last_read" => {
                    if let Ok(time) = i64::from_str_radix(value, 16) {
                        self.last_read = time;
                    }
                }
                "automatic" => self.automatic = value != "0",
                _ => {}
            }
        }
        self
    }
}

/// The articles, the one chosen, and what is kept of them.
#[derive(Resource, Default)]
pub(crate) struct Stories {
    /// The installation's articles, newest first, once read.
    articles: Option<Vec<Article>>,
    /// The row chosen.
    chosen: Option<usize>,
    /// The chosen article's text, as the Display box shows it.
    shown: String,
    news: News,
    store: Store,
    /// Bumped whenever the rows change look, so the list redraws.
    revision: u64,
}

impl Stories {
    /// The time of the newest article, if there is one.
    fn newest(&self) -> Option<i64> {
        self.articles
            .as_ref()
            .and_then(|articles| articles.iter().map(|article| article.modified).max())
    }

    /// Whether an article is newer than the newest read.
    pub(crate) fn unread(&self) -> bool {
        self.newest()
            .is_some_and(|newest| self.news.last_read < newest)
    }

    /// Whether the window's checkbox is on.
    pub(crate) const fn automatic(&self) -> bool {
        self.news.automatic
    }

    /// The row the window chooses when it opens: the oldest article newer
    /// than the newest read.
    fn first_unread(&self) -> Option<usize> {
        let last_read = self.news.last_read;
        self.articles
            .as_ref()?
            .iter()
            .enumerate()
            .filter(|(_, article)| article.modified > last_read)
            .min_by_key(|(_, article)| article.modified)
            .map(|(index, _)| index)
    }

    /// Chooses a row, or none, reading its article with `read`; an article
    /// newer than the newest read becomes it.
    fn choose(&mut self, row: Option<usize>, read: impl Fn(&str) -> Option<String>) {
        self.chosen = row;
        self.revision += 1;
        let article = row.and_then(|row| self.articles.as_ref()?.get(row).cloned());
        self.shown = article
            .as_ref()
            .and_then(|article| read(&article.file))
            .map_or_else(String::new, |text| display(&text));
        if let Some(article) = article
            && article.modified >= self.news.last_read
        {
            self.news.last_read = article.modified;
        }
    }
}

/// An article's text as the STML box shows it: line ends and runs of
/// blanks are one space, as in any STML, and `<br>` breaks the line.
fn display(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if matches!(c, '\r' | '\n') { ' ' } else { c })
        .collect();
    eq_client_core::reading::plain(&flat)
        .split('\n')
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end()
        .to_owned()
}

/// The installation's articles, newest first: each `story*.txt` in its
/// `storyline` folder, by its file's modified time, those of one time in
/// name order.
fn scan(directory: &Path) -> Vec<Article> {
    let Ok(entries) = std::fs::read_dir(directory.join("storyline")) else {
        return Vec::new();
    };
    let mut articles: Vec<Article> = entries
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name().into_string().ok()?;
            let story = file
                .get(..5)
                .is_some_and(|start| start.eq_ignore_ascii_case("story"));
            let text = Path::new(&file)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"));
            if !(story && text) {
                return None;
            }
            let modified = entry
                .metadata()
                .ok()?
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|since| i64::try_from(since.as_secs()).ok())?;
            let text = std::fs::read(entry.path()).ok()?;
            Some(Article {
                title: title(&text),
                file,
                modified,
            })
        })
        .collect();
    articles.sort_by(|a, b| {
        a.file
            .to_ascii_lowercase()
            .cmp(&b.file.to_ascii_lowercase())
    });
    articles.sort_by_key(|article| std::cmp::Reverse(article.modified));
    articles
}

/// An article's title: its first line, as at most 2047 bytes, each byte a
/// character as the program's code page reads them.
fn title(text: &[u8]) -> String {
    text.iter()
        .take_while(|byte| !matches!(byte, b'\r' | b'\n'))
        .take(LONGEST_TITLE)
        .map(|&byte| char::from(byte))
        .collect()
}

/// A file's time as `ctime()` writes it in `zone`, such as "Mon Oct 17
/// 12:32:00 2005".
pub(crate) fn ctime(modified: i64, zone: &jiff::tz::TimeZone) -> String {
    jiff::Timestamp::from_second(modified).map_or_else(
        |_| modified.to_string(),
        |time| {
            time.to_zoned(zone.clone())
                .strftime("%a %b %e %H:%M:%S %Y")
                .to_string()
        },
    )
}

/// Reads the articles and what is kept of them, once the installation and
/// the settings directory are known, and saves `news.txt` when it changed.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn load(
    settings: Res<crate::ViewerSettings>,
    mut stories: ResMut<Stories>,
    real: crate::real_clock::RealClock,
) {
    let stories = &mut *stories;
    stories.store.retry(real.now());
    if !stories.store.loaded {
        stories.store.open(settings.0.settings_directory.as_ref());
        let official = settings.0.official_settings().map(|official| {
            let options = official.options();
            (options.news_last_read, options.news_automatic)
        });
        let mut news = News::default();
        if let Some((last_read, automatic)) = official {
            news.last_read = last_read.map_or(news.last_read, i64::from);
            news.automatic = automatic.unwrap_or(news.automatic);
        }
        stories.news = stories
            .store
            .read(NEWS_FILE)
            .map_or(news, |text| news.read(&text));
        stories.store.loaded_text(stories.news.text());
    }
    if stories.articles.is_none()
        && let Some(directory) = settings.0.eq_directory.as_deref()
    {
        stories.articles = Some(scan(directory));
        stories.revision += 1;
    }
    let text = stories.news.text();
    stories.store.save(NEWS_FILE.to_owned(), text, real.now());
}

/// At each world entry, while an article is unread: says so in the chat,
/// and opens the window when the box is on and the character is past
/// level 1.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn arrive(
    online: Res<OnlineState>,
    stories: Res<Stories>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
    mut chat: ResMut<crate::chat::ChatState>,
    messages: Option<Res<crate::hud::messages::Messages>>,
    mut was_in: Local<bool>,
) {
    let entered = online.in_world() && !*was_in;
    *was_in = online.in_world();
    if !entered || !stories.unread() {
        return;
    }
    let line = messages.as_deref().map_or_else(
        || crate::chat::Said::own(UNREAD_WORDS),
        |messages| messages.said_or(UNREAD, &[], UNREAD_WORDS),
    );
    chat.history
        .push(crate::chat::system_line(line.typed(UNREAD_COLOUR)));
    let level = online.world().player().map_or(0, |player| player.level);
    if stories.automatic() && level > 1 {
        shown.open(WINDOW);
        stack.raise(WINDOW);
    }
}

/// A row of the window's list.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Row(usize);

/// The window's checkbox: "Automatically display when new item exists."
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct AutomaticButton;

/// The Display box's words.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Display;

/// Chooses the first unread article when the window opens, and the row
/// clicked; the box turns automatic display on or off.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn choose(
    rows: crate::clicks::Clicks<Row>,
    automatic: crate::clicks::Clicks<AutomaticButton>,
    shown: Res<Shown>,
    settings: Res<crate::ViewerSettings>,
    mut stories: ResMut<Stories>,
    mut was_open: Local<bool>,
) {
    let read = |file: &str| {
        let path = settings
            .0
            .eq_directory
            .as_deref()?
            .join("storyline")
            .join(file);
        std::fs::read(path)
            .ok()
            .map(|bytes| bytes.iter().map(|&byte| char::from(byte)).collect())
    };
    let open = shown.displayed(WINDOW);
    if open && !*was_open {
        let first = stories.first_unread();
        stories.choose(first, read);
    }
    *was_open = open;
    if !open {
        return;
    }
    if let Some(Row(row)) = rows.iter().last() {
        stories.choose(Some(*row), read);
    }
    for _ in automatic.iter() {
        stories.news.automatic = !stories.news.automatic;
    }
}

/// The height of a row of the list.
const ROW_HEIGHT: f32 = 16.0;

/// The window's list, which the client fills from the articles.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct StoryRows {
    /// Each column's width, from the left.
    columns: Vec<f32>,
    /// The revision last drawn.
    drawn: Option<u64>,
}

impl StoryRows {
    pub(crate) const fn new(columns: Vec<f32>) -> Self {
        Self {
            columns,
            drawn: None,
        }
    }
}

/// Fills the list again whenever the articles or the row chosen change.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn fill(
    mut commands: Commands,
    stories: Res<Stories>,
    mut lists: Query<(Entity, &mut StoryRows, Option<&Children>)>,
) {
    let zone = jiff::tz::TimeZone::system();
    for (entity, mut list, children) in &mut lists {
        if list.drawn == Some(stories.revision) {
            continue;
        }
        list.drawn = Some(stories.revision);
        if let Some(children) = children {
            for child in children {
                commands.entity(*child).despawn();
            }
        }
        let widths = [
            list.columns.first().copied().unwrap_or(160.0),
            list.columns.get(1).copied().unwrap_or(200.0),
        ];
        for (index, article) in stories.articles.iter().flatten().enumerate() {
            let line = commands
                .spawn((
                    Button,
                    Row(index),
                    Node {
                        height: px(ROW_HEIGHT),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(if stories.chosen == Some(index) {
                        crate::theme::BUTTON
                    } else {
                        Color::NONE
                    }),
                    ChildOf(entity),
                ))
                .id();
            for (words, width) in [ctime(article.modified, &zone), article.title.clone()]
                .into_iter()
                .zip(widths)
            {
                commands.spawn((
                    crate::theme::text(words, crate::theme::Size::Small, crate::theme::INK_BRIGHT),
                    TextLayout::new(Justify::Left, LineBreak::NoWrap),
                    Node {
                        width: px(width),
                        flex_shrink: 0.0,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    bevy::ui::FocusPolicy::Pass,
                    ChildOf(line),
                ));
            }
        }
    }
}

/// The chosen article in the Display box.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn show(stories: Res<Stories>, mut words: Query<&mut Text, With<Display>>) {
    for mut text in &mut words {
        if text.0 != stories.shown {
            text.0.clone_from(&stories.shown);
        }
    }
}

/// Registers the Story window.
pub(crate) fn install(app: &mut App) {
    app.init_resource::<Stories>()
        .add_systems(
            Update,
            (load, arrive, choose).chain().in_set(crate::Slot::Buttons),
        )
        .add_systems(Update, (fill, show).in_set(crate::Slot::Fill));
}

/// How the Story window binds its skin's buttons.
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

    fn list(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Listing> {
        (id == "StoryList").then_some(crate::skinned::Listing::Story)
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        (id == "AutomaticButton").then(|| crate::skinned::Bound::carries(AutomaticButton))
    }
}

#[cfg(test)]
mod tests;

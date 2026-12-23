use super::*;
use crate::online::testing;

fn article(file: &str, modified: i64) -> Article {
    Article {
        file: file.to_owned(),
        title: file.to_owned(),
        modified,
    }
}

/// Stories of these articles, newest first, with `last_read`.
fn stories(articles: Vec<Article>, last_read: i64) -> Stories {
    Stories {
        articles: Some(articles),
        news: News {
            last_read,
            automatic: true,
        },
        ..Stories::default()
    }
}

#[test]
fn opening_chooses_the_oldest_unread_article_and_reading_never_moves_back() {
    let mut stories = stories(
        vec![article("c", 300), article("b", 200), article("a", 100)],
        100,
    );
    assert!(stories.unread());
    assert_eq!(stories.first_unread(), Some(1));
    stories.choose(Some(1), |_| Some("B<br>text".into()));
    assert_eq!(stories.news.last_read, 200);
    assert_eq!(stories.shown, "B\ntext");
    // Reading an older one leaves the newest read where it is.
    stories.choose(Some(2), |_| None);
    assert_eq!(stories.news.last_read, 200);
    assert_eq!(stories.shown, "");
    assert_eq!(stories.first_unread(), Some(0));
    stories.choose(Some(0), |_| None);
    assert!(!stories.unread());
    assert_eq!(stories.first_unread(), None);
}

#[test]
fn an_article_shows_whole_with_its_line_ends_as_spaces() {
    let text = "Lanterns\r\n<br><br>\r\nThe first\r\nparagraph.<br><br>\r\nThe second.<br><br>\r\n";
    assert_eq!(
        display(text),
        "Lanterns\n\nThe first paragraph.\n\nThe second."
    );
    assert_eq!(
        title(b"Lanterns at Low Tide\r\n<br>"),
        "Lanterns at Low Tide"
    );
    assert_eq!(title(&[b'x'; 3000]).len(), LONGEST_TITLE);
}

#[test]
fn a_date_is_written_as_ctime_writes_it() {
    // 2005-10-17 12:32:00 UTC.
    assert_eq!(
        ctime(1_129_552_320, &jiff::tz::TimeZone::UTC),
        "Mon Oct 17 12:32:00 2005"
    );
    assert_eq!(
        ctime(1_128_688_320, &jiff::tz::TimeZone::UTC),
        "Fri Oct  7 12:32:00 2005"
    );
}

#[test]
fn news_round_trips_and_reads_over_the_official_values() {
    let news = News {
        last_read: 0x4353_cf50,
        automatic: false,
    };
    assert_eq!(news.text(), "last_read = 4353CF50\nautomatic = 0\n");
    assert_eq!(News::default().read(&news.text()), news);
    assert_eq!(news.read("automatic = 1\n").last_read, 0x4353_cf50);
}

#[test]
fn the_installations_articles_are_read_newest_first() {
    let root = std::env::temp_dir().join(format!("eq-story-{}", std::process::id()));
    let folder = root.join("storyline");
    std::fs::create_dir_all(&folder).unwrap();
    let write = |name: &str, text: &str, seconds: u64| {
        let path = folder.join(name);
        std::fs::write(&path, text).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
            .unwrap();
    };
    write("story1.txt", "Old\r\n<br>", 100);
    write("Story2.TXT", "New\r\n<br>", 200);
    write("story3.txt", "Tied\r\n", 100);
    write("notes.txt", "Not one", 300);
    let articles = scan(&root);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(
        articles
            .iter()
            .map(|article| (article.title.as_str(), article.modified))
            .collect::<Vec<_>>(),
        [("New", 200), ("Old", 100), ("Tied", 100)]
    );
}

fn entering(stories: Stories, level: u8) -> (App, OnlineState) {
    let mut app = App::new();
    crate::clicks::testing::install(&mut app);
    app.insert_resource(stories)
        .insert_resource(OnlineState::new(true))
        .init_resource::<Shown>()
        .init_resource::<Stack>()
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .add_systems(Update, arrive);
    app.update();
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.level = level;
    testing::admit(&mut online, 1, player);
    (app, online)
}

#[test]
fn a_world_entry_with_an_unread_article_says_so_and_opens_the_window_past_level_1() {
    let (mut app, online) = entering(stories(vec![article("a", 200)], 100), 2);
    app.insert_resource(online);
    app.update();
    assert!(app.world().resource::<Shown>().is_open(WINDOW));
    assert_eq!(
        said(&app),
        ["You have unread story-line article(s). Press Alt-N to read them."]
    );

    // At level 1 only the line.
    let (mut app, online) = app_at_level(1);
    app.insert_resource(online);
    app.update();
    assert!(!app.world().resource::<Shown>().is_open(WINDOW));

    // With nothing unread, neither.
    let (mut app, online) = entering(stories(vec![article("a", 200)], 200), 2);
    app.insert_resource(online);
    app.update();
    assert!(!app.world().resource::<Shown>().is_open(WINDOW));
    assert_eq!(said(&app), Vec::<String>::new());
}

fn app_at_level(level: u8) -> (App, OnlineState) {
    entering(stories(vec![article("a", 200)], 100), level)
}

fn said(app: &App) -> Vec<String> {
    app.world()
        .resource::<crate::chat::ChatState>()
        .history
        .lines(eq_client_core::chat::ChatTab::System)
        .iter()
        .map(|(_, line)| line.message.text.clone())
        .collect()
}

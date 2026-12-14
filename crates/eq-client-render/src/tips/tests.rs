use super::*;
use std::fmt::Write as _;

fn enter_world(saved: &str) -> App {
    use crate::online::testing;
    use eq_client_core::options::Options;

    let options = Options::read(saved, Options::default());
    let mut app = App::new();
    app.insert_resource(OptionsState::new(&options))
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .insert_resource(Tips::of(&numbered(1)))
        .insert_resource(OnlineState::new(true))
        .init_resource::<Shown>()
        .init_resource::<Stack>()
        .add_systems(Update, offer);
    app.update();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    app.insert_resource(online);
    app.update();
    app
}

#[test]
fn world_entry_skips_tips_by_default_and_with_an_explicit_opt_out() {
    for saved in [
        "",
        "show_alarm_window = true\n",
        "show_tip_of_the_day = false\n",
    ] {
        let app = enter_world(saved);
        assert!(!app.world().resource::<Shown>().is_open(WINDOW));
        assert_eq!(app.world().resource::<Tips>().current(), None);
    }
}

#[test]
fn a_saved_opt_in_still_offers_a_tip_on_world_entry() {
    let mut options = eq_client_core::options::Options::default();
    options.set(Toggle::ShowTipOfTheDay, true);
    let mut app = enter_world(&options.text());
    assert!(app.world().resource::<Shown>().is_open(WINDOW));
    assert_eq!(app.world().resource::<Tips>().current(), Some(0));
    app.world_mut().resource_mut::<Shown>().close(WINDOW);
    app.update();
    assert!(!app.world().resource::<Shown>().is_open(WINDOW));
}

/// A file of `count` tips, numbered from 0.
fn numbered(count: usize) -> String {
    let mut text = String::new();
    for n in 0..count {
        let _ = write!(text, "###\nTip number {n} for you\n");
    }
    text
}

#[test]
fn the_file_splits_at_hash_lines_and_each_line_ends_in_a_break() {
    let text = "Header text, no tip\r\n\
        ### 1\r\n\
        <c \"#00CC00\">Camping</c>\r\n\
        Type /camp to sit and log out.\r\n\
        ###\r\n\
        short\r\n\
        ### 3 ignored words\r\n\
        <c \"#00CC00\">Bind</c>\r\n\
        Bind your soul.";
    assert_eq!(
        parse(text),
        [
            "<c \"#00CC00\">Camping</c><BR>Type /camp to sit and log out.<BR>",
            "<c \"#00CC00\">Bind</c><BR>Bind your soul.<BR>",
        ]
    );
}

#[test]
fn a_long_tip_keeps_its_lines_up_to_the_cap_and_skips_the_rest() {
    let line = "x".repeat(6000);
    let text = format!("###\n{line}\n{line}\nshort tail\n###\nanother tip here\n");
    let tips = parse(&text);
    assert_eq!(tips.len(), 2);
    assert_eq!(tips[0], format!("{line}<BR>"));
    assert_eq!(tips[1], "another tip here<BR>");
}

#[test]
fn a_pick_is_the_roll_modulo_the_count_stepped_past_the_last_two_tips() {
    let text = numbered(7);
    let mut tips = Tips::of(&text);
    assert!(tips.pick(3));
    assert_eq!(tips.current(), Some(3));
    // 10 % 7 = 3, shown: step to 4.
    assert!(tips.pick(10));
    assert_eq!(tips.current(), Some(4));
    // 3 was shown before 4: step past both to 5.
    assert!(tips.pick(3));
    assert_eq!(tips.current(), Some(5));
    // Only the last two are skipped: 3 may show again.
    assert!(tips.pick(3));
    assert_eq!(tips.current(), Some(3));
    assert_ne!(tips.runs(), []);
}

#[test]
fn with_five_tips_or_fewer_a_pick_may_repeat_and_none_shows_nothing() {
    let text = numbered(5);
    let mut tips = Tips::of(&text);
    assert!(tips.pick(2));
    assert!(tips.pick(7));
    assert_eq!(tips.current(), Some(2));
    let mut none = Tips::of("no tips at all");
    assert!(!none.pick(1));
    assert_eq!(none.current(), None);
}

#[test]
fn the_skin_names_the_windows_buttons() {
    assert_eq!(Control::of("CloseButton"), Some(Control::Close));
    assert_eq!(Control::of("NextTipButton"), Some(Control::Next));
    assert_eq!(Control::of("NoShowButton"), Some(Control::NoShow));
    assert_eq!(Control::of("NoShowThisButton"), Some(Control::NoShowThis));
    assert_eq!(Control::of("History"), None);
}

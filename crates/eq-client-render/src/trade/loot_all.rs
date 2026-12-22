//! This client's Loot all button in the skin's loot window. The original has
//! no such action, so its skins give it no place: some name a [`AUTHORED`]
//! button that is never seen.
use eq_client_assets::{
    sidl::{Anchor, Anchors, Button, Element, Screen, View},
    ui::Area,
};

/// The button this client adds.
pub(super) const ADDED: &str = "EQC_LootAllButton";
/// The button a skin may bring itself.
pub(super) const AUTHORED: &str = "LootAllButton";
/// Between the button and what is above and below it.
const GAP: f32 = 2.0;
/// The least width and height of a button someone can press.
const LEAST: f32 = 8.0;
/// The least height the list of items keeps: two of its rows.
const LEAST_LIST: f32 = 80.0;

/// Adds the button, as large as the window's Done. Where the items scroll it
/// goes above Done, and their list ends that much sooner; where they don't,
/// it goes below, and the window grows by its row. Nothing else moves. A skin
/// with a usable button of its own is left alone, and so is one without a
/// Done button.
pub(super) fn add(screen: &mut Screen) {
    let size = (screen.area.width, screen.area.height);
    let usable = |button: &Button| {
        let area = drawn(button.area, button.anchors, size);
        area.width >= LEAST
            && area.height >= LEAST
            && area.x >= 0.0
            && area.y >= 0.0
            && area.x < size.0
            && area.y < size.1
    };
    if find(screen, AUTHORED).is_some_and(usable) {
        return;
    }
    let Some(done) = find(screen, "DoneButton").filter(|done| usable(done)) else {
        return;
    };
    // A picture without words beside it may hold the word Done itself.
    let Some(face) = [Some(done), find(screen, "BroadcastButton")]
        .into_iter()
        .flatten()
        .find(|button| button.text.is_some())
    else {
        return;
    };
    let mut added = Button {
        id: Some(ADDED.to_owned()),
        text: Some("Loot all".to_owned()),
        tooltip: Some(
            "Take every item in turn. One that would ask you before you loot it stays.".to_owned(),
        ),
        area: done.area,
        placed: done.placed,
        anchors: done.anchors,
        ..face.clone()
    };
    let done = drawn(done.area, done.anchors, size);
    let row = done.height + GAP;
    if let Some((list, short)) = list_above(screen, &done) {
        shift(&mut added.area, &mut added.anchors, -row);
        if let Some(anchors) = &mut list.anchors {
            nudge(&mut anchors.bottom, -short);
        } else {
            list.area.height -= short;
        }
    } else {
        for (_, piece) in &mut screen.pieces {
            stay(piece, row);
        }
        // The window's bottom moves down by the row, and what keeps to it.
        if added.anchors.is_none() {
            added.area.y += row;
        }
        screen.area.height += row;
    }
    screen
        .pieces
        .push((ADDED.to_owned(), Element::Button(added)));
}

fn find<'a>(screen: &'a Screen, id: &str) -> Option<&'a Button> {
    screen.pieces.iter().find_map(|(_, piece)| match piece {
        Element::Button(button) if button.id.as_deref() == Some(id) => Some(button),
        _ => None,
    })
}

fn drawn(area: Area, anchors: Option<Anchors>, (width, height): (f32, f32)) -> Area {
    anchors.map_or(area, |anchors| anchors.within(width, height))
}

/// The scrolling list above Done, and how much shorter it must be to leave
/// room for a button as tall; None where it would show too little.
fn list_above<'a>(screen: &'a mut Screen, done: &Area) -> Option<(&'a mut View, f32)> {
    let size = (screen.area.width, screen.area.height);
    screen.pieces.iter_mut().find_map(|(_, piece)| {
        let Element::View(view) = piece else {
            return None;
        };
        let area = drawn(view.area, view.anchors, size);
        let free = done.y - (area.y + area.height);
        let short = (2.0f32.mul_add(GAP, done.height) - free).max(0.0);
        (view.scrollbar.is_some() && free >= 0.0 && area.height - short >= LEAST_LIST)
            .then_some((&mut **view, short))
    })
}

/// Moves a piece down, or up where `by` is negative.
fn shift(area: &mut Area, anchors: &mut Option<Anchors>, by: f32) {
    if let Some(anchors) = anchors {
        nudge(&mut anchors.top, by);
        nudge(&mut anchors.bottom, by);
    } else {
        area.y += by;
    }
}

fn nudge(edge: &mut Anchor, by: f32) {
    match edge {
        Anchor::Start(offset) => *offset += by,
        Anchor::End(offset) => *offset -= by,
    }
}

/// Keeps a piece where it is as the window's bottom moves down by `row`.
fn stay(piece: &mut Element, row: f32) {
    let anchors = match piece {
        Element::Button(button) => &mut button.anchors,
        Element::View(view) => &mut view.anchors,
        Element::Label(label) => &mut label.anchors,
        _ => return,
    };
    if let Some(anchors) = anchors {
        for edge in [&mut anchors.top, &mut anchors.bottom] {
            if matches!(edge, Anchor::End(_)) {
                nudge(edge, -row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_client_assets::sidl::{Library, ScrollbarLook};

    /// Edges as far from the window's as these: left, top, right, bottom.
    fn anchored(left: i32, (top, from_top): (i32, bool), right: i32, bottom: i32) -> String {
        format!(
            "<AutoStretch>true</AutoStretch>
            <LeftAnchorOffset>{left}</LeftAnchorOffset>
            <TopAnchorOffset>{top}</TopAnchorOffset><TopAnchorToTop>{from_top}</TopAnchorToTop>
            <RightAnchorOffset>{right}</RightAnchorOffset><RightAnchorToLeft>false</RightAnchorToLeft>
            <BottomAnchorOffset>{bottom}</BottomAnchorOffset><BottomAnchorToTop>false</BottomAnchorToTop>"
        )
    }

    fn placed(x: i32, y: i32, width: i32, height: i32) -> String {
        format!(
            "<Location><X>{x}</X><Y>{y}</Y></Location><Size><CX>{width}</CX><CY>{height}</CY></Size>"
        )
    }

    fn a_button(id: &str, text: &str, place: &str) -> String {
        format!(r#"<Button item="{id}"><ScreenID>{id}</ScreenID>{text}{place}</Button>"#)
    }

    /// The items' list in a skin that gives scrollbars no look yet.
    fn items(place: &str) -> String {
        format!(r#"<Screen item="Items">{place}</Screen>"#)
    }

    fn scrolling(mut screen: Screen) -> Screen {
        let Element::View(view) = &mut screen.pieces[0].1 else {
            panic!("the items come first")
        };
        view.scrollbar = Some(ScrollbarLook::default());
        screen
    }

    fn screen((width, height): (i32, i32), items: &str, buttons: &[String]) -> Screen {
        let named: String = buttons
            .iter()
            .filter_map(|button| button.split('"').nth(1))
            .flat_map(|id| ["<Pieces>", id, "</Pieces>"])
            .collect();
        let xml = format!(
            r#"<XML>{items}{}<Screen item="LootWnd"><Size><CX>{width}</CX><CY>{height}</CY></Size>
            <Pieces>Items</Pieces>{named}</Screen></XML>"#,
            buttons.concat()
        );
        Library::parse("<XML/>", "<XML/>")
            .unwrap()
            .screen(&xml, "LootWnd")
            .unwrap()
    }

    fn at(screen: &Screen, id: &str) -> [f32; 4] {
        let button = find(screen, id).unwrap();
        corners(screen, button.area, button.anchors)
    }

    fn list(screen: &Screen) -> [f32; 4] {
        let Element::View(view) = &screen.pieces[0].1 else {
            panic!("the items come first")
        };
        corners(screen, view.area, view.anchors)
    }

    fn corners(screen: &Screen, area: Area, anchors: Option<Anchors>) -> [f32; 4] {
        let area = drawn(area, anchors, (screen.area.width, screen.area.height));
        [area.x, area.y, area.width, area.height]
    }

    #[track_caller]
    fn assert_at(found: [f32; 4], expected: [f32; 4]) {
        assert!(
            found
                .iter()
                .zip(expected)
                .all(|(found, expected)| (found - expected).abs() < 0.01),
            "{found:?} is not {expected:?}"
        );
    }

    const DONE: &str = "<Text>Done</Text>";

    #[test]
    fn a_scrolling_list_makes_room_above_done_and_the_window_keeps_its_size() {
        // The original's default loot window.
        let done = a_button("DoneButton", DONE, &anchored(2, (26, false), 2, 2));
        let link = a_button(
            "BroadcastButton",
            "<Text>Link all</Text>",
            &placed(10, 42, 80, 24),
        );
        let mut screen = scrolling(screen(
            (120, 420),
            &items(&anchored(0, (68, true), 0, 30)),
            &[link, done],
        ));
        add(&mut screen);
        assert_at(at(&screen, "DoneButton"), [2.0, 394.0, 116.0, 24.0]);
        assert_at(at(&screen, "BroadcastButton"), [10.0, 42.0, 80.0, 24.0]);
        assert_at(at(&screen, ADDED), [2.0, 368.0, 116.0, 24.0]);
        assert_at(list(&screen), [0.0, 68.0, 120.0, 298.0]);
        assert!((screen.area.height - 420.0).abs() < 0.01);
        let added = find(&screen, ADDED).unwrap();
        assert_eq!(added.text.as_deref(), Some("Loot all"));
    }

    #[test]
    fn a_done_button_whose_picture_holds_the_word_lends_only_its_place() {
        // Velious draws the word into Done, and keeps Link all out of sight.
        let words = "<Text>Link all</Text><TextColor><R>7</R><G>7</G><B>7</B></TextColor>";
        let done = a_button("DoneButton", "", &anchored(28, (40, false), 28, 16));
        let link = a_button("BroadcastButton", words, &placed(-45, 0, 2, 2));
        let items = items(&anchored(0, (42, true), 0, 56));
        let mut found = scrolling(screen((121, 420), &items, &[link, done.clone()]));
        add(&mut found);
        assert_at(at(&found, ADDED), [28.0, 354.0, 65.0, 24.0]);
        assert_at(list(&found), [0.0, 42.0, 121.0, 310.0]);
        assert_eq!(find(&found, ADDED).unwrap().text_color, Some([7, 7, 7]));
        // With no blank button to draw it on, there is none.
        let mut bare = scrolling(screen((121, 420), &items, &[done]));
        let before = bare.clone();
        add(&mut bare);
        assert_eq!(bare, before);
    }

    #[test]
    fn a_list_that_does_not_scroll_keeps_its_size_and_the_window_grows() {
        // A wide skin with a button of its own that is one pixel large.
        let place = placed(169, 190, 167, 30);
        for done in [&place, &anchored(169, (40, false), 10, 10)] {
            let done = a_button("DoneButton", DONE, done);
            let stub = a_button(AUTHORED, "", &placed(0, 0, 1, 1));
            let mut screen = screen(
                (346, 230),
                &items(&anchored(2, (20, true), 2, 30)),
                &[stub, done],
            );
            add(&mut screen);
            assert_at(at(&screen, "DoneButton"), [169.0, 190.0, 167.0, 30.0]);
            assert_at(at(&screen, ADDED), [169.0, 222.0, 167.0, 30.0]);
            assert_at(list(&screen), [2.0, 20.0, 342.0, 180.0]);
            assert!((screen.area.height - 262.0).abs() < 0.01);
        }
    }

    #[test]
    fn a_skin_with_its_own_loot_all_or_without_done_is_left_alone() {
        let done = a_button("DoneButton", DONE, &placed(2, 394, 50, 24));
        let own = a_button(AUTHORED, "<Text>All</Text>", &placed(60, 394, 50, 24));
        let items = items(&placed(0, 68, 120, 300));
        for buttons in [vec![done, own.clone()], vec![own], Vec::new()] {
            let mut screen = scrolling(screen((120, 420), &items, &buttons));
            let before = screen.clone();
            add(&mut screen);
            assert_eq!(screen, before);
        }
    }
}

//! Bind native filter widgets and append rows for categories the skin leaves out.
use crate::windows::WindowId;
use eq_client_assets::{
    sidl::{Align, Button, Element, Label, Page},
    ui::Area,
};
use eq_client_core::chat_filters::kind_words;
use eq_client_core::filters::FilterCategory;
use std::borrow::Cow;

/// The page's name, which also marks its content as generated.
pub(super) const PAGE: &str = "EQC_FiltersPage";

/// The Filters page's viewport, which `/filter` shows.
#[derive(bevy::prelude::Component, Clone, Copy, Debug)]
pub(crate) struct FiltersPage;

const BUTTON: &str = "EQC_Filter_";
const VALUE: &str = "ValueLabel";
const MARGIN: f32 = 10.0;
const GAP: f32 = 6.0;
/// The note's screen ID; its words follow the session ([`crate::options::FilterNote`]).
pub(super) const NOTE_ID: &str = "EQC_Filter_Note";

const AUTHORED: &[(&str, FilterCategory)] = &[
    ("Chat0", FilterCategory::GuildChat),
    ("Chat1", FilterCategory::Socials),
    ("Chat2", FilterCategory::GroupChat),
    ("Chat3", FilterCategory::Shouts),
    ("Chat4", FilterCategory::Auctions),
    ("Chat5", FilterCategory::Ooc),
    ("Chat6", FilterCategory::MyMisses),
    ("Chat7", FilterCategory::OthersMisses),
    ("Chat8", FilterCategory::OthersHits),
    ("Chat9", FilterCategory::MissedMe),
    ("DamageShields", FilterCategory::DamageShields),
    ("NPCSpells", FilterCategory::NpcSpells),
    ("PCSpellsComboBox", FilterCategory::PcSpells),
    ("BardSongsComboBox", FilterCategory::BardSongs),
    ("CriticalSpellsComboBox", FilterCategory::SpellCrits),
    ("CriticalMeleeComboBox", FilterCategory::MeleeCrits),
];
pub(super) fn authored(id: &str) -> Option<FilterCategory> {
    AUTHORED
        .iter()
        .find(|(name, _)| *name == id)
        .map(|(_, c)| *c)
}

/// A row's button's screen ID.
fn button_id(category: FilterCategory) -> String {
    format!("{BUTTON}{}", category.key())
}

/// A row's value label's screen ID.
fn value_id(category: FilterCategory) -> String {
    format!("{BUTTON}{}{VALUE}", category.key())
}

/// The kind a row's button steps, by its screen ID.
pub(super) fn filter_button(id: &str) -> Option<FilterCategory> {
    authored(id).or_else(|| {
        id.strip_prefix(BUTTON)
            .filter(|rest| !rest.ends_with(VALUE))
            .and_then(FilterCategory::from_key)
    })
}

/// The kind a row's label says the mode of, by its screen ID.
pub(super) fn filter_value(id: &str) -> Option<FilterCategory> {
    id.strip_prefix(BUTTON)?
        .strip_suffix(VALUE)
        .and_then(FilterCategory::from_key)
}

/// A row's button: the skin's template, placed at `area`, saying the kind.
fn row_button(template: &Button, category: FilterCategory, area: Area) -> Button {
    let mut button = template.clone();
    button.id = Some(button_id(category));
    button.anchors = None;
    button.placed = true;
    button.checkbox = false;
    button.text = Some(kind_words(category).to_owned());
    button.tooltip = Some("Click to select the next mode supported by this server.".to_owned());
    button.area = area;
    button
}

/// Whether a skin page is the skin's own filters page: one holding an
/// `OFP_` control, or titled Filters.
fn skin_filters(page: &Page) -> bool {
    page.pieces.iter().any(|(id, _)| id.starts_with("OFP_"))
        || page
            .title
            .as_deref()
            .is_some_and(|title| title.trim().eq_ignore_ascii_case("filters"))
}

pub(super) fn matches_mode(mode: eq_client_core::filters::FilterMode, label: &str) -> bool {
    use eq_client_core::filters::FilterMode;
    let alternate = match mode {
        FilterMode::Show => "All",
        FilterMode::Hide => "Off",
        FilterMode::MineOnly => "Me",
        FilterMode::GroupOnly => "Group",
    };
    label.eq_ignore_ascii_case(alternate)
        || label.eq_ignore_ascii_case(eq_client_core::chat_filters::mode_words(mode))
}

pub(super) fn mode_label(labels: &[String], mode: eq_client_core::filters::FilterMode) -> &str {
    labels.iter().find(|s| matches_mode(mode, s)).map_or(
        eq_client_core::chat_filters::mode_words(mode),
        String::as_str,
    )
}

/// Preserve authored widgets and append the missing rows below them.
pub(crate) fn pages(pages: &[Page], owner: WindowId, page_width: f32) -> Cow<'_, [Page]> {
    if owner != WindowId::Options || pages.is_empty() || pages.iter().any(|page| page.name == PAGE)
    {
        return Cow::Borrowed(pages);
    }
    if pages.iter().any(|p| p.pieces.iter().any(|(_,e)| matches!(e, Element::Listbox(l) if matches!(l.id.as_deref(), Some("FilterList" | "OFP_FilterList"))))) {
        return Cow::Borrowed(pages);
    }
    let pieces = || pages.iter().flat_map(|page| &page.pieces);
    // A plain button where the skin has one, else its checkbox.
    let template = pieces()
        .find_map(|(_, element)| match element {
            Element::Button(button) if !button.checkbox && button.text.is_some() => Some(button),
            _ => None,
        })
        .or_else(|| {
            pieces().find_map(|(_, element)| match element {
                Element::Button(button) if button.checkbox => Some(button),
                _ => None,
            })
        });
    let Some(template) = template else {
        return Cow::Borrowed(pages);
    };
    let label_template = pieces().find_map(|(_, element)| match element {
        Element::Label(label) if label.area.height > 0.0 => Some(label.clone()),
        _ => None,
    });
    let height = template.area.height.max(14.0);
    let width = template.area.width.max(160.0);
    let label = |text: &str, area: Area, align: Align| {
        let mut label = label_template.clone().unwrap_or(Label {
            id: None,
            client_value: None,
            area,
            anchors: None,
            eq_type: None,
            text: String::new(),
            color: template.text_color,
            align,
            font: template.font,
            wraps: false,
        });
        label.area = area;
        label.anchors = None;
        label.eq_type = None;
        label.client_value = None;
        label.align = align;
        label.wraps = false;
        text.clone_into(&mut label.text);
        label
    };
    let mut rows = vec![(
        NOTE_ID.to_owned(),
        Element::Label(Label {
            wraps: true,
            ..label(
                crate::options::filter_note(false),
                Area {
                    x: MARGIN,
                    y: MARGIN,
                    width: (2.0 * width + GAP).min(page_width - 2.0 * MARGIN).max(60.0),
                    height: 3.0 * height,
                },
                Align::Left,
            )
        }),
    )];
    let mut y = MARGIN + 3.0 * height + GAP;
    for category in eq_client_core::chat_filters::rows() {
        if AUTHORED
            .iter()
            .any(|(name, c)| *c == category && super::extensions::contains(pages, name))
        {
            continue;
        }
        let area = Area {
            x: MARGIN,
            y,
            width,
            height,
        };
        rows.push((
            button_id(category),
            Element::Button(row_button(template, category, area)),
        ));
        rows.push((
            value_id(category),
            Element::Label(label(
                "",
                Area {
                    x: MARGIN + width + GAP,
                    y,
                    width: 90.0,
                    height,
                },
                Align::Left,
            )),
        ));
        y += height + 2.0;
    }
    Cow::Owned(placed(pages, rows))
}

/// The skin's pages with this client's Filters page of `rows` in the place
/// of the skin's own, or after them. `pages` is not empty.
fn placed(pages: &[Page], rows: Vec<(String, Element)>) -> Vec<Page> {
    let mut all = pages.to_vec();
    let at = all.iter().position(skin_filters);
    let base = at.map_or(&pages[0], |at| &all[at]);
    let mut page = Page {
        name: PAGE.into(),
        title: base
            .title
            .clone()
            .filter(|_| at.is_some())
            .or_else(|| Some("Filters".into())),
        pieces: if at.is_some() {
            base.pieces.clone()
        } else {
            Vec::new()
        },
        tooltip: Some("What the server sends of each kind of message".into()),
        ..base.clone()
    };
    let bottom = super::extensions::bottom(&page);
    super::extensions::begin(&mut page);
    for (id, mut e) in rows {
        if super::extensions::contains(pages, &id) {
            continue;
        }
        match &mut e {
            Element::Button(b) => b.area.y += bottom,
            Element::Label(l) => l.area.y += bottom,
            _ => {}
        }
        page.pieces.push((id, e));
    }
    match at {
        Some(at) => all[at] = page,
        None => all.push(page),
    }
    all
}

/// The generated page's full height, for its scrolling viewport.
pub(crate) fn content_height(page: &Page) -> Option<f32> {
    (page.name == PAGE).then(|| {
        page.pieces
            .iter()
            .filter_map(|(_, element)| crate::skinned::tree::placed_area(element))
            .map(|area| area.y + area.height)
            .fold(0.0, f32::max)
            + MARGIN
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_filter_menus_keep_their_authored_mode_words() {
        use eq_client_core::filters::FilterMode;
        let labels = ["All", "Me", "Group", "Off"].map(str::to_owned);
        for (mode, label) in [
            (FilterMode::Show, "All"),
            (FilterMode::MineOnly, "Me"),
            (FilterMode::GroupOnly, "Group"),
            (FilterMode::Hide, "Off"),
        ] {
            assert_eq!(mode_label(&labels, mode), label);
            assert!(matches_mode(mode, label));
        }
        assert_eq!(authored("Chat6"), Some(FilterCategory::MyMisses));
        assert_eq!(
            authored("BardSongsComboBox"),
            Some(FilterCategory::BardSongs)
        );
    }

    #[test]
    fn the_page_has_a_row_for_every_kind_with_one_and_is_added_once() {
        let first = super::super::qol::tests::source();
        let made = pages(std::slice::from_ref(&first), WindowId::Options, 300.0);
        assert_eq!(made.len(), 2);
        let page = &made[1];
        assert_eq!(page.name, PAGE);
        // The note wraps within the page (6.494d's look).
        let note = page.pieces.iter().find(|(id, _)| id == NOTE_ID);
        match note.map(|(_, element)| element) {
            Some(Element::Label(label)) => {
                assert!(label.area.x + label.area.width <= 300.0 - MARGIN);
                assert!(label.wraps);
            }
            other => panic!("{other:?}"),
        }
        let buttons: Vec<_> = page
            .pieces
            .iter()
            .filter_map(|(id, _)| filter_button(id))
            .collect();
        let rows: Vec<_> = FilterCategory::ALL
            .into_iter()
            .filter(|category| *category != FilterCategory::SwarmPetDeath)
            .collect();
        assert_eq!(buttons, rows);
        let values: Vec<_> = page
            .pieces
            .iter()
            .filter_map(|(id, _)| filter_value(id))
            .collect();
        assert_eq!(values, rows);
        for (id, element) in &page.pieces {
            if let Element::Button(button) = element {
                assert!(!button.checkbox, "{id}");
                assert!(button.placed, "{id}");
            }
        }
        assert!(content_height(page).unwrap() > 24.0 * 14.0);
        assert_eq!(pages(&made, WindowId::Options, 300.0).len(), 2);
        assert_eq!(
            pages(std::slice::from_ref(&first), WindowId::Spellbook, 300.0).len(),
            1
        );
        assert_eq!(filter_button("EQC_Filter_ooc"), Some(FilterCategory::Ooc));
        // The skin's own filters page gives way to this one, in its place.
        let mut skin = first.clone();
        skin.name = "OptionsFilterPage".into();
        skin.title = Some("Filters".into());
        let mut after = first.clone();
        after.name = "OptionsLaterPage".into();
        after.title = Some("Later".into());
        let skin_pages = [first.clone(), skin, after];
        let made = pages(&skin_pages, WindowId::Options, 300.0);
        let names: Vec<_> = made.iter().map(|page| page.name.as_str()).collect();
        assert_eq!(names, [first.name.as_str(), PAGE, "OptionsLaterPage"]);
        assert_eq!(made[1].title.as_deref(), Some("Filters"));
        assert!(
            made[1]
                .pieces
                .iter()
                .any(|(id, _)| filter_button(id).is_some())
        );
        assert_eq!(filter_button("EQC_Filter_oocValueLabel"), None);
        assert_eq!(
            filter_value("EQC_Filter_oocValueLabel"),
            Some(FilterCategory::Ooc)
        );
    }
}

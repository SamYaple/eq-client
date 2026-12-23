//! The Colors tab uses one compact swatch per setting. Page scrolling is shared with the quality-of-life tab.
use super::color_picker::CLIENT_COLORS;
use crate::windows::WindowId;
use eq_client_assets::{
    sidl::{Align, Button, Element, Label, Page},
    ui::Area,
};
use std::borrow::Cow;

pub(super) const PAGE: &str = "EQC_ColorsPage";

pub(crate) fn pages(pages: &[Page], owner: WindowId, width: f32) -> Cow<'_, [Page]> {
    if owner != WindowId::Options || pages.iter().any(|p| p.name == PAGE) {
        return Cow::Borrowed(pages);
    }
    let Some(first) = pages.first() else {
        return Cow::Borrowed(pages);
    };
    let index = pages.iter().position(|p| {
        p.name == "OptionsColorPage"
            || p.title
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("Colors"))
            || p.pieces.iter().any(|(id, _)| id == "OCP_ColorChooseList")
    });
    let template = index.map_or(first, |i| &pages[i]);
    let pieces = || {
        template
            .pieces
            .iter()
            .chain(pages.iter().flat_map(|p| &p.pieces))
    };
    let button = pieces()
        .find_map(|(_, e)| match e {
            Element::Button(b) if !b.checkbox => Some(b),
            _ => None,
        })
        .or_else(|| {
            pieces().find_map(|(_, e)| match e {
                Element::Button(b) => Some(b),
                _ => None,
            })
        });
    let Some(button) = button else {
        return Cow::Borrowed(pages);
    };
    let mut page = Page {
        name: PAGE.into(),
        title: Some("Colors".into()),
        pieces: if index.is_some() {
            template.pieces.clone()
        } else {
            Vec::new()
        },
        ..template.clone()
    };
    let width = (width - 28.0).max(18.0);
    let has_list = page.pieces.iter().any(|(_,e)| matches!(e,Element::Listbox(l) if matches!(l.id.as_deref(),Some("ColorChooseList" | "OCP_ColorChooseList"))));
    let has_reset=page.pieces.iter().any(|(_,e)| matches!(e,Element::Button(b) if matches!(b.id.as_deref(),Some("OCP_UserColorDefault" | "UserColorDefault"))));
    super::extensions::begin(&mut page);
    let start = super::extensions::bottom(&page);
    let mut row = Rows {
        page: &mut page,
        button,
        y: start + 6.0,
        width,
    };
    for (id, name, _) in CLIENT_COLORS {
        if !super::extensions::contains(pages, id) {
            row.swatch(id, name);
        }
    }
    if !has_reset {
        row.reset();
    }
    if !has_list {
        row.label("EQC_ChatColors", "Chat colors", false);
        for (kind, name) in chat_names() {
            let id = format!("EQC_ChatColor_{kind}");
            if !super::extensions::contains(pages, &id)
                && !super::extensions::contains(pages, &format!("UserColor{}", kind - 1))
                && !super::extensions::contains(pages, &format!("OCP_UserColor{}", kind - 1))
            {
                row.swatch(&id, &name);
            }
        }
    }
    let mut result = pages.to_vec();
    if let Some(i) = index {
        result[i] = page;
    } else {
        result.push(page);
    }
    Cow::Owned(result)
}

/// TAKP numbers its individual authored buttons from zero.
pub(super) fn authored_kind(id: &str) -> Option<u8> {
    let index = id
        .strip_prefix("OCP_")
        .unwrap_or(id)
        .strip_prefix("UserColor")?
        .parse::<u8>()
        .ok()?;
    let kind = index.checked_add(1)?;
    (usize::from(kind) < eq_client_core::options::USER_COLOR_KINDS).then_some(kind)
}

pub(super) fn chat_names() -> impl Iterator<Item = (u8, String)> {
    (1..eq_client_core::options::USER_COLOR_KINDS).filter_map(|kind| {
        let name = crate::local_settings::KIND_NAMES
            .get(kind - 1)
            .copied()
            .or_else(|| EXTRA_NAMES.get(kind.checked_sub(70)?).copied());
        (name != Some("Unused")).then(|| {
            (
                u8::try_from(kind).expect("user color table fits a byte"),
                name.map_or_else(|| format!("Chat color {kind}"), str::to_owned),
            )
        })
    })
}

// User kinds 70–85 correspond to chat types 325–340. The installed table has an
// unused caption at 70, but servers use this type for damage over time.
const EXTRA_NAMES: [&str; 16] = [
    "Damage over time",
    "Item links",
    "Raid chat",
    "Your pet",
    "Damage shields",
    "Leadership",
    "Pet rampages and flurries",
    "Pet critical hits",
    "Focus effects",
    "Experience",
    "System messages",
    "Pet spells",
    "Pet responses",
    "Item speech",
    "Strikethrough",
    "Stuns",
];

struct Rows<'a> {
    page: &'a mut Page,
    button: &'a Button,
    y: f32,
    width: f32,
}

impl Rows<'_> {
    fn label(&mut self, id: &str, text: &str, inset: bool) {
        let offset = if inset { 24.0 } else { 0.0 };
        let label = Label {
            area: Area {
                x: 6.0 + offset,
                y: self.y,
                width: (self.width - offset).max(0.0),
                height: 20.0,
            },
            text: text.into(),
            align: Align::Left,
            color: self.button.text_color,
            font: self.button.font,
            wraps: false,
            anchors: None,
            eq_type: None,
            id: None,
            client_value: None,
        };
        self.page.pieces.push((id.into(), Element::Label(label)));
        self.y += 23.0;
    }

    fn swatch(&mut self, id: &str, name: &str) {
        self.label(&format!("{id}Caption"), name, true);
        let Some((_, Element::Label(caption))) = self.page.pieces.last() else {
            unreachable!()
        };
        let mut field = caption.clone();
        field.area.x = 6.0;
        field.area.height = 18.0;
        field.area.width = 18.0;
        self.page.pieces.push((id.into(), Element::Label(field)));
        if CLIENT_COLORS.iter().any(|(key, ..)| *key == id) {
            if let Some((_, Element::Label(caption))) = self.page.pieces.iter_mut().rev().nth(1) {
                caption.area.x += 10.0;
            }
            super::extensions::mark(self.page, id, false, 25.0, self.y - 23.0, self.button.font);
        }
    }

    fn reset(&mut self) {
        let mut button = self.button.clone();
        let id = "OCP_UserColorDefault";
        button.id = Some(id.into());
        button.text = Some("Reset Default Colors".into());
        button.tooltip =
            Some("Restore chat, combat text and bag warning colors for this profile.".into());
        button.anchors = None;
        button.placed = true;
        button.checkbox = false;
        button.area = Area {
            x: 6.0,
            y: self.y,
            width: self.width.min(160.0),
            height: 22.0,
        };
        self.page.pieces.push((id.into(), Element::Button(button)));
        self.y += 30.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options_windows::color_picker::binding;

    #[test]
    fn empty_authored_colors_page_is_populated_in_place_with_unique_editable_rows() {
        let general = crate::options_windows::qol::tests::source();
        let empty = Page {
            name: "OptionsColorPage".into(),
            title: Some("Colors".into()),
            pieces: Vec::new(),
            ..general.clone()
        };
        let skin = [general.clone(), empty];
        let made = pages(&skin, WindowId::Options, 350.0);
        assert_eq!(made.len(), 2);
        assert_eq!(made[0], general);
        let rows = &made[1].pieces;
        let swatches: Vec<_> = rows
            .iter()
            .filter(|(id, _)| binding(id).is_some())
            .collect();
        assert_eq!(swatches.len(), 87); // 84 chat colors, two combat colors and the bag warning.
        for id in [
            "EQC_ChatColor_1",
            "EQC_ChatColor_72",
            "EQC_ChatColor_86",
            CLIENT_COLORS[1].0,
            CLIENT_COLORS[0].0,
            "EQC_BagWarningColor",
        ] {
            let (_, Element::Label(field)) = rows.iter().find(|(name, _)| name == id).unwrap()
            else {
                panic!("swatch")
            };
            assert_eq!((field.area.width, field.area.height), (18.0, 18.0));
        }
        assert_eq!(
            rows.iter()
                .filter(|(id, _)| id == "OCP_UserColorDefault")
                .count(),
            1
        );
        assert_eq!(pages(&made, WindowId::Options, 350.0).len(), 2);
        assert_eq!(pages(&skin[..1], WindowId::Options, 350.0)[1].name, PAGE);
    }

    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL with the default and Velious Titanium skins"]
    fn installed_colors_tabs_contain_the_editable_rows() {
        use crate::skinned::perimeter_tests::tabbed::{
            check_options_scroll_reach, options_attempt,
        };
        let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
        let mut failures = Vec::new();
        for skin in ["default", "velious"] {
            let Some(screen) = options_attempt(&format!("{skin} load"), &mut failures, || {
                let library = eq_client_assets::sidl::Library::read(&directory, skin).unwrap();
                library
                    .window(&directory, skin, "EQUI_OptionsWindow.xml", "OptionsWindow")
                    .unwrap()
            }) else {
                continue;
            };
            let Some(tabs) = options_attempt(&format!("{skin} tabs"), &mut failures, || {
                screen
                    .pieces
                    .iter()
                    .find_map(|(_, element)| match element {
                        Element::Tabs(tabs) => Some(tabs),
                        _ => None,
                    })
                    .unwrap()
            }) else {
                continue;
            };
            let _ = options_attempt(
                &format!("{skin} original Colors controls"),
                &mut failures,
                || {
                    let index = tabs
                        .pages
                        .iter()
                        .position(|p| p.title.as_deref() == Some("Colors"))
                        .unwrap();
                    let built = pages(&tabs.pages, WindowId::Options, 380.0);
                    assert_eq!(built.len(), tabs.pages.len());
                    let page = &built[index];
                    assert!(page.pieces.iter().any(
                |(_, e)| matches!(e,Element::Listbox(l) if l.id.as_deref()==Some("ColorChooseList"))
            ));
                    assert_eq!(
                        page.pieces
                            .iter()
                            .filter(|(id, _)| binding(id).is_some())
                            .count(),
                        3,
                        "{skin}"
                    );
                    assert_eq!(chat_names().count(), 84);
                    for original in &tabs.pages[index].pieces {
                        assert!(page.pieces.contains(original), "{skin} lost {}", original.0);
                    }
                },
            );
            failures.extend(check_options_scroll_reach(
                tabs,
                bevy::prelude::Vec2::new(screen.area.width, screen.area.height),
                (&directory, skin),
                Some(&screen),
            ));
        }
        assert!(
            failures.is_empty(),
            "all installed skin variants must pass: {failures:#?}"
        );
    }
}

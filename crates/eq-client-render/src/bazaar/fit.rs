//! Inferred minimum fit for Bazaar's authored Query, without adding a footer.
use crate::skinned::{border_insets, frame, to_f32};
use eq_client_assets::sidl::{Anchor, Element, Screen};

mod alignment;
pub(crate) use alignment::{Client, register};

/// Keep the original size where it fits. Only the named Query can require room;
/// parked controls and other offscreen pieces never enlarge a window. This is a
/// client minimum-fit policy, not a claim about the original window's sizing.
pub(crate) fn minimum_height(screen: &Screen) -> Option<f32> {
    let (width, height) = (screen.area.width, screen.area.height);
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let mut queries = screen.pieces.iter().filter_map(|(_, piece)| match piece {
        Element::Button(button) if button.id.as_deref() == Some("BZR_QueryButton") => Some(button),
        _ => None,
    });
    let query = queries.next()?;
    if queries.next().is_some() {
        return None;
    }
    let mut insets = screen
        .template
        .as_ref()
        .filter(|_| screen.border)
        .map_or_else(frame::Insets::default, |template| {
            border_insets(&template.border)
        });
    if screen.title_bar.is_some()
        && let Some(middle) = screen
            .template
            .as_ref()
            .and_then(|template| template.title[1].as_ref())
    {
        insets.top += to_f32(middle.height);
    }
    let client_width = (width - insets.left - insets.right).max(0.0);
    let client_height = (height - insets.top - insets.bottom).max(0.0);
    let area = query.anchors.map_or(query.area, |anchors| {
        anchors.within(client_width, client_height)
    });
    if ![area.x, area.y, area.width, area.height]
        .iter()
        .all(|v| v.is_finite())
        || area.x < 0.0
        || area.y < 0.0
        || area.x >= width
        || area.y >= height
        || area.width <= 0.0
        || area.height <= 0.0
    {
        return None;
    }
    // An end-anchored bottom either already fits or remains outside by the same
    // offset after resizing. Never chase that offset with repeated growth.
    if query
        .anchors
        .is_some_and(|anchors| matches!(anchors.bottom, Anchor::End(_)))
    {
        return None;
    }
    let needed = area.y + area.height + insets.top + insets.bottom;
    (needed.is_finite() && needed > height).then_some(needed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_client_assets::sidl::{Anchors, Border, Library, Piece, TitleBar, WindowTemplate};

    fn screen(query: &str) -> Screen {
        let xml = format!(
            r#"<XML>{query}<Screen item="BazaarSearchWnd"><Size><CX>515</CX><CY>400</CY></Size><Pieces>Query</Pieces></Screen></XML>"#
        );
        Library::parse("<XML/>", "<XML/>")
            .unwrap()
            .screen(&xml, "BazaarSearchWnd")
            .unwrap()
    }

    const QUERY: &str = r#"<Button item="Query"><ScreenID>BZR_QueryButton</ScreenID><Location><X>28</X><Y>385</Y></Location><Size><CX>78</CX><CY>20</CY></Size></Button>"#;

    #[test]
    fn bazaar_query_minimum_fit_uses_resolved_rect_and_real_insets_only() {
        let mut screen = screen(QUERY);
        assert_eq!(minimum_height(&screen), Some(405.0));
        let piece = |height| Piece {
            texture: "synthetic.tga".into(),
            x: 0,
            y: 0,
            width: 1,
            height,
        };
        screen.border = true;
        screen.title_bar = Some(TitleBar {
            close_box: false,
            minimize_box: false,
        });
        screen.template = Some(WindowTemplate {
            border: Border {
                top: Some(piece(3)),
                bottom: Some(piece(7)),
                ..Default::default()
            },
            title: [None, Some(piece(12)), None],
            ..Default::default()
        });
        assert_eq!(minimum_height(&screen), Some(427.0));
        screen.area.height = 450.0;
        assert_eq!(minimum_height(&screen), None);
    }

    #[test]
    fn bazaar_query_minimum_fit_ignores_absent_hidden_parked_and_ambiguous_controls() {
        for xml in [
            QUERY.replace("BZR_QueryButton", "Other"),
            QUERY.replace("<Y>385</Y>", "<Y>5000</Y>"),
            QUERY.replace("<Y>385</Y>", "<Y>-10</Y>"),
            QUERY.replace("<CY>20</CY>", "<CY>0</CY>"),
        ] {
            assert_eq!(minimum_height(&screen(&xml)), None);
        }
        let mut hidden = screen(QUERY);
        hidden.area.height = 0.0;
        assert_eq!(minimum_height(&hidden), None);
        let mut duplicate = screen(QUERY);
        duplicate.pieces.push(duplicate.pieces[0].clone());
        assert_eq!(minimum_height(&duplicate), None);
    }

    #[test]
    fn bazaar_query_minimum_fit_keeps_end_anchors_and_never_chases_an_outside_offset() {
        for bottom in [5.0, -5.0] {
            let mut screen = screen(QUERY);
            let Element::Button(query) = &mut screen.pieces[0].1 else {
                unreachable!()
            };
            query.anchors = Some(Anchors {
                left: Anchor::Start(28.0),
                right: Anchor::Start(106.0),
                top: Anchor::End(25.0),
                bottom: Anchor::End(bottom),
            });
            assert_eq!(minimum_height(&screen), None);
        }
    }
}

//! A review page beside a comparison: each scene's approved picture, new
//! picture and diff side by side, with what the scene guards, for a person
//! to decide which new pictures to approve.
use crate::SceneReport;
use std::fmt::Write as _;

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const STYLE: &str = "body{font:15px/1.4 system-ui,sans-serif;margin:24px;background:#111;color:#eee}\
section{margin:0 0 40px}h2{margin:0 0 4px;font-size:18px}\
.status{display:inline-block;padding:1px 8px;border-radius:4px;font-size:13px;margin-left:8px}\
.pass{background:#264d2b}.fail{background:#7a2323}.new{background:#24476b}.missing{background:#555}\
.row{display:flex;gap:12px;flex-wrap:wrap}figure{margin:0;flex:1 1 30%;min-width:320px}\
img{width:100%;border:1px solid #333}figcaption{font-size:13px;color:#aaa}p{margin:4px 0 10px}";

/// The page, linking pictures in `baseline/`, `new/` and `<scene>-diff.png`
/// beside it.
pub(crate) fn page(reports: &[SceneReport]) -> String {
    let mut page = format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Screenshot review</title>\
         <style>{STYLE}</style></head><body>\n<h1>Screenshot review</h1>\n"
    );
    for report in reports {
        let name = escape(report.scene);
        let _ = write!(
            page,
            "<section id=\"{name}\"><h2>{name}<span class=\"status {status}\">{status}</span></h2>\
             <p>{guards}</p>",
            status = report.status,
            guards = escape(report.guards),
        );
        if let Some(note) = &report.note {
            let _ = write!(page, "<p>{}</p>", escape(note));
        }
        page.push_str("<div class=\"row\">");
        let mut figure = |source: String, caption: &str| {
            let _ = write!(
                page,
                "<figure><a href=\"{source}\"><img src=\"{source}\" alt=\"{caption}\"></a>\
                 <figcaption>{caption}</figcaption></figure>"
            );
        };
        if matches!(report.status, "pass" | "fail") {
            figure(format!("baseline/{name}.png"), "Approved");
        }
        if report.status != "missing" {
            figure(format!("new/{name}.png"), "New");
        }
        if report.status == "fail" {
            figure(
                format!("{name}-diff.png"),
                "Changed pixels red, masks blue, failing tiles yellow",
            );
        }
        page.push_str("</div></section>\n");
    }
    page.push_str("</body></html>\n");
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_shows_each_scene_with_its_pictures_and_escapes_text() {
        let reports = [
            SceneReport {
                scene: "ui-bank",
                guards: "Bank <window>",
                status: "fail",
                comparison: None,
                note: Some("1 tile & more".to_owned()),
            },
            SceneReport {
                scene: "zone-qeynos",
                guards: "Street",
                status: "new",
                comparison: None,
                note: None,
            },
        ];
        let page = page(&reports);
        assert!(page.contains("Bank &lt;window&gt;"));
        assert!(page.contains("1 tile &amp; more"));
        assert!(page.contains("baseline/ui-bank.png"));
        assert!(page.contains("ui-bank-diff.png"));
        assert!(page.contains("new/zone-qeynos.png"));
        assert!(!page.contains("baseline/zone-qeynos.png"));
    }
}

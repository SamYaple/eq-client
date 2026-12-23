//! Installation-wide pack preferences on the Options window's General page.
//! Save changes the next start. Apply changes only graphics for this run.
use super::extensions;
use crate::{
    ViewerSettings,
    clicks::Clicks,
    packs::Selection,
    skinned::{Bound, Labelled},
};
use bevy::prelude::*;
use eq_client_assets::{
    pack_paths::PackKind,
    sidl::{Align, Element, Label, Page},
    ui::Area,
};
use std::{collections::BTreeSet, path::PathBuf};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Open(PackKind),
    Rescan,
    Revert,
    Previous,
    Next,
    Enable,
    Disable,
    Lower,
    Higher,
    Clear,
    Save,
    Apply,
}

const BUTTONS: [(&str, &str, Action); 13] = [
    ("EQC_Packs_Maps", "Maps", Action::Open(PackKind::Maps)),
    (
        "EQC_Packs_Graphics",
        "Graphics",
        Action::Open(PackKind::Graphics),
    ),
    ("EQC_Packs_Rescan", "Rescan", Action::Rescan),
    ("EQC_Packs_Revert", "Revert", Action::Revert),
    ("EQC_Packs_Previous", "Previous", Action::Previous),
    ("EQC_Packs_Next", "Next", Action::Next),
    ("EQC_Packs_Enable", "Enable", Action::Enable),
    ("EQC_Packs_Disable", "Disable", Action::Disable),
    ("EQC_Packs_Lower", "Lower", Action::Lower),
    ("EQC_Packs_Higher", "Higher", Action::Higher),
    ("EQC_Packs_Clear", "Clear", Action::Clear),
    ("EQC_Packs_Save", "Save", Action::Save),
    ("EQC_Packs_Apply", "Apply", Action::Apply),
];

#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Line(pub(super) usize);

/// Read the last labels the Options window presented, including empty status
/// text. Never rescan a directory or reconstruct a result from the saved order.
pub(crate) fn label_text<'a>(
    labels: impl IntoIterator<Item = (&'a Line, &'a Text)>,
) -> [Option<&'a str>; 4] {
    let mut values = [None; 4];
    for (line, text) in labels {
        values[line.0] = Some(text.0.as_str());
    }
    values
}

const LINES: [&str; 4] = [
    "EQC_Packs_Title",
    "EQC_Packs_Name",
    "EQC_Packs_Priority",
    "EQC_Packs_Status",
];

pub(super) fn button(id: &str) -> Option<Bound> {
    BUTTONS
        .iter()
        .find(|b| b.0 == id)
        .map(|b| Bound::carries(b.2))
}

pub(super) fn label(id: &str) -> Option<Labelled> {
    LINES
        .iter()
        .position(|name| *name == id)
        .map(|n| Labelled::carries(Line(n)).bright())
}

pub(super) fn append(pages: &mut [Page], width: f32) {
    let pieces = || pages.iter().flat_map(|p| &p.pieces);
    let Some(template) = pieces()
        .filter_map(|(_, e)| match e {
            Element::Button(b) if b.text.is_some() => Some(b),
            _ => None,
        })
        .min_by_key(|b| b.checkbox)
        .cloned()
    else {
        return;
    };
    let index = pages
        .iter()
        .position(|p| extensions::page_is(p, "General"))
        .unwrap_or(0);
    let page = &mut pages[index];
    extensions::begin(page);
    let mut y = extensions::bottom(page) + 10.0;
    let width = (width - 20.0).max(1.0);
    for id in LINES {
        page.pieces.push((
            id.into(),
            Element::Label(Label {
                area: Area {
                    x: 6.0,
                    y,
                    width,
                    height: 20.0,
                },
                text: String::new(),
                anchors: None,
                align: Align::Left,
                wraps: false,
                color: None,
                font: template.font,
                eq_type: None,
                id: None,
                client_value: None,
            }),
        ));
        y += 20.0;
    }
    let (columns, count) = if width >= 296.0 { (4, 4.0) } else { (2, 2.0) };
    let cell = (width + 4.0) / count;
    let height = template.area.height.max(22.0);
    for row in BUTTONS.chunks(columns) {
        let mut x = 6.0;
        for &(id, caption, _) in row {
            let mut b = template.clone();
            b.area = Area {
                x,
                y,
                width: (cell - 4.0).max(1.0),
                height,
            };
            x += cell;
            b.placed = true;
            b.checkbox = false;
            b.anchors = None;
            b.id = Some(id.into());
            b.text = Some(caption.into());
            b.tooltip = None;
            b.decal = None;
            b.decal_area = None;
            b.decal_grid = None;
            page.pieces.push((id.into(), Element::Button(b)));
        }
        y += height + 4.0;
    }
}

struct Draft {
    selection: Selection,
    current: usize,
    status: &'static str,
}

impl Draft {
    // Keep every saved occurrence independently removable. Append the
    // other folders and any active pack removed since the client started.
    fn rows(&self, active: &[String]) -> Vec<String> {
        let mut rows = self.selection.wanted().to_vec();
        let mut seen: BTreeSet<_> = self.selection.wanted().iter().map(String::as_str).collect();
        rows.extend(
            self.selection
                .installed()
                .iter()
                .chain(active)
                .filter(|id| seen.insert(id.as_str()))
                .cloned(),
        );
        rows
    }

    fn edit(&mut self, action: Action, active: &[String]) {
        let rows = self.rows(active);
        let row = self.current;
        let id = rows.get(row);
        let count = self.selection.wanted().len();
        let change = match action {
            Action::Previous => {
                self.current = row.saturating_sub(1);
                return;
            }
            Action::Next => {
                self.current = (row + 1).min(rows.len().saturating_sub(1));
                return;
            }
            Action::Open(_) | Action::Revert | Action::Apply => return,
            Action::Save => {
                self.status = if self.selection.save().is_ok() {
                    "Saved for next start"
                } else {
                    "Save failed. Check packs and settings."
                };
                return;
            }
            Action::Rescan => {
                if self.selection.rescan().is_err() {
                    self.status = "Scan failed. Kept previous list.";
                    return;
                }
                self.status = "Rescanned. Kept draft.";
                if row >= count {
                    self.current = self
                        .rows(active)
                        .iter()
                        .position(|item| Some(item) == id)
                        .unwrap_or(0);
                }
                return;
            }
            Action::Enable => {
                if id.is_some_and(|id| self.selection.enable(id)) {
                    self.current = count;
                    true
                } else {
                    false
                }
            }
            Action::Disable => self.selection.disable(row),
            Action::Lower => self.selection.move_to(row, row.saturating_sub(1)),
            Action::Higher => self.selection.move_to(row, row + 1),
            Action::Clear => {
                self.selection.clear();
                self.current = 0;
                true
            }
        };
        if change {
            self.current = match action {
                Action::Lower => row - 1,
                Action::Higher => row + 1,
                Action::Disable => row.min(self.rows(active).len().saturating_sub(1)),
                _ => self.current,
            };
            self.status = "Unsaved. Save for next start.";
        }
    }

    fn lines(&self, title: &str, active: &[String]) -> [String; 4] {
        let rows = self.rows(active);
        let Some(id) = rows.get(self.current) else {
            return [
                format!("{title} packs"),
                "No packs found".into(),
                "Rescan after installing packs.".into(),
                self.status.into(),
            ];
        };
        let wanted = self.selection.wanted();
        let state = if !self.selection.installed().contains(id) {
            "Missing"
        } else if self.current < wanted.len() && wanted[..self.current].contains(id) {
            "Duplicate"
        } else {
            "Installed"
        };
        let now = active
            .iter()
            .position(|item| item == id)
            .map_or_else(|| "off".into(), |n| (n + 1).to_string());
        let next = if self.current < wanted.len() {
            format!("{}/{}", self.current + 1, wanted.len())
        } else {
            "off".into()
        };
        [
            format!(
                "{title} packs  {}/{}  {state}",
                self.current + 1,
                rows.len()
            ),
            id.chars().filter(|c| !c.is_control()).collect(),
            format!("Active {now}     Draft {next}"),
            self.status.into(),
        ]
    }
}

#[derive(Resource, Default)]
pub(crate) struct Browser {
    paths: Option<(PathBuf, PathBuf)>,
    kind: Option<PackKind>,
    maps: Option<Draft>,
    graphics: Option<Draft>,
    lines: [String; 4],
}

impl Browser {
    pub(super) fn finished(&mut self, settings: &ViewerSettings, status: &'static str) {
        if let Some(draft) = &mut self.graphics {
            // Keep newer edits and save errors visible when an earlier Apply finishes.
            if draft.status == LOADING {
                draft.status = status;
            }
            if self.kind == Some(PackKind::Graphics) {
                self.lines = draft.lines("Graphics", &settings.0.graphics_packs);
            }
        }
    }

    fn click(&mut self, action: Action, settings: &ViewerSettings, commands: &mut Commands) {
        let config = &settings.0;
        let Some((root, directory)) = config
            .eq_directory
            .as_ref()
            .zip(config.settings_directory.as_ref())
        else {
            self.lines[3] = "Game or settings folder unavailable".into();
            return;
        };
        if !self
            .paths
            .as_ref()
            .is_some_and(|(r, d)| r == root && d == directory)
        {
            *self = Self {
                paths: Some((root.clone(), directory.clone())),
                ..default()
            };
        }
        if let Action::Open(kind) = action {
            self.kind = Some(kind);
        }
        let Some(kind) = self.kind else { return };
        let (slot, active, title) = match kind {
            PackKind::Maps => (&mut self.maps, &config.map_packs, "Map"),
            PackKind::Graphics => (&mut self.graphics, &config.graphics_packs, "Graphics"),
        };
        if slot.is_none() && !matches!(action, Action::Open(_) | Action::Revert | Action::Rescan) {
            return;
        }
        if slot.is_none() || action == Action::Revert {
            let Ok(selection) = Selection::open(directory, root, kind) else {
                if let Some(draft) = slot {
                    draft.status = "Revert failed. Kept draft.";
                    self.lines = draft.lines(title, active);
                    return;
                }
                self.lines = [
                    format!("{title} packs"),
                    "Unable to load packs".into(),
                    String::new(),
                    "Check folders and settings.".into(),
                ];
                return;
            };
            *slot = Some(Draft {
                selection,
                current: 0,
                status: "Higher numbers win.",
            });
        }
        if let Some(draft) = slot {
            if action == Action::Apply {
                if kind == PackKind::Graphics {
                    let ids = draft.selection.wanted().to_vec();
                    commands.queue(move |world: &mut World| super::pack_refresh::start(world, ids));
                    draft.status = LOADING;
                } else {
                    draft.status = "Maps use Save and restart.";
                }
            } else {
                draft.edit(action, active);
            }
            self.lines = draft.lines(title, active);
        }
    }
}

const LOADING: &str = "Refreshing graphics...";

pub(crate) fn update(
    mut commands: Commands,
    mut browser: ResMut<Browser>,
    clicks: Clicks<Action>,
    settings: Res<ViewerSettings>,
    mut labels: Query<(&Line, &mut Text)>,
) {
    if labels.is_empty() {
        return;
    }
    for &action in clicks.iter() {
        browser.click(action, &settings, &mut commands);
    }
    for (line, mut text) in &mut labels {
        let value = match (browser.kind, line.0) {
            (None, 0) => "Map and graphics packs",
            (None, 1) => "Choose Maps or Graphics to browse.",
            (None, 2) => "Apply graphics now. Save for next start.",
            _ => &browser.lines[line.0],
        };
        if text.0 != value {
            value.clone_into(&mut text.0);
        }
    }
}

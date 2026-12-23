//! The AA skin supplies the frame, categories, columns and controls. Selection and
//! training are shared with the ordinary purchase window.
use super::{BuyButton, PurchaseState, Row, RowId, Titles, Tone};
use crate::controls_base::Button;
use crate::{online::OnlineState, skinned, theme, windows::WindowId};
use bevy::prelude::*;
use eq_client_assets::{
    sidl::{Element, Label, Screen},
    ui::Area,
};

const AA: WindowId = WindowId::AlternateAdvancement;

/// The eleven native list IDs are one-based and match the received rank type.
pub(crate) fn list_kind(id: &str) -> Option<u32> {
    let suffix = id.strip_prefix("List")?;
    let kind: u32 = suffix.parse().ok()?;
    ((1..=11).contains(&kind) && !suffix.starts_with(['0', '+'])).then_some(kind)
}

pub(crate) fn usable(screen: &Screen) -> bool {
    fn contains(pieces: &[(String, Element)], test: fn(&Element) -> bool) -> bool {
        pieces.iter().any(|(_, element)| {
            test(element)
                || match element {
                    Element::View(view) => contains(&view.pieces, test),
                    Element::Tabs(tabs) => {
                        tabs.pages.iter().any(|page| contains(&page.pieces, test))
                    }
                    _ => false,
                }
        })
    }
    screen.area.width > 0.0
        && screen.area.height > 0.0
        && contains(
            &screen.pieces,
            |e| matches!(e, Element::Listbox(l) if l.id.as_deref().and_then(list_kind).is_some()),
        )
        && contains(
            &screen.pieces,
            |e| matches!(e, Element::Button(b) if b.id.as_deref() == Some("TrainButton") && (b.anchors.is_some() || (b.area.width > 0.0 && b.area.height > 0.0))),
        )
        && contains(
            &screen.pieces,
            |e| matches!(e, Element::TextBox(t) if t.id.as_deref() == Some("Description")),
        )
}

#[derive(Component)]
pub(crate) struct Rows {
    kind: u32,
    widths: Vec<f32>,
    drawn: Option<Drawn>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Drawn {
    session: u64,
    revision: u64,
    points: Option<u32>,
    character: Option<(Option<u32>, u8)>,
    expansions: Option<u32>,
}

impl Rows {
    pub(crate) const fn new(kind: u32, widths: Vec<f32>) -> Self {
        Self {
            kind,
            widths,
            drawn: None,
        }
    }
}

#[derive(Clone, Copy, Component)]
pub(crate) enum Words {
    Unspent,
    /// The points spent, as the skin's own label beside it says (labelled
    /// departure `aa-points-spent`: the original prints the character's
    /// level there, 0x4d1484).
    Spent,
    Split,
    Description,
}

/// The enabled caption ink is authored independently of the button artwork.
#[derive(Component)]
pub(crate) struct TrainCaption(pub(crate) Color);

type TextFields<'w, 's> = (
    Query<'w, 's, (&'static Words, &'static mut Text)>,
    Query<'w, 's, (&'static TrainCaption, &'static mut TextColor)>,
);

/// Use the `ScreenID` so skins can rename or relocate a piece without losing its value.
pub(crate) fn label(window: &mut ChildSpawnerCommands, label: &Label, inside: &Area) -> bool {
    let words = match label.id.as_deref() {
        Some("CurrentCount") => Words::Unspent,
        Some("TotalCount") => Words::Spent,
        Some("ExpCount") => Words::Split,
        // Monster missions and reuse countdowns have no presentation here.
        Some("MonsterLabel" | "AAW_LoadSaveLabel" | "Timer") => return true,
        _ => return false,
    };
    skinned::aligned(
        window,
        skinned::label_node(label, inside),
        label.align,
        (
            words,
            theme::text(
                "",
                skinned::font(label.font),
                label.color.map_or(theme::INK_BRIGHT, skinned::rgb),
            ),
        ),
    );
    true
}

fn row(
    commands: &mut Commands,
    entity: Entity,
    rows: &Rows,
    id: RowId,
    tone: Tone,
    cells: &[String; 3],
) {
    commands
        .spawn((
            ChildOf(entity),
            Button,
            Row { window: AA, id },
            crate::clicks::OnPress,
            Node {
                height: px(20),
                flex_shrink: 0.0,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::NONE),
        ))
        .with_children(|row| {
            if rows.widths.is_empty() {
                row.spawn(theme::text(
                    cells.join(" · "),
                    theme::Size::Small,
                    tone.ink(),
                ));
            } else {
                for (words, width) in cells.iter().zip(&rows.widths) {
                    row.spawn(Node {
                        width: px(*width),
                        flex_shrink: 0.0,
                        overflow: Overflow::clip(),
                        ..default()
                    })
                    .with_child((
                        theme::text(words, theme::Size::Small, tone.ink()),
                        TextLayout::new(Justify::Left, LineBreak::NoWrap),
                    ));
                }
            }
        });
}

fn draw_ranks(
    commands: &mut Commands,
    entity: Entity,
    list: &Rows,
    world: &eq_client_core::world::ClientWorld,
    titles: &Titles,
    session: u64,
) {
    let aa = world.alternate_advancement();
    for ability in aa.ability_rows().filter(|row| row.shown.kind == list.kind) {
        let rank = ability.shown;
        let current = ability
            .current
            .map(|rank| rank.rank)
            .or_else(|| ability.next.filter(|rank| rank.last_id <= 0).map(|_| 0));
        let level = current.map_or_else(|| "—".into(), |n| n.to_string());
        let tone = Tone::Advancement(
            ability
                .next
                .is_some_and(|rank| super::aa_trainable(world, rank)),
        );
        row(
            commands,
            entity,
            list,
            RowId::Aa {
                session,
                ability: ability.ability,
            },
            tone,
            &[
                titles.aa(rank),
                format!("{level}/{}", rank.max_level),
                ability
                    .next
                    .map_or_else(|| "--".to_owned(), |rank| rank.cost.to_string()),
            ],
        );
    }
}

pub(crate) fn fill(
    mut commands: Commands,
    online: Res<OnlineState>,
    titles: Option<Res<Titles>>,
    state: Res<PurchaseState>,
    mut lists: Query<(Entity, &mut Rows)>,
    (mut fields, mut captions): TextFields,
    buttons: Query<(Entity, &BuyButton, Has<skinned::Greyed>), With<skinned::SkinButton>>,
) {
    let world = online.world();
    let Some(session) = world.session_id() else {
        return;
    };
    let aa = world.alternate_advancement();
    let titles_changed = titles.as_ref().is_some_and(DetectChanges::is_changed);
    let fallback = Titles::default();
    let titles = titles.as_deref().unwrap_or(&fallback);
    for (entity, mut list) in &mut lists {
        let key = Drawn {
            session,
            revision: aa.catalog_revision(),
            points: aa.unspent(),
            character: world.player().map(|p| (p.class, p.level)),
            expansions: world.expansions().map(|mask| mask.0),
        };
        if list.drawn == Some(key) && !titles_changed {
            continue;
        }
        commands.entity(entity).despawn_children();
        draw_ranks(&mut commands, entity, &list, world, titles, session);
        list.drawn = Some(key);
    }
    for (field, mut text) in &mut fields {
        let value = match field {
            Words::Unspent => aa.unspent().map(|p| p.to_string()),
            Words::Spent => aa.spent().map(|p| p.to_string()),
            Words::Split => aa.progress().map(|p| format!("{}%", p.percentage)),
            Words::Description => {
                let description = state
                    .selection(AA)
                    .and_then(|id| match id {
                        RowId::Aa {
                            session: visit,
                            ability,
                        } if visit == session => aa
                            .ability_rows()
                            .find(|row| row.ability == ability)
                            .map(|row| row.next.unwrap_or(row.shown)),
                        _ => None,
                    })
                    .and_then(|rank| titles.0.as_ref()?.aa_description(rank.desc_sid));
                let mut words = description.unwrap_or_default().to_owned();
                state.append_feedback(&mut words, world, AA, session);
                Some(words)
            }
        }
        .unwrap_or_else(|| "—".into());
        if text.0 != value {
            text.0 = value;
        }
    }
    for (entity, button, greyed) in &buttons {
        let disabled = !state.buyable(world, button.0);
        if disabled != greyed {
            if disabled {
                commands.entity(entity).insert(skinned::Greyed);
            } else {
                commands.entity(entity).remove::<skinned::Greyed>();
            }
        }
    }
    let disabled = !state.buyable(world, AA);
    for (TrainCaption(enabled), mut ink) in &mut captions {
        let wanted = if disabled { theme::INK_DIM } else { *enabled };
        if ink.0 != wanted {
            ink.0 = wanted;
        }
    }
}

/// How the alternate advancement window binds its skin: Train buys the
/// chosen rank, Done closes it, and every other button is one the client
/// lacks.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn usable(&self, screen: Option<&Screen>) -> bool {
        screen.is_some_and(self::usable)
    }

    fn draws_label(
        &self,
        window: &mut ChildSpawnerCommands<'_>,
        label: &Label,
        inside: &Area,
    ) -> bool {
        self::label(window, label, inside)
    }

    fn tabs(&self) -> Option<crate::skinned::TabRules> {
        Some(crate::skinned::TabRules {
            wraps: true,
            ..Default::default()
        })
    }

    fn text_words(
        &self,
        id: Option<&str>,
        _owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if id == Some("Description") {
            words.insert(Words::Description);
        }
    }

    fn list(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Listed> {
        list_kind(id)
            .map(|kind| crate::skinned::Listed::carries(move |columns| Rows::new(kind, columns)))
    }

    fn button(&self, id: &str, owner: WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::Bound;
        Some(match id {
            "TrainButton" => Bound::carries(super::BuyButton(owner)).inside(|inner, site, ink| {
                crate::skinned::words_with(inner, site, ink, TrainCaption(ink));
            }),
            "DoneButton" => crate::skinned::closes(owner),
            _ => Bound::nothing(),
        })
    }

    /// Load and Save lie where the skin also has "Exp to AA" and its
    /// buttons. The original shows them only while the player is a monster
    /// in a mission, which this client has not, and the others only while
    /// not (0x4d1484).
    fn leaves_out(&self, id: &str) -> bool {
        matches!(id, "AAW_LoadButton" | "AAW_SaveButton")
    }
}

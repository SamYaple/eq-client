//! The skin's drop-downs, drawn with its own pieces: the box with what is
//! chosen, and the list a click opens. What one chooses is its window's to
//! say ([`Chooses`]).
use super::{Area, Owner, SkinId, at, border, picture, to_f32};
use crate::controls_base::{Button, Interaction};
use crate::theme::{self, Size};
use bevy::prelude::*;
use eq_client_assets::sidl::{Combobox, WindowTemplate};
use std::{any::Any, fmt::Debug, sync::Arc};

/// How tall each of an open list's rows is.
const ROW_HEIGHT: f32 = 15.0;

/// What a drop-down chooses, which its window keeps. It is asked with the
/// whole world at hand, so the drawing names nothing a window keeps.
pub(crate) trait Chooses: Any + Debug + Send + Sync {
    /// The choices as the box is drawn, from the skin's own.
    fn listed(&self, authored: &[String]) -> Vec<String> {
        authored.to_vec()
    }

    /// The choices as the list opens; none keeps it closed.
    fn choices(&self, _world: &mut World, authored: &[String]) -> Option<Vec<String>> {
        Some(self.listed(authored))
    }

    /// Takes the choice at this place in the list, and its words.
    fn choose(&self, world: &mut World, index: usize, choice: &str);

    /// The words the box shows, given what the drop-down lists.
    fn chosen(&self, world: &World, drop_down: &DropDown) -> Option<String>;

    /// What else the box carries.
    fn mark(&self, _drop_down: &mut EntityCommands) {}
}

/// What a window's drop-down chooses.
pub(crate) type Choice = Arc<dyn Chooses>;

/// What a window's drop-down chooses, for the drawing.
pub(crate) fn choice(chooses: impl Chooses) -> Choice {
    Arc::new(chooses)
}

/// A drop-down the client keeps a choice for: a click opens its list of
/// choices, and another closes it.
#[derive(Component, Debug)]
pub(crate) struct DropDown {
    chooses: Choice,
    /// The skin's own choices.
    authored: Vec<String>,
    /// The choices listed: the last opened list's, or those it was drawn with.
    choices: Vec<String>,
    /// How tall the open list may grow.
    list_height: f32,
    /// Whether its choices are ready and its list is to open.
    opening: bool,
    /// The open list.
    open: Option<Entity>,
    /// How the skin draws its box, which its open list is drawn in too.
    look: Option<WindowTemplate>,
}

/// The words a drop-down shows: what is chosen.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct ChosenWords;

/// One of an open drop-down's choices.
#[derive(Component, Clone, Debug)]
pub(crate) struct DropDownChoice {
    drop_down: Entity,
    choice: String,
    /// Its place in the list, from zero.
    pub(crate) index: usize,
}

impl DropDown {
    /// Closes its list and forgets its choices, as when what they came from
    /// is gone.
    pub(crate) fn clear(&mut self, commands: &mut Commands) {
        if let Some(list) = self.open.take() {
            commands.entity(list).despawn();
        }
        self.choices.clear();
    }

    /// The choices listed.
    pub(crate) fn choices(&self) -> &[String] {
        &self.choices
    }

    /// The skin's own choices.
    pub(crate) fn authored(&self) -> &[String] {
        &self.authored
    }

    /// What it chooses, if that is a `T`.
    pub(crate) fn chooses<T: Chooses>(&self) -> Option<&T> {
        (&*self.chooses as &dyn Any).downcast_ref()
    }

    /// What it chooses, as the skin record writes it.
    #[cfg(test)]
    pub(crate) fn record(&self) -> String {
        format!("{:?}", self.chooses)
    }
}

/// A drop-down without a skin's box, with the same behavior.
pub(crate) fn plain(
    parent: &mut ChildSpawnerCommands,
    id: SkinId,
    chooses: impl Chooses,
    node: Node,
) {
    parent
        .spawn((
            Button,
            id,
            DropDown {
                chooses: choice(chooses),
                authored: Vec::new(),
                choices: Vec::new(),
                list_height: 220.0,
                opening: false,
                open: None,
                look: None,
            },
            node,
            BackgroundColor(theme::INSET),
        ))
        .with_child((ChosenWords, theme::text("", Size::Small, theme::INK_BRIGHT)));
}

/// A drop-down: its frame, the choice in it and the button beside it.
pub(super) fn combobox(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    combobox: &Combobox,
    inside: &Area,
    owner: Owner,
) {
    if combobox
        .id
        .as_deref()
        .is_some_and(|id| owner.skin.leaves_out_list(id))
    {
        return;
    }
    let area = combobox.anchors.map_or(combobox.area, |anchors| {
        anchors.within(inside.width, inside.height)
    });
    let choosing = combobox
        .id
        .as_deref()
        .and_then(|id| owner.skin.drop_down(id, owner.id));
    let kept = choosing.is_some();
    let mut node = window.spawn(at(
        inside.x + area.x,
        inside.y + area.y,
        area.width,
        area.height,
    ));
    if let Some(choosing) = choosing {
        choosing.mark(&mut node);
        if let Some(id) = &combobox.id {
            node.insert(SkinId {
                window: owner.id,
                id: id.clone(),
            });
        }
        node.insert((
            Button,
            DropDown {
                choices: choosing.listed(&combobox.choices),
                chooses: choosing,
                authored: combobox.choices.clone(),
                list_height: combobox.list_height,
                opening: false,
                open: None,
                look: combobox.template.clone(),
            },
        ));
    } else {
        node.insert((BackgroundColor(theme::INSET), super::missing()));
    }
    node.with_children(|frame| {
        let mut client = Area {
            x: 0.0,
            y: 0.0,
            width: area.width,
            height: area.height,
        };
        if let Some(template) = &combobox.template {
            client = border(frame, art, &template.border, (area.width, area.height));
        }
        let look = &combobox.button;
        let arrow = if kept {
            look.normal.as_ref()
        } else {
            look.disabled.as_ref().or(look.normal.as_ref())
        };
        let (arrow_width, arrow_height) = arrow.map_or((0.0, 0.0), |piece| {
            (to_f32(piece.width), to_f32(piece.height))
        });
        if let Some(piece) = arrow {
            picture(
                frame,
                art,
                piece,
                at(
                    client.x + client.width - arrow_width,
                    client.y + (client.height - arrow_height) / 2.0,
                    arrow_width,
                    arrow_height,
                ),
            );
        }
        // One the client keeps no choice for shows none, rather than a
        // choice it would not make.
        let mut text = frame.spawn((
            theme::text("", Size::Small, theme::INK_BRIGHT),
            TextLayout::new(Justify::Left, LineBreak::NoWrap),
            Node {
                position_type: PositionType::Absolute,
                left: px(client.x + 4.0),
                top: px(client.y + (client.height - 13.0) / 2.0),
                ..default()
            },
        ));
        if kept {
            text.insert(ChosenWords);
        }
    });
}

/// Takes a choice from an open drop-down, and opens or closes the one
/// clicked. [`open_lists`] draws a list that opens. A list closes with what
/// holds its box: another page chosen over it, or its window hidden.
pub(crate) fn drop_downs(
    mut commands: Commands,
    mut drop_downs: Query<(Entity, Ref<Interaction>, &mut DropDown)>,
    choices: Query<(&Interaction, &DropDownChoice), Changed<Interaction>>,
    (nodes, parents): (Query<&Node>, Query<&ChildOf>),
) {
    let away = |entity: Entity| {
        std::iter::once(entity)
            .chain(parents.iter_ancestors(entity))
            .any(|holder| {
                nodes
                    .get(holder)
                    .is_ok_and(|node| node.display == Display::None)
            })
    };
    for (entity, _, mut drop_down) in &mut drop_downs {
        if drop_down.open.is_some()
            && away(entity)
            && let Some(list) = drop_down.open.take()
        {
            commands.entity(list).despawn();
        }
    }
    for (interaction, choice) in &choices {
        if *interaction != Interaction::Pressed {
            continue;
        }
        let Ok((_, _, mut drop_down)) = drop_downs.get_mut(choice.drop_down) else {
            continue;
        };
        if let Some(list) = drop_down.open.take() {
            commands.entity(list).despawn();
        }
        let (chooses, choice) = (drop_down.chooses.clone(), choice.clone());
        commands.queue(move |world: &mut World| {
            chooses.choose(world, choice.index, &choice.choice);
        });
    }
    for (entity, interaction, mut drop_down) in &mut drop_downs {
        if !interaction.is_changed() || *interaction != Interaction::Pressed {
            continue;
        }
        if let Some(list) = drop_down.open.take() {
            commands.entity(list).despawn();
            continue;
        }
        let (chooses, authored) = (drop_down.chooses.clone(), drop_down.authored.clone());
        commands.queue(move |world: &mut World| {
            if let Some(choices) = chooses.choices(world, &authored)
                && let Some(mut drop_down) = world.get_mut::<DropDown>(entity)
            {
                drop_down.choices = choices;
                drop_down.opening = true;
            }
        });
    }
}

/// Opens the lists whose choices are ready. An open list is drawn in its
/// box's skin: its background and border, with the choices inside.
pub(crate) fn open_lists(
    mut commands: Commands,
    mut art: crate::sheets::Art,
    mut drop_downs: Query<(Entity, &mut DropDown, &ComputedNode)>,
) {
    for (entity, mut drop_down, node) in &mut drop_downs {
        if !drop_down.opening {
            continue;
        }
        drop_down.opening = false;
        let size = node.size() * node.inverse_scale_factor();
        drop_down.open = Some(open_choices(
            &mut commands,
            &mut art,
            entity,
            &drop_down,
            size.into(),
        ));
    }
}

fn open_choices(
    commands: &mut Commands,
    art: &mut crate::sheets::Art,
    entity: Entity,
    drop_down: &DropDown,
    (width, height): (f32, f32),
) -> Entity {
    let rows = f32::from(u16::try_from(drop_down.choices.len()).unwrap_or(u16::MAX));
    let list_height = (rows * ROW_HEIGHT + 4.0).min(drop_down.list_height);
    let insets = drop_down
        .look
        .as_ref()
        .map(|look| super::border_insets(&look.border));
    let padding = insets.map_or(UiRect::all(px(2)), |insets| UiRect {
        left: px(insets.left + 2.0),
        right: px(insets.right + 2.0),
        top: px(insets.top + 2.0),
        bottom: px(insets.bottom + 2.0),
    });
    let mut list = commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(height),
            width: percent(100),
            height: px(list_height),
            flex_direction: FlexDirection::Column,
            padding,
            // Without the skin's box, the client's own edge.
            border: if drop_down.look.is_none() {
                UiRect::all(px(1))
            } else {
                UiRect::ZERO
            },
            overflow: Overflow::scroll_y(),
            ..default()
        },
        ScrollPosition::default(),
        super::ScrolledView,
        crate::windows::pointer::TakesWheel,
        GlobalZIndex(100),
        ChildOf(entity),
    ));
    dress(
        &mut list,
        art,
        drop_down.look.as_ref(),
        (width, list_height),
    );
    let list = list.id();
    for (index, choice) in drop_down.choices.iter().enumerate() {
        commands.spawn((
            Button,
            DropDownChoice {
                drop_down: entity,
                choice: choice.clone(),
                index,
            },
            Node {
                height: px(ROW_HEIGHT),
                flex_shrink: 0.0,
                padding: UiRect::horizontal(px(3)),
                ..default()
            },
            BackgroundColor(Color::NONE),
            ChildOf(list),
            children![(
                theme::text(choice.as_str(), Size::Small, theme::INK_BRIGHT),
                TextLayout::new(Justify::Left, LineBreak::NoWrap),
            )],
        ));
    }
    list
}

/// Draws an open drop-down's list in its box's skin, background and
/// border, over the client's fill: a skin's background may let what lies
/// beneath show through, as the Velious skin's do, and an open list covers
/// other words. Without the skin's box it keeps the client's own look.
fn dress(
    list: &mut EntityCommands,
    art: &mut crate::sheets::Art,
    look: Option<&eq_client_assets::sidl::WindowTemplate>,
    size: (f32, f32),
) {
    list.insert(BackgroundColor(theme::INSET));
    let Some(look) = look else {
        list.insert(BorderColor::all(theme::EDGE));
        return;
    };
    if let Some(image) = look
        .background
        .as_deref()
        .and_then(|file| art.texture(file))
    {
        list.insert(ImageNode {
            image,
            image_mode: NodeImageMode::Tiled {
                tile_x: true,
                tile_y: true,
                stretch_value: 1.0,
            },
            ..default()
        });
    }
    list.with_children(|list| {
        border(list, art, &look.border, size);
    });
}

/// Lights the choice under the pointer in an open drop-down.
pub(crate) fn light_choices(
    mut choices: Query<(&Interaction, &mut BackgroundColor), With<DropDownChoice>>,
) {
    for (interaction, mut background) in &mut choices {
        let wanted = if *interaction == Interaction::None {
            Color::NONE
        } else {
            theme::BUTTON
        };
        if background.0 != wanted {
            background.0 = wanted;
        }
    }
}

/// Shows each drop-down's choice.
pub(crate) fn show_choices(mut commands: Commands, drop_downs: Query<Entity, With<DropDown>>) {
    if drop_downs.is_empty() {
        return;
    }
    let drop_downs: Vec<_> = drop_downs.iter().collect();
    commands.queue(move |world: &mut World| {
        for entity in drop_downs {
            show_choice(world, entity);
        }
    });
}

fn show_choice(world: &mut World, entity: Entity) {
    let Some((drop_down, children)) = world
        .get::<DropDown>(entity)
        .zip(world.get::<Children>(entity))
    else {
        return;
    };
    let shown = drop_down
        .chooses
        .chosen(world, drop_down)
        .unwrap_or_default();
    let words = children.iter().find(|child| {
        world.get::<ChosenWords>(*child).is_some()
            && world
                .get::<Text>(*child)
                .is_some_and(|text| text.0 != shown)
    });
    if let Some(mut text) = words.and_then(|words| world.get_mut::<Text>(words)) {
        text.0 = shown;
    }
}

//! Opt-in single-line editing for Bazaar; other editors keep their input paths.
//!
//! The parent owns ordinary clicks and the script identity. The shaped child is
//! never picked or focused by Bevy, so only `Stage::Typing` translates keyboard
//! messages. This also lets admission guards withdraw script input first.
use super::{Field, Form};
use crate::keys::Holder;
use crate::{
    keys::{Typing, modifiers},
    windows::{Shown, WindowId},
};
use bevy::{
    clipboard::Clipboard,
    input::keyboard::{Key, KeyboardInput},
    input_focus::InputFocus,
    prelude::*,
    text::{
        EditableText, EditableTextFilter, FontCx, LayoutCx, LineBreak, TextEdit, TextLayoutInfo,
    },
    ui::{ContentSize, widget::TextScroll},
    window::PrimaryWindow,
};

type Scope = Option<(u64, Option<u64>)>;

#[derive(Component)]
pub(crate) struct Line {
    pub(super) field: Field,
    scope: Scope,
    mirrored: String,
    active: bool,
}

#[cfg(test)]
mod tests;

/// The existing field border and hit area stay with the caller. Center just
/// one shaped line inside the remaining client height, including tall skins.
pub(crate) fn spawn(
    parent: &mut ChildSpawnerCommands,
    field: Field,
    area: Node,
    font: TextFont,
    ink: Color,
) {
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            overflow: Overflow::clip(),
            ..area
        })
        .with_child((
            Line {
                field,
                scope: None,
                mirrored: String::new(),
                active: false,
            },
            super::Words(field),
            TextScroll::default(),
            TextLayoutInfo::default(),
            ContentSize::default(),
            EditableText {
                max_characters: Some(field.limit()),
                ..EditableText::new("")
            },
            EditableTextFilter::new(move |c| field.accepts(c)),
            bevy::text::TextCursorStyle::default(),
            TextLayout::new(Justify::Left, LineBreak::NoWrap),
            Pickable::IGNORE,
            font,
            TextColor(ink),
            Node {
                width: percent(100),
                min_width: px(0),
                flex_shrink: 0.0,
                ..default()
            },
        ));
}

#[allow(clippy::needless_pass_by_value)]
pub(super) fn synchronize(form: Res<Form>, mut lines: Query<(&mut Line, &mut EditableText)>) {
    for (mut line, mut edit) in &mut lines {
        let value = form.words(line.field);
        if line.scope != form.scope() || line.mirrored != value {
            // External values are preserved, not shortened into another query.
            // criteria() independently rejects values beyond the UI limits.
            edit.clear();
            edit.editor_mut().set_text(value);
            value.clone_into(&mut line.mirrored);
            line.scope = form.scope();
        }
        let was_active = line.active;
        line.active = form.editing == Some(line.field);
        if !line.active {
            edit.pending_edits
                .retain(|edit| matches!(edit, TextEdit::CollapseSelection));
            edit.pending_paste = None;
            if was_active {
                edit.queue_edit(TextEdit::CollapseSelection);
            }
        }
    }
}

fn visible(mut entity: Entity, nodes: &Query<(Option<&Node>, Option<&ChildOf>)>) -> bool {
    loop {
        let Ok((node, parent)) = nodes.get(entity) else {
            return false;
        };
        if node.is_some_and(|node| node.display == Display::None) {
            return false;
        }
        let Some(parent) = parent else { return true };
        entity = parent.parent();
    }
}

/// Runs before engine focused dispatch as well as after `Stage::Receive`. Acquiring a
/// visible Bazaar field retires the old editor focus, never targets our child.
#[allow(clippy::needless_pass_by_value, clippy::too_many_arguments)]
pub(super) fn focus(
    shown: Res<Shown>,
    mouse: Res<ButtonInput<MouseButton>>,
    fields: Query<(Entity, &Interaction, &Field)>,
    nodes: Query<(Option<&Node>, Option<&ChildOf>)>,
    mut form: ResMut<Form>,
    mut typing: ResMut<Typing>,
    mut focus: Option<ResMut<InputFocus>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    script: Option<Res<crate::script::Script>>,
) {
    form.input.suppress_edges = false;
    if !shown.displayed(WindowId::BazaarSearch)
        || !crate::keys::window_owns_input(&windows, script.as_deref())
    {
        form.editing = None;
        form.submit = false;
    } else if mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        form.editing = fields.iter().find_map(|(entity, touch, field)| {
            (*touch == Interaction::Pressed && visible(entity, &nodes)).then_some(*field)
        });
        if form.editing.is_some() {
            if let Some(focus) = focus.as_mut() {
                // Native acquisition runs before forwarding. A script click
                // acquires here only after its guard; any same-frame chord
                // while another editor owned focus is deliberately withheld.
                form.input.suppress_edges = focus.get().is_some();
                focus.clear();
            }
            typing.composing = false;
            typing.set(Holder::Quantity, false);
        }
    }
    typing.set(Holder::Bazaar, form.editing.is_some());
}

/// Native clicks must hand off before the workbench forwards Note input.
/// Script clicks are rechecked by `focus` after `Stage::Receive` and `guard_scope`.
#[allow(clippy::needless_pass_by_value, clippy::too_many_arguments)]
pub(crate) fn native_focus(
    shown: Res<Shown>,
    mouse: Res<ButtonInput<MouseButton>>,
    fields: Query<(Entity, &Interaction, &Field)>,
    nodes: Query<(Option<&Node>, Option<&ChildOf>)>,
    form: ResMut<Form>,
    typing: ResMut<Typing>,
    input_focus: Option<ResMut<InputFocus>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    script: Option<Res<crate::script::Script>>,
) {
    focus(
        shown,
        mouse,
        fields,
        nodes,
        form,
        typing,
        input_focus,
        windows,
        script,
    );
}

/// Translate snapshots, not final modifier state: scripted chords can arrive
/// together after `InputSystems`. Released/withdrawn presses never become edits.
fn translate(event: &KeyboardInput, held: [bool; 4]) -> Option<TextEdit> {
    if !event.state.is_pressed() {
        return None;
    }
    let shift = held[1];
    if modifiers::chorded(held) {
        if !held[0] || held[2] || held[3] {
            return None;
        }
        return match &event.logical_key {
            Key::Character(c) if c.eq_ignore_ascii_case("a") => Some(TextEdit::SelectAll),
            Key::Character(c) if c.eq_ignore_ascii_case("c") => Some(TextEdit::Copy),
            Key::Character(c) if c.eq_ignore_ascii_case("x") => Some(TextEdit::Cut),
            Key::Character(c) if c.eq_ignore_ascii_case("v") => Some(TextEdit::Paste),
            _ => None,
        };
    }
    match event.logical_key {
        Key::ArrowLeft => Some(TextEdit::Left(shift)),
        Key::ArrowRight => Some(TextEdit::Right(shift)),
        Key::Home => Some(TextEdit::TextStart(shift)),
        Key::End => Some(TextEdit::TextEnd(shift)),
        Key::Backspace => Some(TextEdit::Backspace),
        Key::Delete => Some(TextEdit::Delete),
        _ => event
            .text
            .as_ref()
            .filter(|text| !text.is_empty())
            .map(|text| TextEdit::Insert(text.clone())),
    }
}

type Shape<'w> = (
    Option<ResMut<'w, FontCx>>,
    Option<ResMut<'w, LayoutCx>>,
    Option<ResMut<'w, Clipboard>>,
);
type Geometry<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static ComputedUiRenderTargetInfo,
        &'static TextScroll,
    ),
>;

fn pointer_edit(
    entity: Entity,
    extend: bool,
    windows: &Query<&Window, With<PrimaryWindow>>,
    geometry: &Geometry<'_, '_>,
    ui_scale: f32,
) -> Option<TextEdit> {
    let point = windows.single().ok()?.cursor_position()?;
    let (node, transform, target, scroll) = geometry.get(entity).ok()?;
    let local = transform
        .try_inverse()?
        .transform_point2(point * target.scale_factor() / ui_scale)
        - node.content_box().min
        + scroll.0;
    Some(if extend {
        TextEdit::ExtendSelectionToPoint(local)
    } else {
        TextEdit::MoveToPoint(local)
    })
}

#[allow(clippy::needless_pass_by_value, clippy::too_many_arguments)]
pub(super) fn edit(
    mut messages: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<Key>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    geometry: Geometry,
    ui_scale: Option<Res<UiScale>>,
    mut form: ResMut<Form>,
    mut typing: ResMut<Typing>,
    mut lines: Query<(Entity, &mut Line, &mut EditableText)>,
    (fonts, layout, clipboard): Shape,
) {
    // Retire the previous frame even when hidden, unfocused or without a
    // usable editor. Chat consumes a new claim exactly once after this system.
    typing.bazaar_escape = false;
    let events: Vec<_> = messages.read().cloned().collect();
    form.input.ready = true;
    for (_, mut line, mut edit) in &mut lines {
        line.active = form.editing == Some(line.field) && line.scope == form.scope();
        if !line.active {
            edit.pending_edits
                .retain(|edit| matches!(edit, TextEdit::CollapseSelection));
            edit.pending_paste = None;
        }
    }
    if form.input.suppress_edges {
        return;
    }
    let Some(field) = form.editing else { return };
    let Some((entity, mut line, mut edit)) = lines.iter_mut().find(|(_, line, _)| line.active)
    else {
        return;
    };
    let (Some(mut fonts), Some(mut layout), Some(mut clipboard)) = (fonts, layout, clipboard)
    else {
        return;
    };
    let held = modifiers::snapshots(&events, &keys);
    if mouse.pressed(MouseButton::Left)
        && let Some(point) = pointer_edit(
            entity,
            !mouse.just_pressed(MouseButton::Left),
            &windows,
            &geometry,
            ui_scale.as_ref().map_or(1.0, |scale| scale.0),
        )
    {
        edit.queue_edit(point);
    }
    for (event, held) in events.iter().zip(held) {
        if !event.state.is_pressed() {
            continue;
        }
        if !modifiers::chorded(held) && matches!(event.logical_key, Key::Escape | Key::Enter) {
            if event.repeat {
                continue;
            }
            edit.apply_pending_edits(&mut fonts, &mut layout.0, &mut clipboard, |c| {
                field.accepts(c)
            });
            if event.logical_key == Key::Escape {
                edit.pending_edits.clear();
                edit.pending_paste = None;
                edit.queue_edit(TextEdit::CollapseSelection);
                line.active = false;
                form.editing = None;
                typing.escape_consumed = true;
                typing.bazaar_escape = true;
                typing.set(Holder::Bazaar, false);
            } else if edit.pending_paste.is_none() {
                form.submit = true;
            }
            break;
        }
        if let Some(action) = translate(event, held) {
            edit.queue_edit(action);
        }
    }
    edit.apply_pending_edits(&mut fonts, &mut layout.0, &mut clipboard, |c| {
        field.accepts(c)
    });
    form.input.ready = edit.pending_paste.is_none();
    let value = edit.value().to_string();
    form.words_mut(field).clone_from(&value);
    line.mirrored = value;
}

/// Engine layout supplies the selection and caret geometry. Only presentation
/// is opt-in: the child stays outside automatic keyboard/pointer dispatch.
#[allow(clippy::needless_pass_by_value)]
fn present(
    mut lines: Query<(
        &Line,
        &EditableText,
        &ComputedNode,
        &mut TextLayoutInfo,
        &mut TextScroll,
    )>,
) {
    for (line, edit, node, mut layout, mut scroll) in &mut lines {
        if !line.active {
            layout.selection_rects.clear();
            if let Some((visible, _)) = &mut layout.cursor {
                *visible = false;
            }
            continue;
        }
        let Some(cursor) = edit.editor().cursor_geometry(1.0) else {
            continue;
        };
        // Match the engine's conversion from layout coordinates to UI pixels.
        #[allow(clippy::cast_possible_truncation)]
        let cursor = Rect::from_corners(
            Vec2::new(cursor.x0 as f32, cursor.y0 as f32),
            Vec2::new(cursor.x1 as f32, cursor.y1 as f32),
        );
        layout.cursor = Some((true, cursor));
        scroll.0.x = reveal(
            scroll.0.x,
            node.content_box().width(),
            cursor,
            layout.size.x,
        );
        // The wrapper already centers a single line. Never reintroduce a
        // multiline vertical scroll into the authored numeric client height.
        scroll.0.y = 0.0;
    }
}

fn reveal(current: f32, width: f32, caret: Rect, extent: f32) -> f32 {
    if width <= 0.0 || !width.is_finite() {
        return 0.0;
    }
    let offset = if caret.min.x < current {
        caret.min.x
    } else if caret.max.x > current + width {
        caret.max.x - width
    } else {
        current
    };
    offset.clamp(0.0, (extent.max(caret.max.x) - width).max(0.0))
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<FontCx>()
        .init_resource::<LayoutCx>()
        .init_resource::<Clipboard>()
        .add_systems(
            PreUpdate,
            native_focus
                .after(bevy::ui::UiSystems::Focus)
                .before(crate::script::drive),
        )
        .add_systems(
            PostUpdate,
            present
                .after(bevy::ui::widget::scroll_editable_text)
                .in_set(bevy::ui::UiSystems::PostLayout),
        );
}

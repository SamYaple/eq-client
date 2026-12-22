//! Opt-in evidence of which input and authored button artwork actually met in one frame.
use crate::controls_base::Interaction;
use crate::{clicks::LeftButton, skinned::SkinId, windows::WindowId};
use bevy::{
    log::tracing::{Level, enabled},
    prelude::*,
    window::PrimaryWindow,
};
use eq_client_assets::sidl::{ButtonLook, Piece};
use std::collections::HashMap;

#[derive(Resource, Default)]
pub(crate) struct Frame {
    number: u64,
    owner: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    pub(crate) rows: std::sync::Mutex<Vec<Row>>,
}

#[cfg(test)]
#[derive(Debug, PartialEq)]
pub(crate) enum Row {
    Edge(&'static str, bool, Option<Entity>),
    Owner(bool),
    Button(Entity, Interaction, &'static str, bool),
}

impl Frame {
    pub(crate) fn focus(&self, authored: bool) {
        self.owner
            .store(authored, std::sync::atomic::Ordering::Relaxed);
    }
    pub(crate) fn edge(
        &self,
        source: &'static str,
        button: MouseButton,
        logical: MouseButton,
        down: bool,
        target: Option<Entity>,
    ) {
        #[cfg(test)]
        self.rows
            .lock()
            .unwrap()
            .push(Row::Edge(source, down, target));
        trace!(target: "eq_client_render::button_trace", frame = self.number, source, ?button, ?logical, down, ?target, "Button edge");
    }
}

#[derive(Resource, Default)]
pub(crate) struct Drawn(HashMap<Entity, Art>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Art {
    role: &'static str,
    on: bool,
    disabled: bool,
}

impl Drawn {
    #[cfg(test)]
    pub(crate) fn is_on(&self, entity: Entity) -> Option<bool> {
        self.0.get(&entity).map(|art| art.on)
    }

    pub(crate) fn piece(
        &mut self,
        entity: Entity,
        look: &ButtonLook,
        selected: Option<&Piece>,
        on: bool,
        disabled: bool,
    ) {
        let role = selected.and_then(|chosen| {
            [
                ("normal", look.normal.as_ref()),
                ("flyby", look.flyby.as_ref()),
                ("pressed", look.pressed.as_ref()),
                ("pressed_flyby", look.pressed_flyby.as_ref()),
                ("disabled", look.disabled.as_ref()),
            ]
            .into_iter()
            .find_map(|(role, piece)| piece.filter(|p| std::ptr::eq(*p, chosen)).map(|_| role))
        });
        self.0.insert(
            entity,
            Art {
                role: role.unwrap_or("none"),
                on,
                disabled,
            },
        );
    }
}

#[derive(Resource, Default)]
pub(crate) struct Tip(pub(crate) Option<Entity>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Paint {
    interaction: Interaction,
    art: Art,
    image: AssetId<Image>,
    crop: Option<Rect>,
    alpha: f32,
    tip: bool,
    clicked: bool,
}

#[derive(Default)]
struct Recent {
    buttons: HashMap<Entity, (WindowId, String, Paint)>,
    owner: Option<(bool, bool)>,
}

pub(crate) fn install(app: &mut App) {
    app.add_systems(PreStartup, |mut commands: Commands| {
        if enabled!(target: "eq_client_render::button_trace", Level::TRACE) {
            commands.init_resource::<Frame>();
            commands.init_resource::<Drawn>();
            commands.init_resource::<Tip>();
        }
    })
    .add_systems(Last, observe.run_if(resource_exists::<Frame>));
}

type Controls<'w, 's> = Query<'w, 's, (&'static SkinId, &'static Interaction, &'static ImageNode)>;
type TraceState<'w, 's> = (
    ResMut<'w, Frame>,
    ResMut<'w, Drawn>,
    Res<'w, Tip>,
    Local<'s, Recent>,
);

fn observe(
    (mut frame, mut drawn, tip, mut recent): TraceState,
    tooltip: Query<&Node, With<crate::tooltip::TooltipBox>>,
    buttons: Option<Res<LeftButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    controls: Controls,
) {
    let window = windows.single().ok();
    let focused = window.is_some_and(|w| w.focused);
    let cursor = window.and_then(Window::cursor_position);
    let script_ui = frame.owner.load(std::sync::atomic::Ordering::Relaxed);
    if recent.owner.replace((focused, script_ui)) != Some((focused, script_ui)) {
        #[cfg(test)]
        frame.rows.lock().unwrap().push(Row::Owner(script_ui));
        trace!(target: "eq_client_render::button_trace", frame = frame.number, focused, script_ui, "Pointer ownership");
    }
    // A previous target may disappear on a redraw. Never keep a stale entity
    // alive, or pair its tooltip with the replacement's artwork.
    recent.buttons.retain(|entity,(window,screen_id,_)| {
        let present = drawn.0.contains_key(entity);
        if !present {
            trace!(target: "eq_client_render::button_trace", frame = frame.number, ?entity, ?window, screen_id, "Button left the painter");
        }
        present
    });
    for (entity, art) in drawn.0.drain() {
        let Ok((skin, interaction, image)) = controls.get(entity) else {
            continue;
        };
        let shown_tip = tip.0 == Some(entity)
            && tooltip
                .single()
                .is_ok_and(|node| node.display != Display::None);
        let clicked = buttons
            .as_deref()
            .is_some_and(|button| button.clicked(entity));
        let active = *interaction != Interaction::None || clicked || shown_tip;
        if !active && !recent.buttons.contains_key(&entity) {
            continue;
        }
        let state = Paint {
            interaction: *interaction,
            art,
            image: image.image.id(),
            crop: image.rect,
            alpha: image.color.alpha(),
            tip: shown_tip,
            clicked,
        };
        if recent
            .buttons
            .get(&entity)
            .is_none_or(|(_, _, last)| *last != state)
        {
            #[cfg(test)]
            frame
                .rows
                .lock()
                .unwrap()
                .push(Row::Button(entity, *interaction, art.role, shown_tip));
            trace!(target: "eq_client_render::button_trace", frame = frame.number, ?entity, window = ?skin.window, screen_id = %skin.id, ?cursor, ?state, "Button presentation");
            if active {
                recent
                    .buttons
                    .insert(entity, (skin.window, skin.id.clone(), state));
            }
        }
        if !active {
            recent.buttons.remove(&entity);
        }
    }
    frame.number += 1;
}

#[cfg(test)]
pub(crate) fn test_observer(app: &mut App) {
    app.init_resource::<Frame>()
        .init_resource::<Drawn>()
        .init_resource::<Tip>()
        .add_systems(Last, observe);
}

#[cfg(test)]
pub(crate) fn take(app: &App) -> Vec<Row> {
    std::mem::take(&mut *app.world().resource::<Frame>().rows.lock().unwrap())
}

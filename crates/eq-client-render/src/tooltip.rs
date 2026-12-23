//! The one floating tooltip: the text of the control under the pointer,
//! beside the pointer. A greyed-out control says why it is greyed out.
use crate::controls_base::{Button, Interaction};
use crate::theme::{self, Size};
use bevy::{prelude::*, window::PrimaryWindow};
use std::time::Duration;

/// What a control says when the pointer rests on it.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct Tooltip(pub String);

/// A control whose tooltip has the original's look: white on blue.
#[derive(Component)]
pub(crate) struct Original;

/// The original's tooltip, measured in a picture of its EQ menu.
const BLUE: Color = Color::srgb_u8(4, 5, 108);

/// The floating box the tooltip shows in.
#[derive(Component)]
pub(crate) struct TooltipBox;

/// Spawns the hidden tooltip box, above every window.
pub(crate) fn spawn(mut commands: Commands) {
    commands.spawn((
        TooltipBox,
        Text::new(""),
        theme::font(Size::Body),
        TextColor(theme::INK_WARM),
        Node {
            position_type: PositionType::Absolute,
            padding: UiRect::axes(px(6), px(3)),
            max_width: px(320),
            display: Display::None,
            ..default()
        },
        BackgroundColor(theme::SCRIM),
        GlobalZIndex(1000),
        bevy::ui::FocusPolicy::Pass,
    ));
}

/// A control a script clicked, which the pointer never rests on: it shows no
/// tooltip while Bevy lets go of the press, until it is idle again.
#[derive(Component)]
pub(crate) struct ScriptPressed;

/// Lets a scripted press go once its control is idle.
pub(crate) fn end_scripted_presses(
    mut commands: Commands,
    pressed: Query<(Entity, &Interaction), With<ScriptPressed>>,
) {
    for (entity, interaction) in &pressed {
        if *interaction == Interaction::None {
            commands.entity(entity).remove::<ScriptPressed>();
        }
    }
}

/// Each control the pointer may rest on: whether it does, what it says,
/// what it needs and where it is.
type Controls<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Interaction,
        Option<&'static Tooltip>,
        Option<&'static super::outbox::Needs>,
        Option<(&'static ComputedNode, &'static UiGlobalTransform)>,
        Has<ScriptPressed>,
        Has<Button>,
        Has<Original>,
    ),
>;

/// The last ordinary button and pointer position, in window coordinates.
#[derive(Default)]
pub(crate) struct HoverClock(Option<(Entity, Vec2, Duration)>);

impl HoverClock {
    fn ready(&mut self, target: Entity, pointer: Vec2, now: Duration) -> bool {
        if let Some((last, at, since)) = self.0
            && last == target
            && at == pointer
        {
            // Titanium eqgame.exe 0x5af3ac defers the tip through 500 ms.
            // Any change to either pointer coordinate rearms that delay, even
            // within this control (0x5af6bf). A steady pointer has no expiry.
            return now.saturating_sub(since).as_millis() > 500;
        }
        self.0 = Some((target, pointer, now));
        false
    }
}

/// Shows the hovered control's tooltip beside the pointer; a control the
/// session does not offer says so instead. The pointer is the script's while a
/// script points, wherever the player's rests; with neither over the window,
/// the tooltip is beside the control's middle.
pub(crate) fn show(
    (online, options, settings): (
        Res<super::online::OnlineState>,
        Res<super::options::OptionsState>,
        Res<crate::ViewerSettings>,
    ),
    (time, mut clock, mut trace): (
        Res<Time<Real>>,
        Local<HoverClock>,
        Option<ResMut<crate::button_trace::Tip>>,
    ),
    (windows, pointer): (
        Query<&Window, With<PrimaryWindow>>,
        crate::windows::pointer::Pointer,
    ),
    scale: Option<Res<UiScale>>,
    controls: Controls,
    mut boxes: Query<
        (&mut Text, &mut Node, &mut TextColor, &mut BackgroundColor),
        With<TooltipBox>,
    >,
) {
    if let Some(trace) = &mut trace {
        trace.0 = None;
    }
    let Ok((mut text, mut node, mut ink, mut ground)) = boxes.single_mut() else {
        return;
    };
    let factor = scale.as_ref().map_or(1.0, |scale| scale.0);
    let greys = super::outbox::greys(&options);
    let hovered = controls
        .iter()
        .filter(|(_, interaction, .., scripted, _, _)| {
            **interaction != Interaction::None && !scripted
        })
        .find_map(|(entity, _, tooltip, needs, placed, _, button, original)| {
            let line = match needs {
                Some(needs) if greys && !needs.offered(online.world()) => Some(needs.reason()),
                _ => tooltip.map(|tooltip| tooltip.0.clone()),
            }?;
            let middle =
                placed.map(|(computed, at)| at.translation * computed.inverse_scale_factor());
            Some((entity, line, middle, (button, original)))
        })
        .filter(|(_, line, _, _)| !line.is_empty());
    // Where the pointer is and how big the window is, as the UI lays out.
    let window = windows.single().ok();
    let pointer = pointer
        .point()
        .zip(window)
        .map(|(point, window)| point.at / window.scale_factor() / factor)
        .or_else(|| hovered.as_ref().and_then(|(_, _, middle, _)| *middle));
    let (Some((target, line, _, (button, original))), Some(pointer), Some(window)) =
        (hovered, pointer, window)
    else {
        clock.0 = None;
        if node.display != Display::None {
            node.display = Display::None;
        }
        return;
    };
    let delayed =
        crate::generations::installed(settings.0.installed_client).delays_button_tips && button;
    if delayed {
        if !clock.ready(target, pointer, time.elapsed()) {
            if node.display != Display::None {
                node.display = Display::None;
            }
            return;
        }
    } else {
        clock.0 = None;
    }
    let viewport = window.size() / factor;
    // Below and right of the pointer, flipped near the window's edges.
    let flip_x = pointer.x > viewport.x - 240.0;
    let flip_y = pointer.y > viewport.y - 60.0;
    node.left = if flip_x {
        Val::Auto
    } else {
        px(pointer.x + 14.0)
    };
    node.right = if flip_x {
        px(viewport.x - pointer.x + 8.0)
    } else {
        Val::Auto
    };
    node.top = if flip_y {
        Val::Auto
    } else {
        px(pointer.y + 18.0)
    };
    node.bottom = if flip_y {
        px(viewport.y - pointer.y + 8.0)
    } else {
        Val::Auto
    };
    let (words, behind) = if original {
        (Color::WHITE, BLUE)
    } else {
        (theme::INK_WARM, theme::SCRIM)
    };
    ink.set_if_neq(TextColor(words));
    ground.set_if_neq(BackgroundColor(behind));
    node.display = Display::Flex;
    if let Some(trace) = &mut trace {
        trace.0 = Some(target);
    }
    if text.0 != line {
        text.0 = line;
    }
}

/// Registers the tooltip: a script's presses end and the tip shows, after
/// the outbox greys its buttons in the frame's presentation.
pub(crate) struct TooltipPlugin;

impl Plugin for TooltipPlugin {
    fn build(&self, app: &mut App) {
        crate::button_trace::install(app);
        app.add_systems(
            Update,
            (end_scripted_presses, show)
                .chain()
                .after(crate::outbox::grey_out)
                .in_set(crate::Stage::Present),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::testing::app;

    #[test]
    fn a_control_hovered_without_a_pointer_gives_its_reason_beside_its_middle() {
        let mut app = app();
        app.add_systems(Startup, spawn).add_systems(Update, show);
        app.world_mut().spawn((
            Node::default(),
            Interaction::Hovered,
            crate::outbox::Needs::Missing,
            UiGlobalTransform::from_xy(100.0, 50.0),
        ));
        app.update();
        let mut boxes = app
            .world_mut()
            .query_filtered::<(&Text, &Node), With<TooltipBox>>();
        let (text, node) = boxes.single(app.world()).unwrap();
        assert_eq!(text.0, crate::outbox::MISSING);
        assert_eq!(node.display, Display::Flex);
        assert_eq!((node.left, node.top), (px(114), px(68)));
    }

    /// Whether the tooltip box shows.
    fn showing(app: &mut App) -> bool {
        let mut boxes = app.world_mut().query_filtered::<&Node, With<TooltipBox>>();
        boxes.single(app.world()).unwrap().display != Display::None
    }

    #[test]
    fn a_scripted_click_shows_no_tooltip_as_bevy_lets_it_go() {
        let mut app = app();
        app.add_systems(Startup, spawn)
            .add_systems(Update, (end_scripted_presses, show).chain());
        let button = app
            .world_mut()
            .spawn((
                Node::default(),
                Interaction::Pressed,
                Tooltip("Gate".into()),
                ScriptPressed,
                UiGlobalTransform::from_xy(100.0, 50.0),
            ))
            .id();
        app.update();
        assert!(!showing(&mut app));
        *app.world_mut().get_mut::<Interaction>(button).unwrap() = Interaction::Hovered;
        app.update();
        assert!(!showing(&mut app));
        *app.world_mut().get_mut::<Interaction>(button).unwrap() = Interaction::None;
        app.update();
        assert!(app.world().get::<ScriptPressed>(button).is_none());
        assert!(!showing(&mut app));
    }

    #[test]
    fn a_control_hovered_after_a_scripted_click_shows_its_tooltip_again() {
        let mut app = app();
        app.add_systems(Startup, spawn)
            .add_systems(Update, (end_scripted_presses, show).chain());
        let button = app
            .world_mut()
            .spawn((
                Node::default(),
                Interaction::None,
                Tooltip("Gate".into()),
                ScriptPressed,
                UiGlobalTransform::from_xy(100.0, 50.0),
            ))
            .id();
        app.update();
        *app.world_mut().get_mut::<Interaction>(button).unwrap() = Interaction::Hovered;
        app.update();
        assert!(showing(&mut app));
    }
}

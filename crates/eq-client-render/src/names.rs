//! Names over heads: each character's name above them, worded by
//! `eq_client_core::names::label`, while the Options window's Show PC Names
//! and Show NPC Names allow them. They follow the models through the frame
//! and draw under every window; one whose head leaves the view is clipped
//! at the window's edge. A name whose place has zone geometry between it
//! and the camera is hidden with the body behind it (inferred, item 6.234).
//! Each is drawn in the installed client's colour for it
//! ([`eq_client_assets::names::NameColours`]), the target's pulsing.
use crate::chat::commands::{Handled, Line};
use bevy::prelude::*;
use eq_client_core::names::{ShowNames, is_pc, label};
use eq_client_state::{ask, asks::Asks};
use std::collections::BTreeMap;

/// How far above the head a name sits, in world units.
const ABOVE_HEAD: f32 = 0.6;

/// How many times a second the target's name steps through its pulse: the
/// program steps it each time it draws the name, at a pace not read, so
/// this one is this client's (recording checklist 6.354).
const PULSE_STEPS_PER_SECOND: f32 = 10.0;

/// How far short of a name's place geometry must stop to hide it, as the
/// camera keeps off the walls it pulls in against: a place touching a
/// ceiling or wall face is not hidden by the surface it touches.
const SIGHT_MARGIN: f32 = 0.5;

pub(crate) use eq_client_world::names::Overhead;

/// A name drawn over the root it follows.
#[derive(Component)]
pub(crate) struct NameTag;

/// The names drawn, by the root each follows.
#[derive(Resource, Default)]
pub(crate) struct NameTags(BTreeMap<Entity, Entity>);

/// Sets how much of players' names shows, as a `/shownames` asked, and says
/// so as the official client does: in its words where the installation has
/// them.
pub(crate) fn request(
    (mut chat, mut asks): (ResMut<crate::chat::ChatState>, ResMut<Asks>),
    mut options: ResMut<crate::options::OptionsState>,
    messages: Option<Res<crate::hud::messages::Messages>>,
) {
    let say = |(id, fallback): (u32, &str)| {
        messages.as_deref().map_or_else(
            || crate::chat::Said::own(fallback),
            |messages| messages.said_text(id, fallback),
        )
    };
    let Some(Asked(level)) = asks.take() else {
        return;
    };
    let line = if let Some(level) = level {
        options.options.show_names = level;
        say(level.announcement())
    } else {
        use eq_client_core::names::{SHOW_NAMES_USAGE, SHOW_NAMES_USAGE_TEXT};
        say((SHOW_NAMES_USAGE, SHOW_NAMES_USAGE_TEXT))
    };
    chat.history.push(crate::chat::system_line(line));
}

type Heads<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        &'static Overhead,
        Option<&'static Visibility>,
    ),
    Without<NameTag>,
>;

fn visible_head(
    (transform, Overhead(top), visibility): (&Transform, &Overhead, Option<&Visibility>),
) -> Option<Vec3> {
    (visibility != Some(&Visibility::Hidden))
        .then(|| transform.transform_point(Vec3::Y * *top) + Vec3::Y * ABOVE_HEAD)
}

/// Draws a name over the player's head and every drawn spawn's, and takes
/// away those of spawns gone or hidden by the options.
#[allow(clippy::too_many_arguments)] // Bevy system parameters.
pub(crate) fn update(
    mut commands: Commands,
    (online, nearby, options, scale): (
        Res<crate::online::OnlineState>,
        Res<crate::entities::NearbyEntities>,
        Res<crate::options::OptionsState>,
        Option<Res<UiScale>>,
    ),
    (settings, time): (Option<Res<crate::ViewerSettings>>, Res<Time>),
    collision: Option<Res<crate::Collision>>,
    mut drawn: ResMut<NameTags>,
    player: Query<Entity, With<crate::Player>>,
    roots: Heads,
    cameras: Query<(&Camera, &Transform, Option<&Projection>), With<crate::OrbitCamera>>,
    views: Query<(&crate::OrbitCamera, Has<crate::camera::FreeCamera>)>,
    mut tags: Query<(&mut Node, &mut Text, &mut TextColor, &mut Visibility), With<NameTag>>,
) {
    let world = online.world();
    let options = options.options;
    let client = settings.map_or_else(Default::default, |settings| settings.0.installed_client);
    let painter = Painter::new(client, world, time.elapsed_secs());
    let shown = |kind| {
        if is_pc(kind) {
            options.pc_names && options.show_names != ShowNames::Off
        } else {
            options.npc_names
        }
    };
    let words = |name: &str, kind, parts, listing: &eq_client_core::listing::Listing| {
        let guild = listing.guild.and_then(|guild| world.guild_name(guild));
        label(name, kind, (parts, listing), guild, options.show_names)
    };
    let mut wanted = BTreeMap::new();
    let me = eq_client_core::SpawnKind::Player;
    if let (Ok(root), Some(player)) = (player.single(), world.player())
        && shown(me)
        && !own_hidden(&views)
    {
        let said = words(&player.name, me, &player.name_parts, &player.listing);
        let drawn = painter.paint(player.spawn_id, true, player.race, &player.listing);
        wanted.insert(root, (said, drawn));
    }
    for (id, root) in &nearby.rendered {
        if let Some(spawn) = world
            .spawn(*id)
            .map(|spawn| &spawn.state)
            .filter(|spawn| shown(spawn.kind))
            .filter(|spawn| {
                (world.can_see(spawn) && !world.hides_by_body(spawn))
                    || options.qol.on(eq_client_core::qol::Fix::ShowInvisible)
            })
        {
            let said = words(&spawn.name, spawn.kind, &spawn.name_parts, &spawn.listing);
            let said = if spawn.invisible {
                format!("({said})")
            } else {
                said
            };
            let player = spawn.kind == eq_client_core::SpawnKind::Player;
            let drawn = painter.paint(*id, player, spawn.race, &spawn.listing);
            wanted.insert(*root, (said, drawn));
        }
    }
    drawn.0.retain(|root, tag| {
        let keep = wanted.contains_key(root);
        if !keep {
            commands.entity(*tag).despawn();
        }
        keep
    });
    let factor = scale.map_or(1.0, |scale| scale.0);
    // The camera and the roots are top-level, so their own transforms place
    // them: reading those rather than the propagated ones keeps the names in
    // step with this frame's moves.
    let camera = cameras.single().ok();
    let geometry = collision
        .as_deref()
        .and_then(|collision| collision.0.as_ref());
    for (root, (words, drawn_in)) in wanted {
        // Where the head's top shows, in the UI's pixels from the window's
        // left and bottom edges; none behind the camera, past its far plane
        // (where the model is left out too) or behind a wall. How far the
        // program draws names is unread (recording checklist 6.342).
        let place = camera.and_then(|(camera, view, projection)| {
            let above = visible_head(roots.get(root).ok()?)?;
            if projection.is_some_and(|projection| crate::camera::past_far(projection, view, above))
                || behind_geometry(geometry, view.translation, above)
            {
                return None;
            }
            let at = camera
                .world_to_viewport(&GlobalTransform::from(*view), above)
                .ok()?;
            let size = camera.logical_viewport_size()?;
            let local = crate::viewport::local(camera, at, factor)?;
            Some(Vec2::new(local.x, size.y / factor - local.y))
        });
        let Some(&tag) = drawn.0.get(&root) else {
            drawn
                .0
                .insert(root, spawn_tag(&mut commands, words, drawn_in));
            continue;
        };
        let Ok((mut node, mut text, mut colour, mut visibility)) = tags.get_mut(tag) else {
            continue;
        };
        if text.0 != words {
            text.0 = words;
        }
        colour.set_if_neq(TextColor(drawn_in));
        let Some(at) = place else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let (left, bottom) = (px(at.x), px(at.y));
        if node.left != left {
            node.left = left;
        }
        if node.bottom != bottom {
            node.bottom = bottom;
        }
        visibility.set_if_neq(Visibility::Inherited);
    }
}

/// Matches the local model's attached first-person visibility. Pitch and
/// collision pull-in do not choose the mode; a detached camera still
/// shows the player it can look back at (inferred, checklist 6.662).
fn own_hidden(views: &Query<(&crate::OrbitCamera, Has<crate::camera::FreeCamera>)>) -> bool {
    views
        .single()
        .is_ok_and(|(view, free)| !free && view.is_first_person())
}

/// What colours the names this frame: the installed client's rule, the
/// world's player-versus-player ruleset, and the target, whose name pulses.
struct Painter {
    colours: eq_client_assets::names::NameColours,
    pvp_rule: u32,
    target: Option<u16>,
    /// Where the target's name is in its pulse, 0 to 10.
    step: u8,
}

impl Painter {
    fn new(
        client: eq_client_assets::ui::InstalledClient,
        world: &eq_client_core::world::ClientWorld,
        seconds: f32,
    ) -> Self {
        // The target's name steps from white to its colour, over and over.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 10.
        let step = ((seconds * PULSE_STEPS_PER_SECOND) % 11.0) as u8;
        Self {
            colours: client.name_colours(),
            pvp_rule: world.pvp_rule(),
            target: world.target().selected,
            step,
        }
    }

    /// The colour of spawn `id`'s name: a player or not, of this race and
    /// listing.
    fn paint(
        &self,
        id: u16,
        player: bool,
        race: u32,
        listing: &eq_client_core::listing::Listing,
    ) -> Color {
        let named = eq_client_assets::names::Named {
            player,
            race,
            roleplaying: listing.anonymity.wire() & 2 != 0,
            pvp_rule: self.pvp_rule,
        };
        let colour = self.colours.colour(named);
        let [r, g, b] = if self.target == Some(id) {
            self.colours.target(colour, self.step)
        } else {
            colour
        };
        Color::srgb_u8(r, g, b)
    }
}

/// Whether zone geometry stands between the camera and a name's place.
/// Without the zone's geometry nothing is.
fn behind_geometry(
    geometry: Option<&eq_client_core::movement::CollisionWorld>,
    camera: Vec3,
    place: Vec3,
) -> bool {
    let offset = place - camera;
    let distance = offset.length();
    geometry.is_some_and(|geometry| {
        distance > SIGHT_MARGIN
            && geometry
                .ray_distance(camera, offset / distance, distance - SIGHT_MARGIN)
                .is_some()
    })
}

/// A name that shows once it is placed.
fn spawn_tag(commands: &mut Commands, words: String, colour: Color) -> Entity {
    commands
        .spawn((
            NameTag,
            crate::viewport::WorldOverlay,
            Text::new(words),
            crate::theme::font(crate::theme::Size::Label),
            TextColor(colour),
            TextShadow {
                offset: Vec2::splat(1.0),
                color: Color::BLACK,
            },
            TextLayout::new(Justify::Center, LineBreak::NoWrap),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            // Centred over the head, however wide.
            UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
            // Above the world, under every window: the HUD's layer is 10.
            GlobalZIndex(1),
            bevy::ui::FocusPolicy::Pass,
            Visibility::Hidden,
        ))
        .id()
}

/// A `/shownames`, waiting to set how much of players' names shows; None for
/// one the client could not read, answered with the usage line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Asked(pub(crate) Option<ShowNames>);
ask!(Asked, Replaces, Taken, AnyWorld);

/// `/shownames`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let (command, word) = line.text.split_once(' ').unwrap_or((line.text, ""));
    command
        .eq_ignore_ascii_case("/shownames")
        .then(|| line.ask(Asked(ShowNames::parse(word))))
}

/// Registers the name tags, between the target's marker and the combat text
/// and marquee.
pub(crate) struct NamesPlugin;

impl Plugin for NamesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, request.in_set(crate::Slot::Ahead));
        app.add_systems(
            PostUpdate,
            update
                .after(crate::viewport::Ready)
                .before(crate::combat_text::update)
                .before(bevy::ui::UiSystems::Prepare),
        );
    }
}

#[cfg(test)]
mod tests;

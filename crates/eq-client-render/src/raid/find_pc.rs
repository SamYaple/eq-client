//! Raid Find PC requests select one received entity. A reply carries only
//! geometry and admission, never the selected entity or a request token.
use super::{RaidChoice, find_player::admission};
use crate::{
    Slot, Stage,
    chat::{ChatState, system_line},
    clicks::Clicks,
    find_path::{Action, PresentationSet, Status},
    hud::messages::Messages as Wording,
    map::find::Guide,
    online::OnlineState,
    outbox::Outbox,
};
use bevy::prelude::*;
use eq_client_core::{
    ClientCommand, SpawnKind,
    raid::{
        RaidCommand,
        find_pc::{Geometry, Point},
    },
    stamp::Admitted,
    world::ClientWorld,
};

#[derive(Component)]
pub(crate) struct FindButton;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Selected {
    id: u16,
    incarnation: u64,
}

impl Selected {
    fn resolve(world: &ClientWorld, name: &str) -> Option<Self> {
        let mut candidates = world.spawns().values().filter(|s| {
            s.state.kind == SpawnKind::Player && s.state.name.eq_ignore_ascii_case(name)
        });
        let spawn = candidates.next()?;
        let id = spawn.state.spawn_id;
        (id != 0
            && candidates.next().is_none()
            && spawn.health.is_some_and(|hp| (1..=100).contains(&hp)))
        .then_some(Self {
            id,
            incarnation: spawn.incarnation,
        })
    }
}

#[derive(Resource, Default)]
pub(crate) struct Inbox {
    selection: Option<Selected>,
    // Complete replacements: only the last geometry can be displayed in a frame.
    latest: Option<Admitted<Geometry>>,
    requested: Option<u64>,
}

impl Inbox {
    pub(crate) fn received(&mut self, reply: Admitted<Geometry>) {
        self.latest = Some(reply);
    }

    pub(super) fn clear_selection(&mut self) {
        self.selection = None;
    }

    pub(super) fn select(&mut self, world: &ClientWorld, name: &str) {
        self.selection = Selected::resolve(world, name);
    }

    fn request(&mut self, world: &ClientWorld, choice: &RaidChoice, outbox: &Outbox) {
        let (Some(session), Some(selected), Some(name)) =
            (admission(world), self.selection, choice.0.as_deref())
        else {
            return;
        };
        if choice.1 != Some((Some(session), world.raid_revision()))
            || !world.can_find_raid_member()
            || !world
                .raid()
                .is_some_and(|r| r.members.iter().any(|m| m.name == name))
            || Selected::resolve(world, name) != Some(selected)
        {
            return;
        }
        let request = RaidCommand::FindPc {
            name: name.to_owned(),
            spawn_id: selected.id,
        };
        if outbox
            .post(world, |stamp| ClientCommand::Raid(stamp.on(request)))
            .is_ok()
        {
            self.requested = Some(session);
        }
    }
}

pub(crate) fn eligible(world: &ClientWorld) -> bool {
    admission(world).is_some() && world.can_find_raid_member()
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Inbox>().add_systems(
        Update,
        (
            request.in_set(Slot::Buttons).after(super::buttons),
            forward.in_set(Stage::Present).before(PresentationSet),
            reflect.in_set(Stage::Present).after(PresentationSet),
        ),
    );
}

#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
fn request(
    online: Res<OnlineState>,
    choice: Res<RaidChoice>,
    clicks: Clicks<FindButton>,
    outbox: ResMut<Outbox>,
    mut inbox: ResMut<Inbox>,
) {
    if clicks.any() {
        inbox.request(online.world(), &choice, &outbox);
    }
}

fn raw(point: Point) -> [f32; 3] {
    [point.y, point.x, point.z]
}

fn route(admission: u64, geometry: Geometry) -> Action {
    match geometry {
        Geometry::Path {
            destination,
            points,
        } => Action::Geometry {
            admission,
            destination: raw(destination),
            points: points.into_iter().map(raw).collect(),
        },
        // Invalidates graphics only. Malformed data gets no server wording.
        Geometry::NoPath | Geometry::Unknown => Action::NoPath { admission },
    }
}

#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
fn forward(
    online: Res<OnlineState>,
    mut inbox: ResMut<Inbox>,
    mut guide: Option<ResMut<Guide>>,
    status: Res<Status>,
    mut actions: MessageWriter<Action>,
    messages: Option<Res<Wording>>,
    mut chat: Option<ResMut<ChatState>>,
) {
    let current = admission(online.world());
    actions.write(Action::Admission(current));
    // Received news preceded this frame's input. Never associate it with a fresh click.
    if let Some(Admitted { session_id, event }) = inbox.latest.take()
        && current == Some(session_id)
    {
        if matches!(event, Geometry::NoPath)
            && status.can_end(session_id)
            && let (Some(messages), Some(chat)) = (messages, chat.as_deref_mut())
        {
            let text = messages.text(6779, "");
            if !text.is_empty() {
                chat.history.push(system_line(text));
            }
        }
        actions.write(route(session_id, event));
    }
    if let Some(admission) = guide.as_deref_mut().and_then(|g| g.end_remote.take())
        && current == Some(admission)
    {
        actions.write(Action::End { admission });
    }
    if let Some(admission) = inbox.requested.take()
        && current == Some(admission)
    {
        actions.write(Action::Request { admission });
    }
}

#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
fn reflect(online: Res<OnlineState>, status: Res<Status>, mut guide: Option<ResMut<Guide>>) {
    if let Some(guide) = guide.as_deref_mut() {
        guide.remote_status(admission(online.world()).filter(|id| status.can_end(*id)));
    }
}

#[cfg(test)]
mod tests;

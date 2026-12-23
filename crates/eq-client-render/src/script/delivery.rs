//! Left clicks on confirmation answers. A release over an old control, or
//! one the normal button tracker never clicked, must fail the script before
//! a later assertion can mistake absent output for a refusal.
use super::*;
use crate::confirm::{Asked, Question};
use eq_client_core::{confirmations::ConsentId, inventory::InventorySlot, world::ClientWorld};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Prompt {
    Offer(ConsentId),
    Local(Question),
}

fn prompt(asked: &Asked) -> Option<Prompt> {
    asked
        .presented()
        .map(Prompt::Offer)
        .or_else(|| asked.question().map(Prompt::Local))
}

/// Capture the semantic answer, including a button named by its skin ID.
fn answer(buttons: &Buttons, entity: Entity) -> Option<bool> {
    let (.., (_, _, _, ((_, _, _, answer, _), ..))) = buttons.get(entity).ok()?;
    answer.map(|answer| answer.0)
}

pub(super) struct Press {
    entity: Entity,
    target: ClickTarget,
    yes: bool,
    prompt: Option<Prompt>,
    admission: Option<u64>,
    player: Option<u16>,
    down: Option<Vec2>,
}

impl Press {
    pub(super) fn capture(
        entity: Entity,
        target: ClickTarget,
        buttons: &Buttons,
        asked: Option<&Asked>,
        world: &ClientWorld,
    ) -> Option<Self> {
        Some(Self {
            entity,
            target,
            yes: answer(buttons, entity)?,
            prompt: asked.and_then(prompt),
            admission: world.session_id(),
            player: world.player().map(|player| player.spawn_id),
            down: None,
        })
    }

    pub(super) fn check_decline(
        &self,
        world: &ClientWorld,
        inventory: Option<&crate::inventory::InventoryState>,
        asked: Option<&Asked>,
        shown: &crate::windows::Shown,
        buttons: &Buttons,
        layout: &Layout,
    ) -> Result<(), &'static str> {
        let Some(Prompt::Local(question @ Question::DropItem { .. })) = self.prompt else {
            return Err("unexpected confirmation after drop");
        };
        if !inventory.is_some_and(|owner| owner.declined_drop(question)) {
            return Err("drop owner did not accept No");
        }
        if !self.current(world) {
            return Err("cursor or session changed after declining drop");
        }
        if asked.is_none_or(|owner| owner.busy() || owner.presented().is_some())
            || shown.is_open(crate::windows::WindowId::Confirmation)
            || find(ClickTarget::Answer(false), buttons, layout).is_some()
        {
            return Err("drop confirmation remained visible or was replaced");
        }
        Ok(())
    }

    fn current(&self, world: &ClientWorld) -> bool {
        if self.admission != world.session_id()
            || self.player != world.player().map(|player| player.spawn_id)
            || world.pending_transfer().is_some()
        {
            return false;
        }
        match self.prompt {
            None => false,
            Some(Prompt::Local(Question::DropItem {
                session_id,
                revision,
                item_id,
                ..
            })) => {
                Some(session_id) == self.admission
                    && revision == world.inventory().revision()
                    && holds(world, item_id)
            }
            Some(Prompt::Local(Question::DestroyItem {
                session_id,
                choice,
                item_id,
            })) => {
                Some(session_id) == self.admission
                    && world.choice_stands(choice)
                    && holds(world, item_id)
            }
            Some(_) => true,
        }
    }
}

/// Whether the cursor holds this item.
fn holds(world: &ClientWorld, item_id: u32) -> bool {
    world
        .inventory()
        .items()
        .get(&InventorySlot::CURSOR)
        .is_some_and(|item| item.details.id == item_id)
}

/// Read the actual tracker after Receive, before the confirmation owner.
/// Keep ordinary input and the consent controller as the only dispatchers.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Check<'w, 's> {
    aim: pointer::Aim<'w, 's>,
    layout: Layout<'w, 's>,
    needs: Query<'w, 's, &'static crate::outbox::Needs>,
    asked: Option<Res<'w, Asked>>,
    settings: Option<Res<'w, crate::ViewerSettings>>,
    options: Option<Res<'w, crate::options::OptionsState>>,
    tracker: Option<Res<'w, crate::clicks::LeftButton>>,
}

impl Check<'_, '_> {
    pub(super) fn verify(
        &self,
        script: &mut Script,
        online: &crate::online::OnlineState,
        buttons: &Buttons,
        mouse: &ButtonInput<MouseButton>,
        authored: Option<&AuthoredInput>,
    ) -> Result<(), &'static str> {
        let Some(press) = &mut script.answer else {
            return Ok(());
        };
        let entity = press.entity;
        let Some(point) = self.aim.hit_point(entity) else {
            return Err("confirmation target changed or is covered");
        };
        if answer(buttons, entity) != Some(press.yes)
            || reach(
                press.target,
                buttons,
                &self.layout,
                &self.needs,
                online.world(),
            ) != Ok(entity)
            || press.down.is_some_and(|down| down != point)
        {
            return Err("confirmation target changed or is covered");
        }
        let current = crate::confirm::current_consent(
            online,
            self.options.as_deref(),
            self.settings
                .as_ref()
                .map(|settings| settings.0.installed_client),
        );
        if sacrifice(press.target).is_some_and(|id| press.prompt != Some(Prompt::Offer(id))) {
            return Err("the confirmation asks another question");
        }
        if !press.current(online.world())
            || self.asked.as_deref().and_then(prompt) != press.prompt
            || self.asked.as_deref().and_then(Asked::presented) != current
        {
            return Err("confirmation question changed or is unavailable");
        }
        let owned = authored.and_then(AuthoredInput::left_control) == Some(entity);
        if script.clicked.is_some() {
            if script.pressed != Some(entity) || !mouse.pressed(MouseButton::Left) {
                return Err("confirmation press was lost");
            }
            if press.down.is_none() {
                if !owned || !mouse.just_pressed(MouseButton::Left) {
                    return Err("confirmation press was not delivered");
                }
                press.down = Some(point);
            } else if mouse.just_pressed(MouseButton::Left) {
                return Err("confirmation press was repeated");
            }
            return Ok(());
        }
        if press.down.is_none()
            || !owned
            || !mouse.just_released(MouseButton::Left)
            || mouse.just_pressed(MouseButton::Left)
            || !self
                .tracker
                .as_ref()
                .is_some_and(|tracker| tracker.clicked(entity))
        {
            return Err("confirmation click was not delivered");
        }
        // Only the UI click is proven. The owning action and any server
        // response need their own evidence, including for a No answer.
        let message = if press.yes {
            "Confirmation click delivered: Yes"
        } else {
            "Confirmation click delivered: No"
        };
        script.progress.event(message);
        info!(?entity, line = ?script.progress.line(), "{message}");
        if !press.yes && matches!(press.prompt, Some(Prompt::Local(Question::DropItem { .. }))) {
            script.declined_drop = script.answer.take();
        } else {
            script.answer = None;
        }
        Ok(())
    }
}

//! Actions main-page buttons. Titanium's installed alternatives occupy the
//! same slots and are selected before painting or accepting a click.
use crate::{
    chat::commands::{Runner, SlashCommands},
    map::find::Guide,
    motion::Controls,
    online::OnlineState,
};
use bevy::prelude::*;
use eq_client_core::{Capability, SpawnKind, world::ClientWorld};
use eq_client_state::asks::Asks;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(crate::skinned::Stands(action_stands))]
pub(crate) enum Button {
    Invite,
    Follow,
    Disband,
    Pace { walking: bool },
    Find,
    EndFind,
}

/// Greyed out while it would do nothing.
fn action_stands(world: &World, button: Entity) -> crate::skinned::Standing {
    let enabled = world.get::<Button>(button).is_some_and(|action| {
        action.enabled(
            world.resource::<OnlineState>().world(),
            world.get_resource::<Controls>(),
            world.get_resource::<Guide>().is_some_and(Guide::active),
        )
    });
    crate::skinned::Standing {
        greyed: !enabled,
        ..default()
    }
}

impl Button {
    fn shown(self, world: &ClientWorld, walking: bool, finding: bool) -> bool {
        let invited = world.group_invitation().is_some();
        match self {
            Self::Invite => !invited,
            Self::Follow => invited,
            Self::Pace { walking: offered } => offered != walking,
            Self::EndFind => finding,
            Self::Find => !finding,
            Self::Disband => true,
        }
    }

    fn enabled(self, world: &ClientWorld, controls: Option<&Controls>, finding: bool) -> bool {
        if !world.in_world()
            || !self.shown(world, controls.is_some_and(|c| c.choices.walking), finding)
        {
            return false;
        }
        match self {
            Self::Find => false,
            Self::EndFind => true,
            Self::Pace { .. } => controls.is_some_and(|c| c.granted.walk_speed.is_some()),
            Self::Invite => group_actions_available(world) && invites_target(world),
            Self::Follow => world.can(Capability::Grouping),
            Self::Disband => {
                group_actions_available(world)
                    && (world.group().is_some() || world.group_invitation().is_some())
            }
        }
    }
}

fn group_actions_available(world: &ClientWorld) -> bool {
    // Titanium's update checks the active raid and its lock at 0x4d45b4
    // and 0x4d4604. An invitation's Follow has its separate acceptance path.
    world.can(Capability::Grouping) && !world.raid().is_some_and(|raid| raid.locked)
}

fn invites_target(world: &ClientWorld) -> bool {
    let Some(target) = world.target().selected else {
        return false;
    };
    !world.is_player(target)
        && world
            .spawn(target)
            .is_some_and(|spawn| spawn.state.kind == SpawnKind::Player)
        // The server describes the other group members, so five others
        // means all six places are filled.
        && world
            .group()
            .is_none_or(|group| world.leads_group() && group.members.len() < 5)
}

fn activate(
    button: Button,
    runner: &mut Runner,
    (controls, guide): (Option<&mut Controls>, Option<&mut Guide>),
) {
    if !button.enabled(
        runner.online.world(),
        controls.as_deref(),
        guide.as_deref().is_some_and(Guide::active),
    ) {
        return;
    }
    match button {
        Button::Invite => runner.button("/invite"),
        Button::Disband => runner.button("/disband"),
        Button::Follow => crate::group::accept(runner.online.world(), runner.outbox),
        Button::Pace { walking } => {
            if let Some(controls) = controls {
                controls.choices.walking = walking;
            }
        }
        Button::Find => {}
        Button::EndFind => {
            if let Some(guide) = guide {
                guide.end(runner.chat);
            }
        }
    }
}

/// Does what a clicked button says, while the session takes it.
pub(crate) fn press(
    mut online: ResMut<OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    (mut chat, mut asks, commands): (
        ResMut<crate::chat::ChatState>,
        ResMut<Asks>,
        Res<SlashCommands>,
    ),
    actions: crate::clicks::Clicks<Button>,
    (options, mut controls): (
        Option<Res<crate::options::OptionsState>>,
        Option<ResMut<Controls>>,
    ),
    mut guide: Option<ResMut<Guide>>,
) {
    let mut actions = actions.iter().peekable();
    if actions.peek().is_none() {
        return;
    }
    let qol = options.map_or_else(Default::default, |options| options.options.qol);
    let mut runner = Runner {
        chat: &mut chat,
        asks: &mut asks,
        commands: &commands,
        online: &mut online,
        outbox: &outbox,
        qol: &qol,
    };
    for action in actions {
        if !runner.outbox.current(runner.online.world()) {
            break;
        }
        activate(
            *action,
            &mut runner,
            (controls.as_deref_mut(), guide.as_deref_mut()),
        );
    }
}

/// Apply visibility to the authored alternatives, including transparent
/// skins. Disabled art is selected by the ordinary skin buttons system.
pub(crate) fn show(
    online: Res<OnlineState>,
    (controls, guide): (Option<Res<Controls>>, Option<Res<Guide>>),
    // Group gives Invite and Disband a Shows::WhileInvited twin, so the
    // skin owns their visibility. The Actions window's main closure below
    // creates hidden buttons that rely on this system to reveal them.
    // Giving those buttons a Shows twin would skip their checks here.
    mut buttons: Query<(&Button, &mut Visibility), Without<crate::skinned::Shows>>,
) {
    let walking = controls.is_some_and(|controls| controls.choices.walking);
    let finding = guide.as_deref().is_some_and(Guide::active);
    for (button, mut visibility) in &mut buttons {
        visibility.set_if_neq(if button.shown(online.world(), walking, finding) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The normal face sets the contrast for all states, including hover.
/// Without readable artwork the skin's supplied ink remains the base.
#[derive(Component)]
pub(crate) struct Caption(pub(crate) Color);

impl Caption {
    pub(crate) fn contrast(luminance: f32, dim: bool) -> Color {
        // Compare the contrast ratios of white and black against the face.
        let ink = if 1.05 / (luminance + 0.05) > (luminance + 0.05) / 0.05 {
            Color::WHITE
        } else {
            Color::BLACK
        };
        Self(ink).ability_ink(dim)
    }

    fn light(&self) -> bool {
        use bevy::color::Luminance;
        self.0.to_linear().luminance() > 0.5
    }

    pub(crate) fn ability_ink(&self, waiting: bool) -> Color {
        if waiting {
            let grey = if self.light() { 175 } else { 80 };
            crate::skinned::rgb([grey; 3])
        } else {
            self.0
        }
    }

    /// Use the matching light or dark third of the palette's range.
    pub(crate) fn social_ink(&self, rgb: [u8; 3]) -> Color {
        let base = if self.light() { 170 } else { 0 };
        crate::skinned::rgb(rgb.map(|channel| base + channel / 3))
    }
}

/// A centered, wrapped caption inside the authored face. The text keeps its
/// dynamic owner while the container centers its actual shaped height.
fn written(
    inner: &mut ChildSpawnerCommands,
    site: &crate::skinned::Site,
    owner: impl Bundle,
    words: &str,
    ink: Color,
) {
    let mut node = crate::skinned::at(1.0, 2.0, site.area.width - 2.0, site.area.height - 4.0);
    node.justify_content = JustifyContent::Center;
    node.align_items = AlignItems::Center;
    node.overflow = Overflow::clip();
    inner
        .spawn((
            node,
            bevy::ui::FocusPolicy::Pass,
            bevy::picking::Pickable::IGNORE,
        ))
        .with_child((
            owner,
            Caption(ink),
            crate::theme::text(words, crate::skinned::font(site.button.font), ink),
            TextLayout::new(Justify::Center, LineBreak::WordBoundary),
            Node {
                width: percent(100),
                flex_shrink: 0.0,
                ..default()
            },
            bevy::ui::FocusPolicy::Pass,
            bevy::picking::Pickable::IGNORE,
        ));
}

/// How the Actions window binds its skin's buttons: the Main page's sit,
/// stand and camp and the Combat page's attacks do what a hotbutton bound
/// to them does, and a hold picks them up; Stand is kept under Sit and the
/// one for the player's posture shows. The state-dependent main-page
/// buttons start unseen. The Socials page's buttons and the Combat and
/// Abilities pages' ability buttons show what they hold.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn tabs(&self) -> Option<crate::skinned::TabRules> {
        Some(crate::skinned::TabRules {
            named: true,
            ..Default::default()
        })
    }

    fn label(
        &self,
        name: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        (name == "ASP_CurrentSocialPageLabel")
            .then(|| crate::skinned::Labelled::carries(crate::socials::page::Number).first())
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        use crate::hud::hotbar::{self, Pickable, Source};
        use crate::outbox::Needs;
        use crate::skinned::{AttackButton, Bound, Shows, SkinButton, SlashButton};
        use eq_client_core::hotbar::Binding;
        if let Some(control) = crate::socials::page::Control::of(id) {
            let bound = Bound::carries(control).and(Needs::Nothing);
            return Some(match control {
                crate::socials::page::Control::Slot(slot) => bound
                    .face_ink(Caption::contrast)
                    .inside(move |inner, site, ink| {
                        written(inner, site, crate::socials::page::Caption(slot), "", ink);
                    }),
                crate::socials::page::Control::Turn(_) => bound,
            });
        }
        if let Some(place) = crate::abilities::AbilityButton::named(id) {
            return Some(
                Bound::carries(place)
                    .and((
                        Pickable(Source::Ability(place)),
                        Needs::Capability(Capability::Abilities),
                    ))
                    .face_ink(Caption::contrast)
                    .inside(move |inner, site, ink| {
                        written(inner, site, crate::abilities::AbilityLabel(place), "", ink);
                    }),
            );
        }
        // The button and its hotbutton run one command, from one table;
        // Melee Attack, which has none, toggles in `combat::input`.
        let bound = |binding: Binding| {
            Bound::new(binding, move |drawn, site| {
                drawn.insert((
                    crate::controls_base::Button,
                    SkinButton(site.button.look.clone()),
                    Pickable(Source::Fixed(binding)),
                    hotbar::need(Some(binding)),
                ));
                match hotbar::command(binding) {
                    Some(command) => drawn.insert(SlashButton(command)),
                    None => drawn.insert(AttackButton),
                };
            })
        };
        let main = |action: Button, binding: Option<Binding>| {
            let bound = Bound::carries(action).hidden();
            match binding {
                Some(binding) => bound.and(Pickable(Source::Fixed(binding))),
                None => bound,
            }
        };
        let bound = match id {
            "ACP_MeleeAttackButton" => bound(Binding::Attack),
            "ACP_RangeAttackButton" => bound(Binding::RangedAttack),
            "AMP_SitButton" => bound(Binding::Sit).twin(Some(Shows::WhilePlayerSits(false))),
            "AMP_StandButton" => bound(Binding::Stand).twin(Some(Shows::WhilePlayerSits(true))),
            "AMP_CampButton" => bound(Binding::Camp),
            "AMP_InviteButton" => main(Button::Invite, Some(Binding::Invite)),
            "AMP_FollowButton" => main(Button::Follow, Some(Binding::AcceptGroup)),
            "AMP_DisbandButton" => main(Button::Disband, Some(Binding::Disband)),
            "AMP_RunButton" => main(Button::Pace { walking: false }, None),
            "AMP_WalkButton" => main(Button::Pace { walking: true }, None),
            "AMP_FindButton" => main(Button::Find, None).and(Needs::Missing).dim(true),
            "AMP_EndFindButton" => main(Button::EndFind, None),
            _ => return None,
        };
        Some(
            bound
                .face_ink(Caption::contrast)
                .inside(move |inner, site, ink| {
                    written(
                        inner,
                        site,
                        (),
                        site.button.text.as_deref().unwrap_or(""),
                        ink,
                    );
                }),
        )
    }
}

#[cfg(test)]
mod tests;

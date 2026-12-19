//! Actions main-page buttons. Titanium's installed alternatives occupy the
//! same slots and are selected before painting or accepting a click.
use crate::{
    chat::ChatState, map::find::Guide, motion::Controls, online::OnlineState, outbox::Outbox,
};
use bevy::prelude::*;
use eq_client_core::{Capability, SpawnKind, world::ClientWorld};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Button {
    Invite,
    Follow,
    Disband,
    Pace { walking: bool },
    Find,
    EndFind,
}

impl Button {
    pub(super) fn shown(self, world: &ClientWorld, walking: bool, finding: bool) -> bool {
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

    pub(super) fn enabled(
        self,
        world: &ClientWorld,
        controls: Option<&Controls>,
        finding: bool,
    ) -> bool {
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

pub(super) fn activate(
    button: Button,
    online: &mut OnlineState,
    outbox: &Outbox,
    chat: &mut ChatState,
    qol: &eq_client_core::qol::Settings,
    (controls, guide): (Option<&mut Controls>, Option<&mut Guide>),
) {
    if !button.enabled(
        online.world(),
        controls.as_deref(),
        guide.as_deref().is_some_and(Guide::active),
    ) {
        return;
    }
    match button {
        Button::Invite => crate::chat::run_game_command("/invite", online, outbox, chat, qol),
        Button::Disband => crate::chat::run_game_command("/disband", online, outbox, chat, qol),
        Button::Follow => crate::group::accept(online.world(), outbox),
        Button::Pace { walking } => {
            if let Some(controls) = controls {
                controls.choices.walking = walking;
            }
        }
        Button::Find => {}
        Button::EndFind => {
            if let Some(guide) = guide {
                guide.end(chat);
            }
        }
    }
}

/// Apply visibility to the authored alternatives, including transparent
/// skins. Disabled art is selected by the ordinary skin buttons system.
pub(crate) fn show(
    online: Res<OnlineState>,
    (controls, guide): (Option<Res<Controls>>, Option<Res<Guide>>),
    // Group uses the same actions but has invitation twins of its own.
    mut buttons: Query<(&Button, &mut Visibility), Without<super::Shows>>,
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

/// Marks only captions on this window's light stone button faces.
#[derive(Component)]
pub(crate) struct Caption;

impl Caption {
    pub(crate) fn ability_ink(waiting: bool) -> Color {
        if waiting {
            Color::srgb_u8(80, 80, 80)
        } else {
            Color::BLACK
        }
    }

    /// Keep the social's chosen hue, using a dark variant on the stone face.
    pub(crate) fn social_ink(rgb: [u8; 3]) -> Color {
        crate::skinned::rgb(rgb.map(|channel| channel / 3))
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
            Caption,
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
                crate::socials::page::Control::Slot(slot) => {
                    bound.inside(move |inner, site, _ink| {
                        written(
                            inner,
                            site,
                            crate::socials::page::Caption(slot),
                            "",
                            Color::BLACK,
                        );
                    })
                }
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
                    .inside(move |inner, site, _ink| {
                        written(
                            inner,
                            site,
                            crate::abilities::AbilityLabel(place),
                            "",
                            Color::BLACK,
                        );
                    }),
            );
        }
        // The button and its hotbutton run one command, from one table;
        // Melee Attack, which has none, toggles in `combat::input`.
        let bound = |binding: Binding| {
            Bound::new(binding, move |drawn, site| {
                drawn.insert((
                    bevy::prelude::Button,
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
        let dim = bound.is_dim();
        Some(bound.inside(move |inner, site, _ink| {
            written(
                inner,
                site,
                (),
                site.button.text.as_deref().unwrap_or(""),
                Caption::ability_ink(dim),
            );
        }))
    }
}

#[cfg(test)]
mod tests;

//! The one way the client's commands leave for the session
//! ([`eq_client_state::outbox`]), and the renderer's side of it: controls
//! greyed out while the session does not offer what they need.
use crate::theme;
use bevy::prelude::*;
use eq_client_core::{Capability, world::ClientWorld};
pub(crate) use eq_client_state::outbox::*;

/// Whether the session trains alternate advancement.
pub(crate) fn aa_available(world: &ClientWorld) -> bool {
    let titanium = crate::generations::dialect(world.generation()).aa_purchases;
    titanium && world.connected() && world.can(Capability::AlternateAdvancement)
}

/// Opening the AA window never grants permission to train or activate a rank.
pub(crate) fn aa_window_available(world: &ClientWorld) -> bool {
    if !crate::generations::dialect(world.generation()).aa_profile_window {
        return aa_available(world);
    }
    world.in_world()
        && world.player().is_some_and(|player| {
            player
                .titanium_profile_expansions
                .is_some_and(|mask| mask.0 & 0x04 != 0)
                || player.titanium_aa_game_master == Some(true)
        })
}

/// The class ability that belongs to the admitted player, if any.
pub(crate) fn knight(world: &ClientWorld) -> Option<eq_client_core::knights::KnightAbility> {
    let player = world.player()?;
    eq_client_core::knights::KnightAbility::for_player(player.class, player.level)
}

/// The known disciplines in list order, empty slots skipped.
pub(crate) fn known_disciplines(world: &ClientWorld) -> impl Iterator<Item = u32> + '_ {
    world
        .player()
        .and_then(|player| player.disciplines.as_deref())
        .unwrap_or_default()
        .iter()
        .copied()
        .filter(|spell| *spell != 0)
}

/// Whether this server takes a discipline by its name.
pub(crate) fn disciplines_go_by_name(world: &ClientWorld) -> bool {
    world
        .rules()
        .is_some_and(|rules| rules.disciplines_by_name.value)
}

/// Whether a button or hotkey holding a discipline can use it: the player
/// knows it, or the server takes any by name and judges it itself.
pub(crate) fn knows_discipline(world: &ClientWorld, spell: u32) -> bool {
    disciplines_go_by_name(world) || known_disciplines(world).any(|known| known == spell)
}

/// The classes `/discipline` serves (0x46fc1b): warrior, paladin, ranger,
/// shadow knight, monk, bard, rogue, beastlord and berserker.
pub(crate) const DISCIPLINE_CLASSES: [u32; 9] = [1, 3, 4, 5, 7, 8, 9, 15, 16];

/// Whether the player may ask where a raid member is, in the zone they are in.
pub(crate) fn finds_raid_members(world: &ClientWorld) -> bool {
    crate::generations::dialect(world.generation()).raid_find_player
        && world.in_world()
        && offered(world, Capability::Raiding)
        && world.session_id().is_some()
        && world.can_find_raid_member()
}

/// What a control needs of the session: greyed out under a veil, with the
/// reason on hover, while the session does not offer it. One veil serves
/// every control, whatever it needs.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Needs {
    /// Something the session lets the player do, such as casting.
    Capability(Capability),
    /// A supported and reported corpse auto-consent value.
    AutoConsent(eq_client_core::corpses::ConsentAudience),
    /// Automatic looting requires item results, not receipt-only echoes.
    AutomaticLoot,
    /// A Titanium session offering interactive AA rank training.
    InteractiveAa,
    /// Native raid editing is restricted to the current raid leader.
    RaidLeader,
    /// Early-looter controls also require the explicit selected-looters mode.
    RaidLooter,
    /// Received raid-wide Find PC rank and expansion.
    RaidFind,
    /// Received leadership and roster permit a specific role.
    RaidDelegate(eq_client_core::raid::delegation::Role),
    /// An installed selector button whose window is gated by the client.
    Selector(crate::windows::selector::Gate),
    /// The local air simulation belongs to Titanium.
    TitaniumBreath,
    /// An ability, which the server type must also list.
    Ability(eq_client_core::abilities::Ability),
    /// The admitted player has this knight class action.
    KnightAbility(eq_client_core::knights::KnightAbility),
    /// The admitted player knows this discipline, by its spell.
    Discipline(u32),
    /// Nothing of the session, as an empty action bar slot needs: never
    /// veiled.
    Nothing,
    /// What this client does not have yet, as a skin's button for a window
    /// it lacks: never offered, and drawn in the skin's own disabled look
    /// rather than under a veil.
    Missing,
}

impl Needs {
    /// What an Options window checkbox needs of the session, if anything.
    pub(crate) fn of(toggle: eq_client_core::options::Toggle) -> Option<Self> {
        use eq_client_core::{options::Toggle, qol::Fix};
        match toggle {
            Toggle::Qol(Fix::AutoLoot) => Some(Self::AutomaticLoot),
            Toggle::FastAaPurchase => Some(Self::InteractiveAa),
            Toggle::Qol(Fix::GillsForDays) => Some(Self::TitaniumBreath),
            _ => toggle.needs().map(Self::Capability),
        }
    }

    /// Whether the session offers what the control needs.
    pub(crate) fn offered(self, world: &ClientWorld) -> bool {
        match self {
            Self::Capability(capability) => offered(world, capability),
            Self::AutoConsent(audience) => {
                offered(world, Capability::CorpseAutoConsent)
                    && world.corpse_auto_consent(audience).is_some()
            }
            Self::InteractiveAa => aa_available(world),
            Self::RaidLeader => offered(world, Capability::Raiding) && world.leads_raid(),
            Self::RaidDelegate(role) => {
                offered(world, Capability::Raiding) && world.can_delegate_raid_role(role)
            }
            Self::RaidFind => finds_raid_members(world),
            Self::RaidLooter => {
                Self::RaidLeader.offered(world)
                    && world.raid().is_some_and(|r| {
                        r.requested_loot_type
                            .map(eq_client_core::raid::LootType::value)
                            .or(r.loot_type)
                            == Some(3)
                    })
            }
            Self::Selector(gate) => gate.offered(world),
            Self::AutomaticLoot => {
                offered(world, Capability::Looting) && world.loot_continuation().automatic()
            }
            Self::Ability(ability) => {
                offered(world, Capability::Abilities) && world.ability_offered(ability)
            }
            Self::KnightAbility(ability) => {
                offered(world, Capability::KnightAbilities) && knight(world) == Some(ability)
            }
            Self::Discipline(spell) => {
                offered(world, Capability::UsingDisciplines) && knows_discipline(world, spell)
            }
            Self::TitaniumBreath => {
                crate::generations::dialect(world.generation()).breath_departure
                    && offered(world, Capability::GameplayDepartures)
            }
            Self::Nothing => true,
            Self::Missing => false,
        }
    }

    /// Why the control is greyed out while it is not offered: shown on hover.
    pub(crate) fn reason(self) -> String {
        match self {
            Self::Missing => MISSING.to_owned(),
            Self::AutomaticLoot => {
                "Automatic looting needs supported item results on this session.".to_owned()
            }
            Self::TitaniumBreath => "Local breath simulation uses the Titanium client.".to_owned(),
            Self::AutoConsent(_) => {
                "This session has not reported a supported corpse auto-consent preference."
                    .to_owned()
            }
            Self::Selector(crate::windows::selector::Gate::CombatSkills) => {
                "Your class has no combat abilities".to_owned()
            }
            Self::Capability(_)
            | Self::Selector(crate::windows::selector::Gate::Guild)
            | Self::InteractiveAa
            | Self::RaidLeader
            | Self::RaidLooter
            | Self::RaidFind
            | Self::RaidDelegate(_)
            | Self::Ability(_)
            | Self::KnightAbility(_)
            | Self::Discipline(_)
            | Self::Nothing => UNAVAILABLE.to_owned(),
        }
    }
}

/// The veil over a control the session does not offer.
#[derive(Component)]
pub(crate) struct Veil;

/// A control whose words turn grey instead, so it gets no veil.
#[derive(Component)]
pub(crate) struct Unveiled;

/// The controls just made that a veil goes over.
type Veiled = (Added<Needs>, Without<Unveiled>);

/// Puts a veil over each new control that needs something, shown only while
/// the session does not offer it. A control the client does not have yet
/// is already drawn disabled, so it gets none.
pub(crate) fn veil(mut commands: Commands, added: Query<(Entity, &Needs), Veiled>) {
    for (control, needs) in &added {
        if *needs == Needs::Missing {
            continue;
        }
        commands.entity(control).with_child((
            Veil,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: percent(100),
                height: percent(100),
                display: Display::None,
                ..default()
            },
            BackgroundColor(theme::VEIL),
            // Above the control's own icons and labels.
            ZIndex(10),
            bevy::ui::FocusPolicy::Pass,
        ));
    }
}

/// Shows each control's veil while the session does not offer what it needs
/// ([`eq_client_core::qol::Fix::GreyedControls`]). Offline, the preview
/// offers everything.
pub(crate) fn grey_out(
    (online, options): (
        Res<super::online::OnlineState>,
        Res<super::options::OptionsState>,
    ),
    controls: Query<(&Needs, &Children)>,
    mut veils: Query<&mut Node, With<Veil>>,
) {
    let greys = greys(&options);
    for (needs, children) in &controls {
        let display = if !greys || needs.offered(online.world()) {
            Display::None
        } else {
            Display::Flex
        };
        for child in children {
            if let Ok(mut node) = veils.get_mut(*child)
                && node.display != display
            {
                node.display = display;
            }
        }
    }
}

/// Whether a control for what the session does not offer is greyed out,
/// with the reason on hover.
pub(crate) const fn greys(options: &super::options::OptionsState) -> bool {
    options
        .options
        .qol
        .on(eq_client_core::qol::Fix::GreyedControls)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod hud_tests {
    use super::*;

    #[test]
    fn hud_gems_grey_out_without_casting() {
        let mut app = crate::testing::app();
        app.add_systems(Startup, |mut commands: Commands| {
            crate::hud::spawn(&mut commands);
        })
        .add_systems(Update, (veil, grey_out).chain());
        let mut world = ClientWorld::default();
        for update in [
            eq_client_core::WorldUpdate::Game(eq_client_core::WorldEvent::Entered {
                capabilities: vec![Capability::Talking],
                choices: Vec::new(),
                session_id: 4,
                zone: "qeytoqrg".into(),
                player: Box::new(crate::preview::player(
                    eq_client_core::WorldPosition::default(),
                    [None; 8],
                )),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
                zone_id: 0,
            }),
            eq_client_core::WorldUpdate::Connection(eq_client_core::world::Link::Connected),
        ] {
            world.apply(
                &update,
                std::time::Instant::now(),
                &eq_client_core::world::NoSpells,
            );
        }
        crate::online::testing::set_world(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            world,
        );
        app.update();
        app.update();
        let mut gems = app
            .world_mut()
            .query_filtered::<&Children, With<crate::hud::SpellGem>>();
        let children: Vec<Vec<Entity>> = gems
            .iter(app.world())
            .map(|children| children.to_vec())
            .collect();
        assert_eq!(children.len(), 8);
        for children in children {
            let veils: Vec<_> = children
                .iter()
                .filter_map(|child| {
                    app.world()
                        .get::<Veil>(*child)
                        .map(|_| app.world().get::<Node>(*child).unwrap().display)
                })
                .collect();
            assert_eq!(veils, [Display::Flex]);
        }
    }
}

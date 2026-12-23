//! The Pet Info window is the player's to show and close, with or without a
//! pet (eqgame.exe 0x4619cd, key command 0xa8). While the Options window's
//! Pet Window Popup is on, gaining a pet shows it and losing the pet closes
//! it (0x5422b5); with the option off neither does anything.
use super::windows::{Shown, WindowId};
use crate::chat::commands::{Handled, Line};
use bevy::prelude::*;
use eq_client_state::{ask, asks::Asks};

/// The program's line on targeting the player's pet (eqgame.exe 0x49975b,
/// command 0xf, read R49-22a).
const TARGETED_PET: u32 = 0x3330;
/// Its line when the player has no pet to target.
const NO_PET: u32 = 0x3323;

/// What `/pet target` found, for [`say_pet_target`] to answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PetTargeted {
    /// The pet is the target now.
    Found,
    /// The player has no pet to target.
    None,
}

/// Routes /pet target through the ordinary selection path. The program
/// keeps this order local: it targets the spawn the player owns and says
/// so, or says there is none, and sends no pet order (command 0xf, read
/// R49-22a). That the word is "target" is inferred (row 22a-iii).
fn target_command(
    input: &str,
    online: &mut super::online::OnlineState,
    outbox: &super::outbox::Outbox,
) -> Option<Result<PetTargeted, String>> {
    let mut words = input.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case("/pet") || !words.next()?.eq_ignore_ascii_case("target")
    {
        return None;
    }
    Some((|| {
        // This refusal is ours: what the program does with words after
        // the order is unread (inferred, row 22a-iii).
        if words.next().is_some() {
            return Err("Use /pet target without arguments".into());
        }
        let world = online.world();
        let Some(pet) = world
            .pet()
            .filter(|pet| world.can_see(&pet.state))
            .and(world.pet_intent())
        else {
            return Ok(PetTargeted::None);
        };
        super::target::try_select(online, outbox, Some(pet.spawn_id), Some(pet))
            .map(|()| PetTargeted::Found)
            .map_err(|refusal| refusal.text().to_owned())
    })())
}

ask!(PetTargeted, Replaces, SessionEnds, AnyWorld);

/// `/pet target`, typed or on a button. The other pet orders go to the
/// session.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    Some(match target_command(line.text, line.online, line.outbox)? {
        Ok(targeted) => line.ask(targeted),
        Err(reason) => Err(reason.into()),
    })
}

/// Says the program's line for a `/pet target`: the installation's words,
/// or this client's own where the installation lacks them.
pub(crate) fn say_pet_target(
    (mut chat, mut asks): (ResMut<crate::chat::ChatState>, ResMut<Asks>),
    messages: Option<Res<crate::hud::messages::Messages>>,
) {
    let Some(targeted) = asks.take::<PetTargeted>() else {
        return;
    };
    let (id, fallback) = match targeted {
        PetTargeted::Found => (TARGETED_PET, "You target your pet."),
        PetTargeted::None => (NO_PET, "You do not have a pet."),
    };
    let said = messages.as_deref().map_or_else(
        || crate::chat::Said::own(fallback),
        |messages| messages.said_or(id, &[], fallback),
    );
    chat.history.push(crate::chat::system_line(said));
}

/// Shows the pet window for a new pet and closes it after the last one,
/// while the Pet Window Popup option is on. In between it is the player's:
/// their key, the selector and the close box show and close it. The retained
/// admission's pet still counts during a temporary interruption.
pub(super) fn window(
    online: Res<super::online::OnlineState>,
    options: Res<super::options::OptionsState>,
    mut shown: ResMut<Shown>,
    mut had: Local<Option<(u64, u16, u64)>>,
) {
    let world = online.world();
    if shown
        .bypass_change_detection()
        .available(WindowId::PetInfo, world.in_world())
    {
        shown.set_changed();
    }
    let pet = match (world.session_id(), world.player()) {
        (Some(session_id), Some(player)) if !world.ended() && !world.is_dead() => world
            .pet_of(player.spawn_id)
            .map(|pet| (session_id, pet.state.spawn_id, pet.revision)),
        _ => None,
    };
    if pet == *had {
        return;
    }
    *had = pet;
    if !options.options.pet_window_popup {
        return;
    }
    if pet.is_some() {
        shown.open(WindowId::PetInfo);
    } else {
        shown.close(WindowId::PetInfo);
    }
}

/// Registers the pet window: a pet's arrival shows it, and the pet's
/// target is said before any frame is drawn.
pub(crate) struct PetPlugin;

impl Plugin for PetPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                window.in_set(crate::Slot::Answers),
                say_pet_target.in_set(crate::Slot::Opening),
            ),
        );
    }
}

/// How the Pet Info window binds its skin's buttons: each command as
/// `/pet` gives it, Sit and Stand kept in one place with the one that does
/// something shown, and the pet's buff slots, each shown only while it
/// holds a buff.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::{Bound, Shows};
        if let Some(slot) = id
            .strip_prefix("PetBuff")
            .and_then(|slot| slot.parse::<usize>().ok())
        {
            return Some(
                Bound::new(("PetBuff", slot), move |drawn, _| {
                    drawn.insert((Shows::PetBuff(slot), Visibility::Hidden));
                })
                .stacked(u32::try_from(slot).ok())
                .sets_picture()
                .inside(move |inner, site, _| {
                    let (place, size) = crate::skinned::buff_icon_place(site.button, site.area);
                    inner.spawn(crate::spell_icons::artwork_at(
                        crate::spell_icons::Source::PetBuff(slot),
                        place,
                        size,
                    ));
                }),
            );
        }
        Some(
            eq_client_core::pet::BUTTONS
                .iter()
                .find(|(button, _)| *button == id)
                .map_or_else(Bound::nothing, |(_, command)| {
                    crate::skinned::runs(command).twin(match *command {
                        "/pet stand up" => Some(Shows::WhilePetSits(true)),
                        "/pet sit down" => Some(Shows::WhilePetSits(false)),
                        _ => None,
                    })
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::windows::{Shown, WindowId};
    use crate::online::{OnlineState, testing};
    use bevy::prelude::*;
    use eq_client_core::pets::PetAnswer;
    use eq_client_core::{WorldEvent, world::Link};
    use eq_client_core::{ZoningAnswer, stamp::Admitted};
    use eq_client_core::{stamp::Stamp, stamp::Stamped, targets::TargetCommand};

    #[test]
    fn pet_target_uses_normal_selection_and_rejects_an_invisible_pet() {
        use eq_client_core::ClientCommand;
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        let (sender, receiver) = std::sync::mpsc::sync_channel(4);
        let outbox = crate::outbox::Outbox::new(Some(sender));
        let qol = eq_client_core::qol::Settings::default();
        let target_pet = |online: &mut OnlineState| {
            crate::chat::commands::testing::game("/PeT  TaRgEt", online, &outbox, &qol)
        };
        // With no pet the program says so (0x3323) and sends nothing.
        assert_eq!(
            super::target_command("/PeT  TaRgEt", &mut online, &outbox),
            Some(Ok(super::PetTargeted::None))
        );
        target_pet(&mut online).unwrap();
        assert!(receiver.try_recv().is_err());

        testing::spawn_entry(&mut online, 8, testing::pet(8, 7));
        let identity = eq_client_core::pets::PetIdentity {
            spawn_id: 8,
            revision: 2,
        };
        testing::news(
            &mut online,
            [WorldEvent::PetAnswer(Admitted {
                session_id: 1,
                event: PetAnswer::Own {
                    pet: Some(identity),
                },
            })],
        );
        target_pet(&mut online).unwrap();
        assert!(
            matches!(receiver.try_recv().unwrap(), ClientCommand::Target(Stamped { stamp: Stamp { session_id: 1, .. }, command: TargetCommand::Select { spawn_id: Some(8), expected_pet: Some(pet), .. } }) if pet == identity)
        );
        assert_eq!(online.world().target().selected, Some(8));
        testing::news(
            &mut online,
            [WorldEvent::Visibility {
                spawn_id: 8,
                state: eq_client_core::vision::Invisibility::Titanium(1),
            }],
        );
        assert_eq!(
            super::target_command("/pet target", &mut online, &outbox),
            Some(Ok(super::PetTargeted::None))
        );
        assert!(receiver.try_recv().is_err());
    }

    /// A `/pet target` answers with the program's line, in this client's
    /// own words where the installation has no string table (read R49-22a).
    #[test]
    fn pet_target_says_the_programs_line() {
        for (targeted, fallback) in [
            (super::PetTargeted::Found, "You target your pet."),
            (super::PetTargeted::None, "You do not have a pet."),
        ] {
            let mut app = App::new();
            app.init_resource::<crate::chat::ChatState>()
                .init_resource::<eq_client_state::asks::Asks>();
            app.add_systems(Update, super::say_pet_target);
            app.world_mut()
                .resource_mut::<eq_client_state::asks::Asks>()
                .ask(targeted);
            app.update();
            assert_eq!(
                crate::chat::commands::testing::waiting::<super::PetTargeted>(&app),
                None
            );
            let chat = app.world().resource::<crate::chat::ChatState>();
            let said = format!(
                "{:?}",
                chat.history.lines(eq_client_core::chat::ChatTab::All)
            );
            assert!(said.contains(fallback), "{said}");
        }
    }

    fn pet_frames(app: &mut App) -> usize {
        let mut frames = app.world_mut().query::<&WindowId>();
        frames
            .iter(app.world())
            .filter(|id| **id == WindowId::PetInfo)
            .count()
    }

    fn window_app() -> App {
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some("installation".into());
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        app.insert_resource(online)
            .add_systems(Update, (super::window, crate::item_slots::frames).chain());
        app
    }

    fn spawn_pet(app: &mut App) {
        testing::spawn_entry(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            8,
            testing::pet(8, 7),
        );
    }

    #[test]
    fn a_pet_buff_slot_shows_only_while_it_holds_a_buff() {
        use eq_client_core::pets::{PetBuff, PetBuffs};
        let mut app = crate::testing::app();
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        testing::spawn_entry(&mut online, 8, testing::pet(8, 7));
        testing::news(
            &mut online,
            [WorldEvent::PetBuffs(PetBuffs {
                pet: 8,
                slots: vec![
                    Some(PetBuff {
                        spell_id: 278,
                        ticks: 5,
                    }),
                    None,
                ],
            })],
        );
        app.insert_resource(online)
            .add_systems(Update, crate::readouts::show);
        let shows = |slot| (crate::skinned::Shows::PetBuff(slot), Visibility::Hidden);
        let held = app.world_mut().spawn(shows(0)).id();
        let empty = app.world_mut().spawn(shows(1)).id();
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(held),
            Some(&Visibility::Inherited)
        );
        assert_eq!(
            app.world().get::<Visibility>(empty),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    fn the_pet_window_opens_with_a_pet_and_closes_when_it_is_gone() {
        let mut app = window_app();
        app.update();
        assert_eq!(pet_frames(&mut app), 0);
        spawn_pet(&mut app);
        app.update();
        assert_eq!(pet_frames(&mut app), 1);
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Despawn(8)],
        );
        app.update();
        assert_eq!(pet_frames(&mut app), 0);
    }

    #[test]
    fn same_admission_resume_preserves_the_pet_windows_visibility_choice() {
        let mut app = window_app();
        spawn_pet(&mut app);
        app.update();
        assert_eq!(pet_frames(&mut app), 1);

        // First the window is open, then the player closes it with its close box.
        for shown_frames in [1, 0] {
            if shown_frames == 0 {
                app.world_mut()
                    .resource_mut::<Shown>()
                    .dismiss(WindowId::PetInfo);
                app.update();
                assert_eq!(pet_frames(&mut app), 0);
            }
            testing::link(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                Link::Zoning,
            );
            app.update();
            assert_eq!(pet_frames(&mut app), 0);
            assert_eq!(
                app.world().resource::<Shown>().is_open(WindowId::PetInfo),
                shown_frames == 1
            );
            assert!(
                app.world()
                    .resource::<OnlineState>()
                    .world()
                    .pet()
                    .is_none()
            );

            testing::link(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                Link::Connected,
            );
            app.update();
            assert_eq!(pet_frames(&mut app), shown_frames);
        }

        // A new incarnation still honors the popup option if the ID is reused.
        spawn_pet(&mut app);
        app.update();
        assert_eq!(pet_frames(&mut app), 1);
    }

    #[test]
    fn a_new_admission_opens_pet_info_after_death() {
        let mut app = window_app();
        spawn_pet(&mut app);
        app.update();
        app.world_mut()
            .resource_mut::<Shown>()
            .dismiss(WindowId::PetInfo);
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::ZoningAnswer(Admitted {
                session_id: 1,
                event: ZoningAnswer::DeathBind,
            })],
        );
        app.update();
        assert!(!app.world().resource::<Shown>().is_open(WindowId::PetInfo));

        testing::admit(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            2,
            testing::player(7),
        );
        spawn_pet(&mut app);
        app.update();
        assert_eq!(pet_frames(&mut app), 1);
    }

    #[test]
    fn without_the_popup_the_pet_window_is_only_the_players() {
        let mut app = window_app();
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .pet_window_popup = false;
        spawn_pet(&mut app);
        app.update();
        assert_eq!(pet_frames(&mut app), 0);
        // The player's key or the selector shows it, and its close box
        // closes it again.
        app.world_mut()
            .resource_mut::<Shown>()
            .open(WindowId::PetInfo);
        app.update();
        assert_eq!(pet_frames(&mut app), 1);
        app.world_mut()
            .resource_mut::<Shown>()
            .dismiss(WindowId::PetInfo);
        app.update();
        assert_eq!(pet_frames(&mut app), 0);
        // Shown again, it stays when the pet is gone.
        app.world_mut()
            .resource_mut::<Shown>()
            .open(WindowId::PetInfo);
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Despawn(8)],
        );
        app.update();
        assert_eq!(pet_frames(&mut app), 1);
    }

    /// The window is the player's to show with no pet (eqgame.exe 0x4619cd,
    /// key command 0xa8), and a pet arriving leaves it showing.
    #[test]
    fn the_player_shows_the_pet_window_without_a_pet() {
        let mut app = window_app();
        app.update();
        assert_eq!(pet_frames(&mut app), 0);
        app.world_mut()
            .resource_mut::<Shown>()
            .open(WindowId::PetInfo);
        app.update();
        assert_eq!(pet_frames(&mut app), 1);
        spawn_pet(&mut app);
        app.update();
        assert_eq!(pet_frames(&mut app), 1);
        // The pet's loss closes it while the popup option is on.
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Despawn(8)],
        );
        app.update();
        assert_eq!(pet_frames(&mut app), 0);
    }
}

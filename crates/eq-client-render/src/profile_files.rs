//! The files this client keeps in the user's settings directory
//! ([`eq_client_state::profile_files`]), and the system that keeps the
//! settings profile on the character playing.
use bevy::prelude::*;
pub(crate) use eq_client_state::profile_files::*;

/// Keeps [`Profile`] on the character playing and their world, changing it
/// only when either changes.
pub(crate) fn follow(online: Res<crate::online::OnlineState>, mut profile: ResMut<Profile>) {
    if !profile.is_for(online.world()) {
        *profile = Profile::of(online.world());
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;
    use crate::online::{OnlineState, testing};

    #[test]
    fn the_profile_changes_only_when_the_character_or_world_does() {
        let mut app = App::new();
        app.init_resource::<Profile>()
            .insert_resource(OnlineState::new(true))
            .add_systems(Update, follow);
        app.update();
        assert_eq!(app.world().resource::<Profile>().names(), None);
        // The world names itself, and a character enters it.
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            testing::news(
                &mut online,
                [eq_client_core::WorldEvent::WorldName {
                    short_name: "testworld".into(),
                }],
            );
            testing::admit(&mut online, 1, testing::player(7));
        }
        app.update();
        let entered = app
            .world()
            .resource::<Profile>()
            .names()
            .map(|(_, world)| world);
        assert_eq!(entered, Some("testworld"));
        // Another frame with the same character changes nothing.
        let tick = app.world().resource_ref::<Profile>().last_changed();
        app.update();
        assert_eq!(app.world().resource_ref::<Profile>().last_changed(), tick);
    }
}

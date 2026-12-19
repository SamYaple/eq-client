//! How large the installed client draws a spawn's model.

/// How the installed client draws a spawn's model: the size it draws it by
/// and the scale of its mesh as authored, by the client's rule
/// ([`eq_client_assets::scale::ModelScale`]), with what the zone's header
/// says ([`eq_client_core::world::ClientWorld::classic_model_scale_flag`]).
/// The player, other spawns and corpses all take it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    /// The size sent, or the race's default, as the client draws by it.
    pub size: f32,
    /// How many times its authored size the model is drawn.
    pub scale: f32,
}

impl Drawn {
    /// How `client` draws a spawn of this race, gender and sent size in the
    /// zone `world` is in.
    #[must_use]
    pub fn of(
        client: eq_client_assets::ui::InstalledClient,
        world: &eq_client_core::world::ClientWorld,
        (race, gender, size): (u32, u32, f32),
    ) -> Self {
        Self::by(
            client,
            world.classic_model_scale_flag(),
            (race, gender, size),
        )
    }

    /// How `client` draws a spawn of this race, gender and sent size in a
    /// zone whose header sent this classic model scale flag.
    #[must_use]
    pub fn by(
        client: eq_client_assets::ui::InstalledClient,
        flag: Option<u32>,
        (race, gender, size): (u32, u32, f32),
    ) -> Self {
        let rule = client.model_scale();
        let zone = eq_client_assets::scale::ZoneScale {
            classic_reduced: flag.is_some_and(|flag| flag != 0),
        };
        Self {
            size: rule.size(race, gender, size),
            scale: rule.drawn_scale(race, gender, size, zone),
        }
    }

    /// How far under its reported position its soles hang, in world units.
    #[must_use]
    pub fn feet(self) -> f32 {
        eq_client_core::drawn_feet_offset(self.scale)
    }
}

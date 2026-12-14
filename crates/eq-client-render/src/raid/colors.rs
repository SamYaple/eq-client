//! Raid class preferences use the shared accept/cancel color dialog.
use crate::{
    online::OnlineState,
    options::OptionsState,
    windows::{Shown, WindowId},
};
use bevy::prelude::*;

/// Class IDs in the authored Raid Options swatch order.
const CLASSES: [u8; 16] = [8, 15, 2, 6, 14, 13, 7, 11, 3, 4, 9, 5, 10, 1, 12, 16];

#[derive(Component)]
pub(crate) struct Swatch(pub(crate) u8);
#[derive(Component)]
pub(crate) struct PaintSwatch(pub(crate) u8);
/// Only the class column is recolored; names, levels and ranks retain their skin ink.
#[derive(Component)]
pub(crate) struct ClassText(pub(crate) u8);

pub(crate) fn swatch(id: &str) -> Option<u8> {
    id.strip_prefix("RAIDOPTIONS_ClassColor")?
        .parse()
        .ok()
        .filter(|index| *index < 16)
}
fn color(options: Option<&OptionsState>, index: usize) -> Color {
    let [r, g, b] = options
        .and_then(|state| state.options.raid_class_colors.get(index))
        .copied()
        .unwrap_or([255; 3]);
    Color::srgb_u8(r, g, b)
}
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
pub(crate) fn buttons(
    clicks: crate::clicks::Clicks<Swatch>,
    online: Res<OnlineState>,
    shown: Res<Shown>,
    options: Res<OptionsState>,
    mut picker: ResMut<crate::map::Picker>,
) {
    if !shown.displayed(WindowId::RaidOptions)
        || !online.world().can(eq_client_core::Capability::Raiding)
    {
        return;
    }
    for Swatch(index) in clicks.iter() {
        if let Some(rgb) = options.options.raid_class_colors.get(usize::from(*index)) {
            picker.open_raid(*index, *rgb, &online);
        }
    }
}
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
fn paint(
    options: Option<Res<OptionsState>>,
    mut cells: Query<(&ClassText, &mut TextColor)>,
    mut swatches: Query<(&PaintSwatch, &mut BackgroundColor)>,
) {
    for (ClassText(class), mut ink) in &mut cells {
        let index = CLASSES.iter().position(|known| known == class);
        ink.set_if_neq(TextColor(
            index.map_or(Color::WHITE, |index| color(options.as_deref(), index)),
        ));
    }
    for (PaintSwatch(index), mut background) in &mut swatches {
        background.set_if_neq(BackgroundColor(color(
            options.as_deref(),
            usize::from(*index),
        )));
    }
}
pub(super) fn install(app: &mut App) {
    app.add_systems(Update, buttons.in_set(crate::Slot::Buttons))
        .add_systems(Update, paint.in_set(crate::Slot::Fill).after(super::fill));
}

/// How the Raid options window binds its class colour swatches: each opens
/// the shared accept/cancel picker, and is painted in its class's colour.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn drop_down(
        &self,
        id: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Choosing> {
        (id == "RAIDOPTIONS_SetLootTypeCombo").then_some(crate::skinned::Choosing::RaidLoot)
    }
    fn list(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Listing> {
        (id == "RAIDOPTIONS_LooterList").then_some(crate::skinned::Listing::Raid(
            crate::raid::RaidList::Looters,
        ))
    }

    fn label(
        &self,
        name: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        (name == "RAIDOPTIONS_CurrentLootType")
            .then(|| crate::skinned::Labelled::carries(crate::raid::details::Mode).first())
    }

    fn button(&self, id: &str, _owner: WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::{Bound, SkinButton, at};
        let index = swatch(id)?;
        Some(
            Bound::new(("RaidClass", index), move |drawn, site| {
                drawn.insert((
                    Button,
                    Swatch(index),
                    SkinButton(site.button.look.clone()),
                    crate::outbox::Needs::Capability(eq_client_core::Capability::Raiding),
                ));
            })
            .inside(move |inner, site, _| {
                inner.spawn((
                    PaintSwatch(index),
                    BackgroundColor(Color::WHITE),
                    bevy::ui::FocusPolicy::Pass,
                    at(
                        2.0,
                        2.0,
                        (site.area.width - 4.0).max(0.0),
                        (site.area.height - 4.0).max(0.0),
                    ),
                ));
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raid_class_preference_repaints_only_the_class_column_without_replacing_rows() {
        let mut app = crate::testing::app();
        app.init_resource::<OptionsState>();
        app.world_mut()
            .resource_mut::<OptionsState>()
            .options
            .raid_class_colors[13] = [4, 5, 6];
        app.world_mut()
            .resource_mut::<OptionsState>()
            .options
            .raid_class_colors[0] = [7, 8, 9];
        let warrior = app
            .world_mut()
            .spawn((ClassText(1), TextColor::default()))
            .id();
        let bard = app
            .world_mut()
            .spawn((ClassText(8), TextColor::default()))
            .id();
        let unknown = app
            .world_mut()
            .spawn((ClassText(250), TextColor::default()))
            .id();
        let name = app
            .world_mut()
            .spawn(TextColor(Color::srgb_u8(9, 10, 11)))
            .id();
        let swatch = app
            .world_mut()
            .spawn((PaintSwatch(13), BackgroundColor::default()))
            .id();
        app.add_systems(Update, paint);
        app.update();
        assert_eq!(
            app.world().get::<TextColor>(warrior).unwrap().0,
            Color::srgb_u8(4, 5, 6)
        );
        assert_eq!(
            app.world().get::<TextColor>(bard).unwrap().0,
            Color::srgb_u8(7, 8, 9)
        );
        assert_eq!(
            app.world().get::<TextColor>(unknown).unwrap().0,
            Color::WHITE
        );
        assert_eq!(
            app.world().get::<TextColor>(name).unwrap().0,
            Color::srgb_u8(9, 10, 11)
        );
        app.world_mut()
            .resource_mut::<OptionsState>()
            .options
            .raid_class_colors[13] = [20, 30, 40];
        app.update();
        assert_eq!(
            app.world().get::<TextColor>(warrior).unwrap().0,
            Color::srgb_u8(20, 30, 40)
        );
        assert_eq!(
            app.world().get::<BackgroundColor>(swatch).unwrap().0,
            Color::srgb_u8(20, 30, 40)
        );
    }
}

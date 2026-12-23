//! The Advanced Display window's list of what the graphics card offers. The
//! original names the card, says whether hardware or software does its
//! transform and lighting, and gives the versions of the vertex and pixel
//! shaders the card reports (0x4d47d8). This client's graphics libraries
//! report no such versions, so it names the library and the card's driver in
//! their place (labelled departure `card-list-names-driver`).
use crate::theme;
use bevy::{prelude::*, render::renderer::RenderAdapterInfo};
use wgpu::{AdapterInfo, DeviceType};

/// The list, by the name the skins give it.
pub(crate) const CARD_LIST: &str = "ADOW_CardFeaturesListbox";

/// The list's rows, filled once.
#[derive(Component)]
pub(crate) struct CardRows;

/// Fills a newly drawn list with what the renderer knows of its card.
pub(crate) fn fill(
    mut commands: Commands,
    card: Option<Res<RenderAdapterInfo>>,
    lists: Query<Entity, Added<CardRows>>,
) {
    let Some(card) = card else {
        return;
    };
    for list in &lists {
        commands.entity(list).with_children(|rows| {
            for words in lines(&card) {
                // A card's name is often wider than the list, so it wraps.
                rows.spawn((
                    theme::text(words, theme::Size::Small, theme::INK_BRIGHT),
                    Node {
                        flex_shrink: 0.0,
                        ..default()
                    },
                ));
            }
        });
    }
}

/// What the list says of this card.
fn lines(card: &AdapterInfo) -> Vec<String> {
    let work = if card.device_type == DeviceType::Cpu {
        "Software transform and lighting"
    } else {
        "Hardware transform and lighting"
    };
    let library = match card.backend {
        wgpu::Backend::Vulkan => "Vulkan",
        wgpu::Backend::Dx12 => "Direct3D 12",
        wgpu::Backend::Metal => "Metal",
        wgpu::Backend::Gl => "OpenGL",
        wgpu::Backend::Noop | wgpu::Backend::BrowserWebGpu => "",
    };
    // Vulkan names the driver's maker and gives its version apart; Direct3D
    // gives the version alone, as the driver's name.
    let driver = [&card.driver_info, &card.driver]
        .into_iter()
        .find(|said| !said.is_empty())
        .map(|version| format!("Driver {version}"));
    [card.name.clone(), work.to_owned(), library.to_owned()]
        .into_iter()
        .chain(driver)
        .filter(|line| !line.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(driver: &str, driver_info: &str) -> AdapterInfo {
        AdapterInfo {
            name: "Test Card".to_owned(),
            driver: driver.to_owned(),
            driver_info: driver_info.to_owned(),
            ..AdapterInfo::new(DeviceType::DiscreteGpu, wgpu::Backend::Vulkan)
        }
    }

    #[test]
    fn the_list_names_the_card_its_library_and_its_driver() {
        assert_eq!(
            lines(&card("Maker", "560.94")),
            [
                "Test Card",
                "Hardware transform and lighting",
                "Vulkan",
                "Driver 560.94"
            ]
        );
        let direct = AdapterInfo {
            backend: wgpu::Backend::Dx12,
            device_type: DeviceType::Cpu,
            ..card("32.0.15.6094", "")
        };
        assert_eq!(
            lines(&direct)[1..],
            [
                "Software transform and lighting",
                "Direct3D 12",
                "Driver 32.0.15.6094"
            ]
        );
        assert_eq!(lines(&card("", "")).len(), 3);
    }
}

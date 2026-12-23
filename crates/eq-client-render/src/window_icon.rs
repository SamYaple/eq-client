//! The window's icon, which the window system shows in the title bar and on
//! the taskbar. Bevy's `Window` has none, so the window system's own window
//! is given it: before the first frame, and again when the window moves to a
//! display of another scale, as each scale shows icons of another size.
use bevy::{
    ecs::system::NonSendMarker,
    prelude::*,
    window::{PrimaryWindow, WindowScaleFactorChanged},
};
use winit::window::Icon;

pub(crate) fn install(app: &mut App) {
    app.add_systems(PreStartup, set).add_systems(
        Update,
        set.run_if(on_message::<WindowScaleFactorChanged>)
            .in_set(crate::Stage::Begin),
    );
}

/// Gives the window its icon. The window system's windows live on the main
/// thread.
fn set(windows: Query<Entity, With<PrimaryWindow>>, _main_thread: NonSendMarker) {
    let Ok(window) = windows.single() else {
        return;
    };
    bevy::winit::WINIT_WINDOWS.with_borrow(|winit| {
        if let Some(window) = winit.get_window(window) {
            #[cfg(windows)]
            {
                use winit::platform::windows::WindowExtWindows;
                window.set_window_icon(resource(16, window.scale_factor()));
                window.set_taskbar_icon(resource(32, window.scale_factor()));
            }
            #[cfg(not(windows))]
            window.set_window_icon(picture());
        }
    });
}

/// The icon the program's file carries (`apps/eq-client/windows_version.rs`),
/// for a place that shows it `size` pixels wide at normal scale. Windows
/// picks the drawing made for that size. `None` in a program without one.
#[cfg(windows)]
fn resource(size: u32, scale: f64) -> Option<Icon> {
    use winit::platform::windows::IconExtWindows;
    let size = winit::dpi::LogicalSize::new(size, size).to_physical(scale);
    Icon::from_resource(1, Some(size)).ok()
}

/// The icon as one picture, which other window systems scale themselves.
#[cfg(not(windows))]
fn picture() -> Option<Icon> {
    let picture = image::load_from_memory(include_bytes!("window_icon.png"))
        .ok()?
        .into_rgba8();
    let (width, height) = picture.dimensions();
    Icon::from_rgba(picture.into_raw(), width, height).ok()
}

#[cfg(all(test, not(windows)))]
mod tests {
    #[test]
    fn the_picture_is_an_icon() {
        assert!(super::picture().is_some());
    }
}

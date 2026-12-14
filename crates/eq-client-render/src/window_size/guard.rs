//! Admit incoming Windows extents and the project's two physical-size writes.
//!
//! Windows winit returns no synchronous size from Last's native request and
//! buffers reentrant resize callbacks until the app callback returns. Other
//! backends (including Wayland's immediate return) need a separate boundary
//! review. This does not intercept arbitrary later field writes or replace
//! Bevy's rendering-error/device-recovery policy.
use bevy::{
    camera::CameraUpdateSystems,
    ecs::{entity::EntityHashMap, message::MessageUpdateSystems, system::SystemParam},
    picking::PickingSystems,
    prelude::*,
    render::renderer::RenderDevice,
    window::{WindowResized, WindowResolution},
};
use std::num::NonZeroU32;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Entry {
    current: UVec2,
    limit: u32,
    accepted: Option<UVec2>,
}

#[derive(Resource, Default)]
pub(super) struct History {
    windows: EntityHashMap<Entry>,
    limit: Option<u32>,
    #[cfg(test)]
    pub(super) stats: Stats,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Stats {
    pub(super) incoming_runs: usize,
    pub(super) visits: usize,
    pub(super) checks: usize,
    pub(super) entry_writes: usize,
    pub(super) history_writes: usize,
    pub(super) rejections: usize,
    pub(super) repairs: usize,
}

#[cfg(test)]
impl History {
    pub(super) fn accepted(&self, entity: Entity) -> Option<UVec2> {
        self.windows.get(&entity).and_then(|entry| entry.accepted)
    }

    pub(super) fn contains(&self, entity: Entity) -> bool {
        self.windows.contains_key(&entity)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }
}

struct ExtentPlugin;

pub(super) fn install(app: &mut App) {
    if !app.is_plugin_added::<ExtentPlugin>() {
        app.add_plugins(ExtentPlugin);
    }
}

impl Plugin for ExtentPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<History>()
            .add_message::<WindowResized>();
        // Other backends retain their existing behavior until their Last
        // synchronization has an equally bounded contract. Synthetic tests
        // can supply limits without a renderer or a native window.
        if cfg!(target_os = "windows") || cfg!(test) {
            app.add_systems(
                First,
                incoming
                    .after(MessageUpdateSystems)
                    .before(PickingSystems::Input),
            )
            .add_systems(PostStartup, incoming.before(CameraUpdateSystems))
            .add_observer(inserted)
            .add_observer(removed);
        }
    }
}

fn fits(size: UVec2, limit: NonZeroU32) -> bool {
    size.x <= limit.get() && size.y <= limit.get()
}

fn nonzero(size: UVec2) -> bool {
    size.x != 0 && size.y != 0
}

fn recover(last: Option<UVec2>, limit: NonZeroU32) -> UVec2 {
    last.filter(|size| nonzero(*size) && fits(*size, limit))
        .unwrap_or_else(|| {
            WindowResolution::default()
                .physical_size()
                .max(UVec2::ONE)
                .min(UVec2::splat(limit.get()))
        })
}

/// A private physical-pair policy shared by incoming and explicit project writes.
#[derive(SystemParam)]
pub(crate) struct Bounds<'w> {
    device: Option<Res<'w, RenderDevice>>,
    #[cfg(test)]
    synthetic: Option<Res<'w, super::tests::guard::SyntheticLimit>>,
    history: ResMut<'w, History>,
    resized: MessageWriter<'w, WindowResized>,
}

impl Bounds<'_> {
    fn limit(&self) -> Option<NonZeroU32> {
        let limit = self
            .device
            .as_ref()
            .filter(|_| cfg!(target_os = "windows"))
            .map(|device| device.limits().max_texture_dimension_2d);
        #[cfg(test)]
        let limit = self.synthetic.as_ref().map_or(limit, |value| value.0);
        limit.and_then(NonZeroU32::new)
    }

    fn admit(&mut self, entity: Entity, requested: UVec2) -> UVec2 {
        let Some(limit) = self.limit() else {
            // No device/usable limit means no invented bound or safe history.
            return requested;
        };
        let old = self.history.windows.get(&entity).copied();
        if old.is_some_and(|entry| entry.current == requested && entry.limit == limit.get()) {
            return requested;
        }
        #[cfg(test)]
        {
            self.history.stats.checks += 1;
        }
        let last = old.and_then(|entry| entry.accepted);
        let size = if fits(requested, limit) {
            requested
        } else {
            #[cfg(test)]
            {
                self.history.stats.rejections += 1;
            }
            recover(last, limit)
        };
        let accepted = if nonzero(size) { Some(size) } else { last };
        let next = Entry {
            // Cache the actual admitted pair, never the rejected input. An
            // identical bad native write on a later update must be rejected.
            current: size,
            limit: limit.get(),
            accepted,
        };
        if old != Some(next) {
            self.history.windows.insert(entity, next);
            #[cfg(test)]
            {
                self.history.stats.entry_writes += 1;
                if last != accepted {
                    self.history.stats.history_writes += 1;
                }
            }
        }
        size
    }

    fn repaired(&mut self, entity: Entity, window: &Window) {
        // Keep the raw received payload intact. Camera systems read these
        // IDs, then refresh their target info from the repaired component.
        self.resized.write(WindowResized {
            window: entity,
            width: window.width(),
            height: window.height(),
        });
        #[cfg(test)]
        {
            self.history.stats.repairs += 1;
        }
    }

    /// Admit a producer's requested pair before it ever enters the component.
    pub(crate) fn set(&mut self, entity: Entity, window: &mut Window, requested: UVec2) {
        let size = self.admit(entity, requested);
        if size != window.resolution.physical_size() {
            window.resolution.set_physical_resolution(size.x, size.y);
            if size != requested {
                self.repaired(entity, window);
            }
        }
    }
}

fn check(entity: Entity, window: &mut Mut<'_, Window>, bounds: &mut Bounds<'_>) {
    let current = window.resolution.physical_size();
    let size = bounds.admit(entity, current);
    if size != current {
        // Do not mutably dereference an unchanged Window merely to inspect it.
        window.resolution.set_physical_resolution(size.x, size.y);
        bounds.repaired(entity, window);
    }
}

#[allow(clippy::needless_pass_by_value)]
fn incoming(mut bounds: Bounds, mut windows: Query<(Entity, &mut Window)>) {
    #[cfg(test)]
    {
        bounds.history.stats.incoming_runs += 1;
    }
    let limit = bounds.limit().map(NonZeroU32::get);
    let changed = bounds.history.limit != limit;
    if changed {
        bounds.history.limit = limit;
    }
    if limit.is_none() {
        return;
    }
    for (entity, mut window) in &mut windows {
        #[cfg(test)]
        {
            bounds.history.stats.visits += 1;
        }
        // Insertions have their own check; a newly available or different
        // limit checks every row. Stable windows need no history lookup.
        if changed || window.is_changed() {
            check(entity, &mut window, &mut bounds);
        }
    }
}

#[allow(clippy::needless_pass_by_value)]
fn inserted(event: On<Insert, Window>, mut bounds: Bounds, mut windows: Query<&mut Window>) {
    if let Ok(mut window) = windows.get_mut(event.entity) {
        check(event.entity, &mut window, &mut bounds);
    }
}

#[allow(clippy::needless_pass_by_value)]
fn removed(event: On<Remove, Window>, mut history: ResMut<History>) {
    // Immediate cleanup works even without a device and before a same-entity
    // reinsertion. No per-frame retain scan or delayed stale cleanup is needed.
    history.windows.remove(&event.entity);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_revalidates_the_whole_history_pair_against_the_current_device() {
        let limit = NonZeroU32::new(1_024).unwrap();
        assert_eq!(
            recover(Some(UVec2::new(800, 600)), limit),
            UVec2::new(800, 600)
        );
        assert_eq!(
            recover(Some(UVec2::new(800, 1_025)), limit),
            UVec2::new(1_024, 720)
        );
        assert_eq!(recover(Some(UVec2::ZERO), limit), UVec2::new(1_024, 720));
    }

    #[test]
    fn first_recovery_bounds_the_existing_default_instead_of_choosing_the_device_maximum() {
        assert_eq!(
            recover(None, NonZeroU32::new(8_192).unwrap()),
            WindowResolution::default().physical_size()
        );
        assert_eq!(
            recover(None, NonZeroU32::new(512).unwrap()),
            UVec2::splat(512)
        );
        assert_eq!(recover(None, NonZeroU32::new(1).unwrap()), UVec2::ONE);
    }

    #[test]
    fn the_exact_limit_is_legal_and_zero_does_not_hide_an_invalid_other_axis() {
        let limit = NonZeroU32::new(8_192).unwrap();
        assert!(fits(UVec2::splat(8_192), limit));
        assert!(fits(UVec2::ZERO, limit));
        assert!(!fits(UVec2::new(8_193, 600), limit));
        assert!(!fits(UVec2::new(0, 65_496), limit));
        assert!(!fits(UVec2::splat(u32::MAX), limit));
    }
}

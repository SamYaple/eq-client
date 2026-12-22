//! Writes that leave a component unmarked where its value stays the same.
//!
//! Bevy lays out and draws again every interface node a system wrote to in a
//! frame, whether or not the value differs. A system that runs each frame
//! therefore writes through these, or through Bevy's own `set_if_neq` where
//! the whole component can be compared.
use bevy::prelude::*;

/// Sets one field of a component, for those that cannot be compared whole or
/// whose other fields belong to another system.
pub(crate) trait SetField<T> {
    /// Marks the component changed only where the field differed, and tells
    /// whether it did.
    fn set_field<F: PartialEq>(&mut self, field: impl FnOnce(&mut T) -> &mut F, value: F) -> bool;
}

impl<T> SetField<T> for Mut<'_, T> {
    fn set_field<F: PartialEq>(&mut self, field: impl FnOnce(&mut T) -> &mut F, value: F) -> bool {
        self.reborrow().map_unchanged(field).set_if_neq(value)
    }
}

/// Shows or hides a node in the layout.
pub(crate) trait Show {
    fn show(&mut self, shown: bool);
}

impl Show for Mut<'_, Node> {
    fn show(&mut self, shown: bool) {
        let display = if shown { Display::Flex } else { Display::None };
        self.set_field(|node| &mut node.display, display);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_different_value_marks_the_component() {
        let mut world = World::new();
        let entity = world.spawn(Node::default()).id();
        let changed = |world: &mut World, write: fn(&mut Mut<Node>) -> bool| {
            world.clear_trackers();
            let mut node = world.get_mut::<Node>(entity).unwrap();
            let told = write(&mut node);
            assert_eq!(node.is_changed(), told);
            told
        };
        let left = |node: &mut Mut<Node>| node.set_field(|node| &mut node.left, px(4));
        assert!(changed(&mut world, left));
        assert!(!changed(&mut world, left));
        assert_eq!(world.get::<Node>(entity).unwrap().left, px(4));

        let hide = |node: &mut Mut<Node>| {
            let shown = node.display;
            node.show(false);
            node.display != shown
        };
        assert!(changed(&mut world, hide));
        assert!(!changed(&mut world, hide));
        assert_eq!(world.get::<Node>(entity).unwrap().display, Display::None);
    }
}

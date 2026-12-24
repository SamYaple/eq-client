//! The panels that open over the map, below its toolbar: one at a time.
use bevy::prelude::*;

/// A panel over the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Panel {
    /// The map packs and the tracked names.
    Tracked,
    /// The saved landmarks.
    Landmarks,
    /// The zones to walk to.
    Travel,
}

/// The panel open over the map, if any.
#[derive(Resource, Default)]
pub(crate) struct OpenPanel(Option<Panel>);

impl OpenPanel {
    pub(crate) fn is(&self, panel: Panel) -> bool {
        self.0 == Some(panel)
    }

    /// Opens this panel in place of any other, or closes it.
    pub(crate) fn toggle(&mut self, panel: Panel) {
        self.0 = (!self.is(panel)).then_some(panel);
    }

    /// Closes this panel if it is the one open.
    pub(crate) fn close(&mut self, panel: Panel) {
        if self.is(panel) {
            self.0 = None;
        }
    }
}

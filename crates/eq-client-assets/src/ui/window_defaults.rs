//! First-run Titanium window positions. Skin-folder defaults are not a verified
//! fallback for the top-level file and are deliberately not searched here.
use super::Area;
use std::collections::BTreeMap;

/// Resolution-specific positions read from the installation's top-level defaults.
#[derive(Clone, Debug, Default)]
pub struct WindowDefaults {
    sections: BTreeMap<String, BTreeMap<String, i32>>,
}

impl WindowDefaults {
    pub(super) fn parse(text: &str) -> Self {
        let mut defaults = Self::default();
        let mut section = String::new();
        for line in text.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = name.trim().to_ascii_lowercase();
            } else if let Some((key, value)) = line.split_once('=') {
                let key = key.trim().to_ascii_lowercase();
                let suffix = key
                    .strip_prefix("xpos")
                    .or_else(|| key.strip_prefix("ypos"));
                if suffix.is_some_and(|suffix| {
                    suffix.split_once('x').is_some_and(|(w, h)| {
                        w.parse::<u32>().is_ok_and(|v| v > 0)
                            && h.parse::<u32>().is_ok_and(|v| v > 0)
                    })
                }) && let Ok(value) = value.trim().parse()
                {
                    defaults
                        .sections
                        .entry(section.clone())
                        .or_default()
                        .insert(key, value);
                }
            }
        }
        defaults
    }

    /// The first-run location for a window with defaults, keeping its authored
    /// size. Exact resolution keys win; missing axes use the 640x480 position
    /// (or authored position), retaining its left/right/centre relationship.
    /// A window without position defaults leaves the caller's arrangement intact.
    /// `screen` and the authored rectangle must use the same coordinate units.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // UI positions and viewport dimensions.
    pub fn position(&self, window: &str, screen: (u32, u32), authored: Area) -> Option<(f32, f32)> {
        if screen.0 == 0 || screen.1 == 0 {
            return None;
        }
        let values = self.sections.get(&window.to_ascii_lowercase())?;
        let coordinate = |axis: &str, size: f32, authored: f32, old: u32, extent: u32| {
            let base = values
                .get(&format!("{axis}{}x{}", 640, 480))
                .map_or(authored, |v| *v as f32);
            let fallback =
                remap(base, size, old, extent).clamp(0.0, (extent as f32 - size).max(0.0));
            values
                .get(&format!("{axis}{}x{}", screen.0, screen.1))
                .map_or(fallback, |v| *v as f32)
        };
        Some((
            coordinate("xpos", authored.width, authored.x, 640, screen.0),
            coordinate("ypos", authored.height, authored.y, 480, screen.1),
        ))
    }
}

#[allow(clippy::cast_precision_loss)] // UI viewport dimensions.
fn remap(position: f32, size: f32, old: u32, extent: u32) -> f32 {
    if extent == old {
        position
    } else if position <= 0.0 {
        0.0
    } else if position + size >= old as f32 {
        extent as f32 - size
    } else if position > (old / 2) as f32 {
        position - old as f32 + extent as f32
    } else if position + size > (old / 2) as f32 {
        position + (extent / 2) as f32 - (old / 2) as f32
    } else {
        position
    }
}

pub(super) fn locks_from_ini(text: &str) -> Vec<(String, bool)> {
    let mut locks: Vec<(String, bool)> = Vec::new();
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = name.trim();
        } else if let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("Locked")
        {
            let locked = matches!(value.trim().as_bytes().first(), Some(b't' | b'T' | b'1'));
            if let Some((_, old)) = locks
                .iter_mut()
                .find(|(name, _)| name.eq_ignore_ascii_case(section))
            {
                *old = locked;
            } else {
                locks.push((section.to_owned(), locked));
            }
        }
    }
    locks
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area {
        x: 500.0,
        y: 300.0,
        width: 100.0,
        height: 100.0,
    };

    #[test]
    fn exact_defaults_win_and_missing_resolution_uses_anchoring_not_nearest_scaling() {
        let defaults =
            WindowDefaults::parse("[ActionsWindow]\nXPos1920x1200=1700\nYPos1920x1200=1000\n");
        assert_eq!(
            defaults.position("ActionsWindow", (1920, 1200), AREA),
            Some((1700.0, 1000.0))
        );
        assert_eq!(
            defaults.position("ActionsWindow", (1280, 720), AREA),
            Some((1140.0, 540.0))
        );
        assert_eq!(defaults.position("Unknown", (1920, 1200), AREA), None);
        assert_eq!(defaults.position("ActionsWindow", (0, 0), AREA), None);
    }

    #[test]
    fn default_axes_preserve_exact_values_and_clamp_only_the_fallback() {
        let defaults = WindowDefaults::parse(
            "[ACTIONSWINDOW]\nxpos640x480=10\nypos640x480=230\nxpos1600x900=-1\n",
        );
        assert_eq!(
            defaults.position("ActionsWindow", (1600, 900), AREA),
            Some((-1.0, 440.0))
        );
        assert_eq!(
            defaults.position("ActionsWindow", (50, 50), AREA),
            Some((0.0, 0.0))
        );
        assert_eq!(remap(10.0, 20.0, 640, 1280), 10.0);
        assert_eq!(remap(600.0, 40.0, 640, 1280), 1240.0);
        assert_eq!(remap(300.0, 40.0, 640, 1281), 620.0);
    }
}

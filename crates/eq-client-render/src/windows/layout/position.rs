//! A displayed fit is not a new user placement.
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Position {
    pub edges: [Val; 4],
    pub margin: UiRect,
    pub kind: PositionType,
}

impl Position {
    pub fn read(node: &Node) -> Self {
        Self {
            edges: [node.left, node.top, node.right, node.bottom],
            margin: node.margin,
            kind: node.position_type,
        }
    }

    pub fn valid(self) -> bool {
        self.edges
            .into_iter()
            .chain([
                self.margin.left,
                self.margin.top,
                self.margin.right,
                self.margin.bottom,
            ])
            .all(|value| match value {
                Val::Auto => true,
                Val::Px(value)
                | Val::Percent(value)
                | Val::Vw(value)
                | Val::Vh(value)
                | Val::VMin(value)
                | Val::VMax(value) => value.is_finite(),
            })
    }

    pub fn apply(self, node: &mut Node) {
        [node.left, node.top, node.right, node.bottom] = self.edges;
        node.margin = self.margin;
        node.position_type = self.kind;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Basis {
    canvas: Vec2,
    size: Vec2,
    inverse: f32,
}

/// Bound to one frame instance. Reconstruction carries only canonical Saved.
#[derive(Debug)]
pub(in crate::windows) struct Fit {
    intent: Position,
    display: Position,
    arranged: Option<Position>,
    basis: Option<Basis>,
}

impl Fit {
    pub fn new(node: &Node) -> Self {
        let intent = Position::read(node);
        Self {
            intent,
            display: intent,
            arranged: None,
            basis: None,
        }
    }

    pub fn restore(&self, node: &mut Node) {
        self.intent(node).apply(node);
    }

    pub(super) fn intent(&self, node: &Node) -> Position {
        let current = Position::read(node);
        if !current.valid() || current == self.display {
            self.intent
        } else {
            current
        }
    }

    /// Fit again only when intent or measured geometry changes. Otherwise a
    /// settled Songs/Actions projection must survive until the next layout.
    pub fn project(&mut self, node: &mut Node, measured: &ComputedNode, canvas: Vec2) -> bool {
        let current = Position::read(node);
        if !current.valid() {
            return false;
        }
        if current != self.display {
            self.intent = current;
            self.arranged = None;
            self.basis = None;
        }
        let basis = Basis {
            canvas,
            size: measured.size(),
            inverse: measured.inverse_scale_factor(),
        };
        if self.basis == Some(basis) {
            return false;
        }
        if self.basis.is_some_and(|previous| previous.canvas != canvas) {
            self.arranged = None;
        }
        self.basis = Some(basis);
        self.arranged.unwrap_or(self.intent).apply(node);
        if let (Val::Px(left), Val::Px(top)) = (node.left, node.top)
            && left.is_finite()
            && top.is_finite()
            && node.position_type == PositionType::Absolute
            && node.right == Val::Auto
            && node.bottom == Val::Auto
            && node.margin == UiRect::ZERO
        {
            let maximum = ((canvas - basis.size) * basis.inverse).max(Vec2::ZERO);
            let position = Vec2::new(left, top).clamp(Vec2::ZERO, maximum);
            node.left = px(position.x);
            node.top = px(position.y);
        }
        self.record(node);
        self.display != current
    }

    /// The first automatic arrangement is the scale-cycle origin for this
    /// canvas. It never replaces canonical intent or becomes a saved choice.
    pub fn remember_arrangement(&mut self, node: &Node) {
        self.arranged.get_or_insert_with(|| Position::read(node));
    }

    pub fn record(&mut self, node: &Node) {
        self.display = Position::read(node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_automatic_arrangement_keeps_canonical_intent_and_resets_on_canvas_change() {
        let mut node = Node {
            position_type: PositionType::Absolute,
            left: px(876),
            top: px(712),
            ..default()
        };
        let mut fit = Fit::new(&node);
        let initial = Position::read(&node);
        let measured = ComputedNode {
            size: Vec2::new(124.0, 187.0),
            inverse_scale_factor: 1.0,
            ..default()
        };
        let canvas = Vec2::new(1000.0, 900.0);
        fit.project(&mut node, &measured, canvas);
        node.left = px(737);
        fit.remember_arrangement(&node);
        fit.record(&node);
        assert_eq!(fit.intent(&node), initial);
        let scaled = ComputedNode {
            size: measured.size * 1.5,
            inverse_scale_factor: 1.0 / 1.5,
            ..default()
        };
        fit.project(&mut node, &scaled, canvas);
        node.left = px(123);
        fit.remember_arrangement(&node);
        fit.record(&node);
        fit.project(&mut node, &measured, canvas);
        assert_eq!(node.left, px(737));
        assert_eq!(fit.intent(&node), initial);
        fit.restore(&mut node);
        assert_eq!(Position::read(&node), initial);
        // Restore is used for reconstruction, not an explicit placement.
        node.left = px(737);
        fit.record(&node);
        fit.project(&mut node, &measured, Vec2::new(1100.0, 1000.0));
        assert_eq!(node.left, px(876));
        assert_eq!(fit.arranged, None);
    }

    #[test]
    fn an_explicit_node_change_does_not_keep_an_automatic_arrangement() {
        let mut node = Node {
            position_type: PositionType::Absolute,
            left: px(100),
            top: px(200),
            ..default()
        };
        let mut fit = Fit::new(&node);
        let measured = ComputedNode {
            size: Vec2::new(124.0, 187.0),
            inverse_scale_factor: 1.0,
            ..default()
        };
        let canvas = Vec2::new(1000.0, 900.0);
        fit.project(&mut node, &measured, canvas);
        fit.remember_arrangement(&node);
        node.left = px(300);
        fit.project(&mut node, &measured, canvas);
        assert_eq!(node.left, px(300));
        assert_eq!(fit.intent(&node).edges[0], px(300));
        assert_eq!(fit.arranged, None);
    }

    #[test]
    fn invalid_position_samples_do_not_replace_the_last_supported_intent() {
        let mut node = Node {
            position_type: PositionType::Absolute,
            left: px(500),
            top: px(650),
            ..default()
        };
        let mut fit = Fit::new(&node);
        let measured = ComputedNode {
            size: Vec2::new(631.0, 300.0),
            inverse_scale_factor: 1.0 / 1.5,
            ..default()
        };
        fit.project(&mut node, &measured, Vec2::new(1000.0, 900.0));
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            node.left = px(invalid);
            assert!(!fit.project(&mut node, &measured, Vec2::new(1000.0, 900.0)));
            assert_eq!(
                fit.intent(&node).edges,
                [px(500), px(650), Val::Auto, Val::Auto]
            );
        }
    }
    #[test]
    fn a_later_same_scale_obstacle_displacement_keeps_its_settled_origin() {
        let mut node = Node {
            position_type: PositionType::Absolute,
            left: px(600),
            top: px(600),
            ..default()
        };
        let mut fit = Fit::new(&node);
        let canonical = Position::read(&node);
        let measured = ComputedNode {
            size: Vec2::new(124.0, 187.0),
            inverse_scale_factor: 1.0,
            ..default()
        };
        let canvas = Vec2::new(1000.0, 900.0);
        fit.project(&mut node, &measured, canvas);
        fit.remember_arrangement(&node);
        fit.record(&node);
        // Two completed obstacle moves at the original scale. These are
        // automatic Actions displacements, not edits to Actions' intent.
        for left in [475, 350] {
            node.left = px(left);
            fit.remember_arrangement(&node);
            fit.record(&node);
        }
        let settled = Position::read(&node);
        let scaled = ComputedNode {
            size: measured.size * 1.5,
            inverse_scale_factor: 1.0 / 1.5,
            ..default()
        };
        fit.project(&mut node, &scaled, canvas);
        fit.project(&mut node, &measured, canvas);
        assert_eq!(fit.intent(&node), canonical);
        assert_eq!(Position::read(&node), settled, "{fit:?}");
    }
}

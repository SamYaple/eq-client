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
                | Val::VMax(value)
                | Val::Em(value)
                | Val::Rem(value) => value.is_finite(),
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

impl Basis {
    /// Keep a top-left placement on the canvas; any other stays as it is.
    fn fit(self, mut position: Position) -> Position {
        if let [Val::Px(left), Val::Px(top), Val::Auto, Val::Auto] = position.edges
            && left.is_finite()
            && top.is_finite()
            && position.kind == PositionType::Absolute
            && position.margin == UiRect::ZERO
        {
            let maximum = ((self.canvas - self.size) * self.inverse).max(Vec2::ZERO);
            let corner = Vec2::new(left, top).clamp(Vec2::ZERO, maximum);
            position.edges[0] = px(corner.x);
            position.edges[1] = px(corner.y);
        }
        position
    }

    /// The physical top-left corner of a placement from the top left or the
    /// top right.
    fn corner(self, position: Position) -> Option<Vec2> {
        match position.edges {
            [Val::Px(left), Val::Px(top), Val::Auto, Val::Auto] => {
                Some(Vec2::new(left, top) / self.inverse)
            }
            [Val::Auto, Val::Px(top), Val::Px(right), Val::Auto] => Some(Vec2::new(
                self.canvas.x - self.size.x - right / self.inverse,
                top / self.inverse,
            )),
            _ => None,
        }
    }
}

/// Bound to one frame instance. Reconstruction carries only canonical Saved.
#[derive(Debug)]
pub(in crate::windows) struct Fit {
    intent: Position,
    display: Position,
    arranged: Option<Position>,
    arranged_basis: Option<Basis>,
    arranged_triggers: Option<Vec<Option<Rect>>>,
    basis: Option<Basis>,
}

impl Fit {
    pub fn new(node: &Node) -> Self {
        let intent = Position::read(node);
        Self {
            intent,
            display: intent,
            arranged: None,
            arranged_basis: None,
            arranged_triggers: None,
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
            self.clear_arrangement();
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
            self.clear_arrangement();
        }
        self.basis = Some(basis);
        basis.fit(self.arranged.unwrap_or(self.intent)).apply(node);
        self.record(node);
        self.display != current
    }

    /// A settled arrangement can advance at its original measured basis.
    /// It never replaces canonical intent or becomes a saved choice.
    pub fn remember_arrangement(&mut self, node: &Node) {
        let Some(basis) = self.basis else { return };
        let original = self.arranged_basis.get_or_insert(basis);
        if *original == basis {
            self.arranged = Some(Position::read(node));
        }
    }

    /// Only changed mover triggers establish a new settled origin. Other
    /// obstacles still constrain the projection but cannot commit it.
    pub fn remember_triggered_arrangement(&mut self, node: &Node, triggers: &[Option<Rect>]) {
        if self.arranged_triggers.as_deref() != Some(triggers) {
            self.remember_arrangement(node);
            if self.basis.is_some() && self.arranged_basis == self.basis {
                self.arranged_triggers = Some(triggers.to_vec());
            }
        }
    }

    /// The caller must check this physical candidate against every current
    /// obstacle, including temporary windows, before restoring it.
    pub fn preferred_arrangement(&self, node: &Node, triggers: &[Option<Rect>]) -> Option<Vec2> {
        if !Position::read(node).valid() {
            return None;
        }
        let basis = self.basis?;
        if self.arranged_basis != Some(basis) || self.arranged_triggers.as_deref() != Some(triggers)
        {
            return None;
        }
        basis.corner(self.arranged?)
    }

    /// The physical corner where the frame opened, before any arrangement.
    pub fn opening(&self, node: &Node) -> Option<Vec2> {
        let basis = self.basis?;
        basis.corner(basis.fit(self.intent(node)))
    }

    /// The physical corner where this node puts the frame.
    pub fn corner(&self, node: &Node) -> Option<Vec2> {
        self.basis?.corner(Position::read(node))
    }

    /// Whether an arrangement put the frame elsewhere than it opened.
    pub fn moved(&self, node: &Node) -> bool {
        self.basis
            .is_some_and(|basis| basis.fit(self.intent(node)) != Position::read(node))
    }

    /// Put the frame back where it opened, to be arranged afresh.
    pub fn reopen(&self, node: &mut Node) {
        if let Some(basis) = self.basis {
            basis.fit(self.intent(node)).apply(node);
        }
    }

    fn clear_arrangement(&mut self) {
        self.arranged = None;
        self.arranged_basis = None;
        self.arranged_triggers = None;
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
    fn a_frame_moved_from_either_top_corner_keeps_the_place_where_it_opened() {
        let measured = ComputedNode {
            size: Vec2::new(150.0, 90.0),
            inverse_scale_factor: 1.0 / 1.5,
            ..default()
        };
        for (left, right) in [(px(100), Val::Auto), (Val::Auto, px(100))] {
            let mut node = Node {
                position_type: PositionType::Absolute,
                left,
                right,
                top: px(200),
                ..default()
            };
            let mut fit = Fit::new(&node);
            fit.project(&mut node, &measured, Vec2::new(1000.0, 900.0));
            assert!(!fit.moved(&node));
            let x = if right == Val::Auto { 150.0 } else { 700.0 };
            assert_eq!(fit.opening(&node), Some(Vec2::new(x, 300.0)));
            let opened = Position::read(&node);
            node.top = px(20);
            fit.record(&node);
            assert!(fit.moved(&node));
            assert_eq!(fit.opening(&node), Some(Vec2::new(x, 300.0)));
            fit.reopen(&mut node);
            assert_eq!(Position::read(&node), opened);
        }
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

    #[test]
    fn unchanged_triggers_do_not_promote_temporary_projections_to_the_origin() {
        let mut node = Node {
            position_type: PositionType::Absolute,
            left: px(600),
            top: px(600),
            ..default()
        };
        let mut fit = Fit::new(&node);
        let canonical = Position::read(&node);
        let measured = ComputedNode {
            size: Vec2::new(124., 187.),
            inverse_scale_factor: 1.,
            ..default()
        };
        let canvas = Vec2::new(1000., 900.);
        let trigger = [Some(Rect::new(600., 600., 740., 740.))];
        fit.project(&mut node, &measured, canvas);
        node.left = px(475);
        fit.remember_triggered_arrangement(&node, &trigger);
        fit.record(&node);
        let stable = Position::read(&node);
        let scaled = ComputedNode {
            size: measured.size * 1.5,
            inverse_scale_factor: 1. / 1.5,
            ..default()
        };
        fit.project(&mut node, &scaled, canvas);
        node.left = px(200);
        fit.remember_triggered_arrangement(&node, &[None]);
        fit.record(&node);
        fit.project(&mut node, &measured, canvas);
        assert_eq!(Position::read(&node), stable);
        node.left = px(300);
        fit.remember_triggered_arrangement(&node, &trigger);
        fit.record(&node);
        assert_eq!(
            fit.preferred_arrangement(&node, &trigger),
            Some(Vec2::new(475., 600.))
        );
        assert_eq!(fit.preferred_arrangement(&node, &[None]), None);
        assert_eq!(fit.intent(&node), canonical);
        node.left = px(f32::NAN);
        assert_eq!(fit.preferred_arrangement(&node, &trigger), None);
    }
}

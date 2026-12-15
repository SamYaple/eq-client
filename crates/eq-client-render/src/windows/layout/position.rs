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
    basis: Option<Basis>,
}

impl Fit {
    pub fn new(node: &Node) -> Self {
        let intent = Position::read(node);
        Self {
            intent,
            display: intent,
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
        self.basis = Some(basis);
        self.intent.apply(node);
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

    pub fn record(&mut self, node: &Node) {
        self.display = Position::read(node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

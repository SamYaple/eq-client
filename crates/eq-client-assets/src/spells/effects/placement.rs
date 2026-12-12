/// Which input owns an effect row's initial position and actor context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// An explicit position argument.
    Supplied,
    /// The first actor argument.
    First,
    /// An explicit object argument.
    Object,
    /// The second actor argument.
    Second,
}

impl Origin {
    /// Decodes an ordinary Titanium origin; unknown values are not positions.
    pub const fn from_number(number: u32) -> Option<Self> {
        // eqgame.exe 0x495d45..0x495dd7.
        match number {
            0 => Some(Self::Supplied),
            1 => Some(Self::First),
            2 => Some(Self::Object),
            3 => Some(Self::Second),
            _ => None,
        }
    }

    /// Selects only the requested input. An absent argument stays absent.
    pub fn select<T>(
        self,
        supplied: Option<T>,
        first: Option<T>,
        object: Option<T>,
        second: Option<T>,
    ) -> Option<T> {
        match self {
            Self::Supplied => supplied,
            Self::First => first,
            Self::Object => object,
            Self::Second => second,
        }
    }
}

/// An authored Titanium point selector, independent of the chosen origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// Detach and keep the selected initial position.
    Origin,
    /// The model's default spell point, when available.
    Default,
    /// The model's chest spell point.
    Chest,
    /// The model's head spell point.
    Head,
    /// The model's left-hand spell point.
    LeftHand,
    /// The model's right-hand spell point.
    RightHand,
    /// The model's left-foot spell point.
    LeftFoot,
    /// The model's right-foot spell point.
    RightFoot,
    /// Retain actor context without selecting a bone.
    Actor,
    /// The model's left-eye spell point.
    LeftEye,
    /// The model's right-eye spell point.
    RightEye,
    /// The model's mouth spell point.
    Mouth,
    /// A positional result using the selected horizontal point and terrain.
    Ground,
    /// Preserve an unrecognized selector without inventing a body point.
    Unsupported(u32),
}

impl Placement {
    /// Decodes the raw point word without collapsing unknown values.
    pub const fn from_number(number: u32) -> Self {
        // eqgame.exe 0x495dfa..0x495eee, jump table 0x495f4d.
        match number {
            0 => Self::Origin,
            1 => Self::Default,
            2 => Self::Chest,
            3 => Self::Head,
            4 => Self::LeftHand,
            5 => Self::RightHand,
            6 => Self::LeftFoot,
            7 => Self::RightFoot,
            8 => Self::Actor,
            9 => Self::LeftEye,
            10 => Self::RightEye,
            11 => Self::Mouth,
            12 => Self::Ground,
            _ => Self::Unsupported(number),
        }
    }

    /// Resolves the current position through measured model-point inputs.
    /// `point` uses [`crate::characters::CharacterAsset::spell_point`] order.
    /// `actor` is absent when no drawable actor exists; `supplied` is the
    /// selected initial position. The ground adapter owns its query policy.
    /// \[I\] Missing model data is not reconstructed from body bounds or height.
    pub fn resolve<T: Copy>(
        self,
        supplied: T,
        actor: Option<T>,
        mut point: impl FnMut(u8) -> Option<T>,
        ground: impl FnOnce(T) -> Option<T>,
    ) -> Option<T> {
        // eqgame.exe 0x495dda..0x495eee.
        let Some(actor) = actor else {
            return Some(supplied);
        };
        match self {
            Self::Origin => Some(supplied),
            Self::Default => point(0).or(Some(actor)),
            Self::Chest
            | Self::Head
            | Self::LeftHand
            | Self::RightHand
            | Self::LeftFoot
            | Self::RightFoot => {
                let slot = match self {
                    Self::Chest => 1,
                    Self::Head => 2,
                    Self::LeftHand => 3,
                    Self::RightHand => 4,
                    Self::LeftFoot => 5,
                    Self::RightFoot => 6,
                    _ => unreachable!(),
                };
                point(slot).or_else(|| point(0)).or(Some(actor))
            }
            Self::Actor => Some(actor),
            Self::LeftEye => point(7),
            Self::RightEye => point(8),
            Self::Mouth => point(9).or(Some(actor)),
            Self::Ground => ground(point(1).unwrap_or(supplied)),
            Self::Unsupported(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_selection_does_not_borrow_a_different_or_absent_argument() {
        for (raw, expected) in [(0, 10), (1, 20), (2, 30), (3, 40)] {
            let origin = Origin::from_number(raw).unwrap();
            assert_eq!(
                origin.select(Some(10), Some(20), Some(30), Some(40)),
                Some(expected)
            );
            assert_eq!(origin.select::<u8>(None, None, None, None), None);
        }
        assert_eq!(Origin::from_number(4), None);
        assert_eq!(Origin::from_number(u32::MAX), None);
    }

    #[test]
    fn every_point_number_uses_its_own_named_point_or_context() {
        let expected = [
            10, 100, 101, 102, 103, 104, 105, 106, 20, 107, 108, 109, 1101,
        ];
        for (raw, expected) in (0..=12).zip(expected) {
            assert_eq!(
                Placement::from_number(raw).resolve(
                    10,
                    Some(20),
                    |n| Some(100 + u32::from(n)),
                    |at| Some(at + 1000)
                ),
                Some(expected)
            );
        }
        assert_eq!(Placement::from_number(13), Placement::Unsupported(13));
        assert_eq!(
            Placement::from_number(13).resolve(10, Some(20), |_| Some(100), Some),
            None
        );
    }

    #[test]
    fn missing_points_keep_native_fallback_and_skip_distinctions() {
        for raw in 1..=7 {
            assert_eq!(
                Placement::from_number(raw).resolve(
                    10,
                    Some(20),
                    |n| (n == 0).then_some(100),
                    |_| panic!("no ground query")
                ),
                Some(100)
            );
            assert_eq!(
                Placement::from_number(raw).resolve(
                    10,
                    Some(20),
                    |_| None,
                    |_| panic!("no ground query")
                ),
                Some(20)
            );
        }
        for raw in [9, 10] {
            assert_eq!(
                Placement::from_number(raw).resolve(
                    10,
                    Some(20),
                    |n| (n == 0).then_some(100),
                    |_| None
                ),
                None
            );
        }
        assert_eq!(
            Placement::Mouth.resolve(10, Some(20), |n| (n == 0).then_some(100), |_| None),
            Some(20)
        );
        assert_eq!(
            Placement::Ground.resolve(10, Some(20), |_| None, |at| Some(at + 1000)),
            Some(1010)
        );
        assert_eq!(
            Placement::Ground.resolve(10, Some(20), |_| Some(100), |_| None),
            None
        );
        for raw in [0, 1, 9, 11, 12, 13, u32::MAX] {
            assert_eq!(
                Placement::from_number(raw).resolve(
                    10,
                    None,
                    |_| panic!("no drawable point"),
                    |_| panic!("no ground query")
                ),
                Some(10)
            );
        }
    }
}

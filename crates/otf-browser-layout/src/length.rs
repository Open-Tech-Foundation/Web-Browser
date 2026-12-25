use std::fmt;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

use otf_browser_style::values::LengthPercentage;

/// A length or a position: a whole number of 1/64 CSS pixels.
///
/// It is the same on every machine. What is too large stops at the end of the range,
/// about 33 million pixels.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Length(i32);

impl Length {
    /// No length.
    pub const ZERO: Self = Self(0);
    /// The smallest one there is.
    pub const STEP: Self = Self(1);
    /// The greatest length.
    pub const MAX: Self = Self(i32::MAX);

    /// So many CSS pixels, to the nearest 1/64.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a cast of a float stops at the end of the range"
    )]
    pub fn from_px(px: f64) -> Self {
        Self((px * 64.0).round() as i32)
    }

    /// So many CSS pixels, to the next 1/64 above, for something that has to fit.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a cast of a float stops at the end of the range"
    )]
    pub fn to_hold(px: f64) -> Self {
        Self((px * 64.0).ceil() as i32)
    }

    /// In CSS pixels. This is exact.
    #[must_use]
    pub fn to_px(self) -> f64 {
        f64::from(self.0) / 64.0
    }

    /// The length that a value comes to, percentages being of `all`.
    #[must_use]
    pub fn of(value: &LengthPercentage, all: Self) -> Self {
        Self::from_px(value.resolve(all.to_px()))
    }

    /// Half of it, rounded down.
    #[must_use]
    pub fn half(self) -> Self {
        Self(self.0 >> 1)
    }

    /// At least `least`, and otherwise at most `most`: the least wins, as in CSS.
    #[must_use]
    pub fn within(self, least: Self, most: Self) -> Self {
        self.min(most).max(least)
    }

    /// Zero if it is negative.
    #[must_use]
    pub fn or_zero(self) -> Self {
        self.max(Self::ZERO)
    }
}

impl Add for Length {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

impl Sub for Length {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
}

impl Neg for Length {
    type Output = Self;

    fn neg(self) -> Self {
        Self(self.0.saturating_neg())
    }
}

impl AddAssign for Length {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl SubAssign for Length {
    fn sub_assign(&mut self, other: Self) {
        *self = *self - other;
    }
}

impl fmt::Debug for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}px", self.to_px())
    }
}

/// A place, from the left and the top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Point {
    /// From the left.
    pub x: Length,
    /// From the top.
    pub y: Length,
}

/// How large something is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Size {
    /// From left to right.
    pub width: Length,
    /// From top to bottom.
    pub height: Length,
}

/// A length for each side of a box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "the names say it")]
pub struct Sides {
    pub top: Length,
    pub right: Length,
    pub bottom: Length,
    pub left: Length,
}

impl Sides {
    /// Left and right together.
    #[must_use]
    pub fn across(&self) -> Length {
        self.left + self.right
    }

    /// Top and bottom together.
    #[must_use]
    pub fn down(&self) -> Length {
        self.top + self.bottom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_at_the_end() {
        assert_eq!(Length::MAX + Length::from_px(1.0), Length::MAX);
        assert_eq!(Length::from_px(1e30), Length::MAX);
        assert_eq!(Length::from_px(f64::NAN), Length::ZERO);
        assert_eq!(-Length::from_px(-1e30), Length::MAX);
        let least = Length::from_px(-1e30);
        assert_eq!(least - Length::MAX, least);
    }

    #[test]
    fn rounds_once() {
        assert_eq!(Length::from_px(0.01), Length::from_px(1.0 / 64.0));
        assert_eq!(Length::from_px(0.007), Length::ZERO);
        assert_eq!(Length::from_px(-1.5).to_px(), -1.5);
        assert_eq!(Length::from_px(3.0).half().to_px(), 1.5);
        let third = LengthPercentage::Sum {
            length: 0.0,
            percent: Some(100.0 / 3.0),
        };
        assert_eq!(
            Length::of(&third, Length::from_px(100.0)).to_px(),
            33.328125
        );
    }

    #[test]
    fn the_least_wins() {
        let [one, two, three] = [1.0, 2.0, 3.0].map(Length::from_px);
        assert_eq!(two.within(three, one), three);
        assert_eq!(two.within(one, three), two);
        assert_eq!(three.within(one, two), two);
    }
}

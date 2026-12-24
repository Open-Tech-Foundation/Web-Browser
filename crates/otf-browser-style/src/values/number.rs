use std::fmt;
use std::sync::Arc;

use otf_browser_css::{Amount, Kind, Percent, Source, TokenKind, Units, Value, Values};

use super::Reader;

/// The longest length there is. What is longer, such as `calc(infinity * 1px)`, becomes
/// this.
const MAX_LENGTH: f64 = 33_554_432.0;

/// A length that may depend on another, such as the width of the box around it.
#[derive(Clone, Debug, PartialEq)]
pub enum LengthPercentage {
    /// So many CSS pixels, and so many percent of the other length.
    Sum {
        /// In CSS pixels.
        length: f64,
        /// If there is none, the length does not depend on anything. Zero percent is
        /// not the same: it cannot be known before the other length is.
        percent: Option<f64>,
    },
    /// Anything else, such as `min(10px, 5%)`.
    Calculation(Arc<Calculation>),
}

/// A calculation that waits for the length that its percentages are of.
#[derive(Clone, Debug)]
pub struct Calculation {
    source: Source,
    units: Units,
}

impl PartialEq for Calculation {
    fn eq(&self, other: &Self) -> bool {
        self.source.text() == other.source.text() && self.units == other.units
    }
}

impl LengthPercentage {
    /// No length.
    pub const ZERO: Self = Self::pixels(0.0);

    /// A length of so many CSS pixels.
    #[must_use]
    pub const fn pixels(length: f64) -> Self {
        Self::Sum {
            length,
            percent: None,
        }
    }

    /// Whether the other length must be known.
    #[must_use]
    pub fn has_percent(&self) -> bool {
        !matches!(self, Self::Sum { percent: None, .. })
    }

    /// The length in CSS pixels, given what percentages are of. It can be negative also
    /// where that is not allowed: then it counts as zero.
    #[must_use]
    pub fn resolve(&self, all: f64) -> f64 {
        let length = match self {
            Self::Sum { length, percent } => length + all * percent.unwrap_or(0.0) / 100.0,
            Self::Calculation(calculation) => {
                let Calculation { source, units } = &**calculation;
                let amount = source.values().only();
                amount
                    .and_then(|value| units.amount(&value, Percent::Of(all)))
                    .map_or(0.0, |amount| amount.value)
            }
        };
        length.clamp(-MAX_LENGTH, MAX_LENGTH)
    }
}

impl fmt::Display for LengthPercentage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sum {
                length,
                percent: None,
            } => write!(f, "{}px", Decimal(*length)),
            Self::Sum {
                length,
                percent: Some(percent),
            } => {
                if *length == 0.0 {
                    return write!(f, "{}%", Decimal(*percent));
                }
                let sign = if *length < 0.0 { '-' } else { '+' };
                let length = Decimal(length.abs());
                write!(f, "calc({}% {sign} {length}px)", Decimal(*percent))
            }
            Self::Calculation(calculation) => f.write_str(calculation.source.text()),
        }
    }
}

/// A number as CSS writes it, with up to six digits after the point.
pub(super) struct Decimal(pub(super) f64);

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = format!("{:.6}", self.0);
        let text = text.trim_end_matches('0').trim_end_matches('.');
        f.write_str(if matches!(text, "-0" | "") { "0" } else { text })
    }
}

fn amount(values: &mut Values<'_>, reader: &Reader, percent: Percent) -> Option<Amount> {
    reader.units.amount(&values.take_one()?.only()?, percent)
}

/// Refuses what is less than a limit, unless it was calculated: then it is the limit.
fn at_least(limit: f64, value: f64, is_calculated: bool) -> Option<f64> {
    if is_calculated {
        Some(value.max(limit))
    } else {
        (value >= limit).then_some(value)
    }
}

/// Takes a number that is not less than a limit.
pub(super) fn number_from(values: &mut Values<'_>, reader: &Reader, limit: f64) -> Option<f64> {
    let amount = amount(values, reader, Percent::No)?;
    let value = at_least(limit, amount.value, amount.is_calculated)?;
    (amount.kind == Kind::Number).then_some(value.clamp(-f64::from(f32::MAX), f64::from(f32::MAX)))
}

/// Takes a number that is not negative.
pub(crate) fn number(values: &mut Values<'_>, reader: &Reader) -> Option<f64> {
    number_from(values, reader, 0.0)
}

/// Takes a whole number. One that was calculated is rounded.
pub(crate) fn integer(values: &mut Values<'_>, reader: &Reader) -> Option<i32> {
    let value = values.take_one()?.only()?;
    if let Value::Token(token) = value {
        let TokenKind::Number(number) = token else {
            return None;
        };
        return number.integer;
    }
    let amount = reader.units.amount(&value, Percent::No)?;
    if amount.kind != Kind::Number {
        return None;
    }
    let rounded = (amount.value + 0.5).floor();
    let limited = rounded.clamp(f64::from(i32::MIN), f64::from(i32::MAX));
    // The number is whole and in range, so its text is that of an integer.
    format!("{limited:.0}").parse().ok()
}

/// Takes a number from 0 to 1, or a percentage. What is outside is brought inside.
pub(crate) fn alpha(values: &mut Values<'_>, reader: &Reader) -> Option<f64> {
    let amount = amount(values, reader, Percent::Itself)?;
    match amount.kind {
        Kind::Number => Some(amount.value.clamp(0.0, 1.0)),
        Kind::Percentage => Some((amount.value / 100.0).clamp(0.0, 1.0)),
        _ => None,
    }
}

/// Takes a number or a percentage, and tells whether it was the latter.
pub(super) fn number_or_percentage(
    values: &mut Values<'_>,
    reader: &Reader,
) -> Option<(f64, bool)> {
    let amount = amount(values, reader, Percent::Itself)?;
    let limit = f64::from(f32::MAX);
    let value = amount.value.clamp(-limit, limit);
    match amount.kind {
        Kind::Number => Some((value, false)),
        Kind::Percentage => Some((value, true)),
        _ => None,
    }
}

/// Takes an angle, in degrees.
pub(super) fn angle(values: &mut Values<'_>, reader: &Reader) -> Option<f64> {
    let amount = amount(values, reader, Percent::No)?;
    let limit = f64::from(f32::MAX);
    (amount.kind == Kind::Angle).then_some(amount.value.clamp(-limit, limit))
}

/// Takes a length, which can be written as `0` without a unit.
fn any_length(values: &mut Values<'_>, reader: &Reader, percent: Percent) -> Option<Amount> {
    let amount = amount(values, reader, percent)?;
    let is_zero = amount.kind == Kind::Number && amount.value == 0.0 && !amount.is_calculated;
    (amount.kind == Kind::Length || is_zero).then_some(amount)
}

/// Takes a length that is not negative.
pub(crate) fn length(values: &mut Values<'_>, reader: &Reader) -> Option<f64> {
    let amount = any_length(values, reader, Percent::No)?;
    let value = at_least(0.0, amount.value, amount.is_calculated)?;
    Some(value.min(MAX_LENGTH))
}

/// Takes a length or percentage, also a negative one.
pub(crate) fn length_percentage(
    values: &mut Values<'_>,
    reader: &Reader,
) -> Option<LengthPercentage> {
    let one = values.take_one()?;
    let amount = any_length(&mut one.clone(), reader, Percent::OfLength)?;
    Some(if amount.is_linear {
        LengthPercentage::Sum {
            length: amount.value.clamp(-MAX_LENGTH, MAX_LENGTH),
            percent: amount.percent.map(|p| p.clamp(-MAX_LENGTH, MAX_LENGTH)),
        }
    } else {
        LengthPercentage::Calculation(Arc::new(Calculation {
            source: Source::new(one.text()),
            units: reader.units,
        }))
    })
}

/// Takes a length or percentage that is not negative. One that only turns out to be
/// so in layout counts as zero there.
pub(super) fn positive(values: &mut Values<'_>, reader: &Reader) -> Option<LengthPercentage> {
    let one = values.take_one()?;
    let is_calculated = matches!(one.clone().only()?, Value::Function(..));
    let result = length_percentage(&mut one.clone(), reader)?;
    let LengthPercentage::Sum { length, percent } = result else {
        return Some(result);
    };
    // Both are at least zero, or it was calculated. If there is only one, it can be
    // brought into range here.
    Some(match percent {
        None => LengthPercentage::pixels(at_least(0.0, length, is_calculated)?),
        Some(percent) if length == 0.0 => LengthPercentage::Sum {
            length,
            percent: Some(at_least(0.0, percent, is_calculated)?),
        },
        percent => LengthPercentage::Sum { length, percent },
    })
}

macro_rules! shown {
    ($($(#[$meta:meta])* $name:ident $text:literal,)*) => {$(
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $name(pub f64);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, $text, Decimal(self.0))
            }
        }
    )*};
}

shown! {
    /// A length in CSS pixels.
    Pixels "{}px",
    /// A number.
    Number "{}",
    /// So many percent.
    Percentage "{}%",
}

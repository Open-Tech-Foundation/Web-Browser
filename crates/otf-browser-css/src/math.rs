use std::cell::Cell;

use crate::token::{Bracket, Number, TokenKind};
use crate::values::{Value, Values};

/// How deep brackets and functions may be inside each other in a calculation. One
/// that goes deeper is not valid.
const MAX_DEPTH: u8 = 32;

/// Sizes of a font, in CSS pixels, that lengths can be relative to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontSizes {
    /// `em`: its size.
    pub size: f64,
    /// `ex`: the height of an `x`.
    pub x_height: f64,
    /// `cap`: the height of capital letters.
    pub cap_height: f64,
    /// `ch`: the width of a `0`.
    pub zero_width: f64,
    /// `ic`: the width of a `水`.
    pub ideograph_width: f64,
    /// `lh`: the height of a line.
    pub line_height: f64,
}

impl FontSizes {
    /// What to assume of a font of some size that nothing more is known of.
    #[must_use]
    pub fn assumed(size: f64) -> Self {
        Self {
            size,
            x_height: size * 0.5,
            cap_height: size * 0.7,
            zero_width: size * 0.5,
            ideograph_width: size,
            line_height: size * 1.2,
        }
    }
}

/// All that lengths can be relative to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Units {
    /// The font of the element.
    pub font: FontSizes,
    /// The font of the root element, for `rem` and its like.
    pub root_font: FontSizes,
    /// The width of the page's window, in CSS pixels.
    pub width: f64,
    /// Its height.
    pub height: f64,
}

/// What a number counts, by the power of each dimension: none for a plain number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Dimension {
    /// In CSS pixels.
    length: i8,
    /// In degrees.
    angle: i8,
    /// In seconds.
    time: i8,
    /// In hertz.
    frequency: i8,
    /// In device pixels per CSS pixel.
    resolution: i8,
    /// In percent, where that is not a length.
    percentage: i8,
}

impl Dimension {
    pub(crate) const NUMBER: Self = Self {
        length: 0,
        angle: 0,
        time: 0,
        frequency: 0,
        resolution: 0,
        percentage: 0,
    };
    pub(crate) const LENGTH: Self = Self {
        length: 1,
        ..Self::NUMBER
    };
    pub(crate) const ANGLE: Self = Self {
        angle: 1,
        ..Self::NUMBER
    };
    pub(crate) const TIME: Self = Self {
        time: 1,
        ..Self::NUMBER
    };
    pub(crate) const FREQUENCY: Self = Self {
        frequency: 1,
        ..Self::NUMBER
    };
    pub(crate) const RESOLUTION: Self = Self {
        resolution: 1,
        ..Self::NUMBER
    };

    pub(crate) const PERCENTAGE: Self = Self {
        percentage: 1,
        ..Self::NUMBER
    };

    fn combine(self, other: Self, step: impl Fn(i8, i8) -> Option<i8>) -> Option<Self> {
        Some(Self {
            length: step(self.length, other.length)?,
            angle: step(self.angle, other.angle)?,
            time: step(self.time, other.time)?,
            frequency: step(self.frequency, other.frequency)?,
            resolution: step(self.resolution, other.resolution)?,
            percentage: step(self.percentage, other.percentage)?,
        })
    }
}

/// A number and what it counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Quantity {
    pub(crate) value: f64,
    /// How many percent of a length that is not known yet are to be added, if there is
    /// a `%` in it.
    percent: Option<f64>,
    pub(crate) dimension: Dimension,
}

impl Quantity {
    fn number(value: f64) -> Self {
        Self {
            value,
            percent: None,
            dimension: Dimension::NUMBER,
        }
    }
}

/// What a `%` means for a property.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Percent {
    /// It is not valid.
    No,
    /// It is a value of its own, and not a length.
    Itself,
    /// It is of a length that is not known yet.
    OfLength,
    /// It is of this length.
    Of(f64),
}

/// What a number counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "they say it themselves")]
pub enum Kind {
    Number,
    Percentage,
    Length,
    Angle,
    Time,
    Frequency,
    Resolution,
}

/// A number, a percentage or a number with a unit, or what a function made of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Amount {
    /// In CSS pixels, degrees, seconds, hertz or device pixels per CSS pixel. It can be
    /// infinite, but not NaN.
    pub value: f64,
    /// How many percent of the length that is not known yet are to be added, if there
    /// is a `%` in it.
    pub percent: Option<f64>,
    /// What it counts.
    pub kind: Kind,
    /// Whether a function made it. If so, a value that is out of range is brought into
    /// it, and is not an error.
    pub is_calculated: bool,
    /// Whether `value` and `percent` are all there is to it. If not, as for
    /// `min(10px, 5%)`, it is to be asked for again when the length is known.
    pub is_linear: bool,
}

impl Units {
    /// A number with a unit, unless there is no such unit.
    pub(crate) fn dimension(&self, number: Number, unit: &str) -> Option<Quantity> {
        let unit = unit.to_ascii_lowercase();
        let (scale, dimension) = match unit.as_str() {
            "dppx" | "x" => (1.0, Dimension::RESOLUTION),
            "dpi" => (1.0 / 96.0, Dimension::RESOLUTION),
            "dpcm" => (2.54 / 96.0, Dimension::RESOLUTION),
            "deg" => (1.0, Dimension::ANGLE),
            "grad" => (0.9, Dimension::ANGLE),
            "rad" => (180.0 / std::f64::consts::PI, Dimension::ANGLE),
            "turn" => (360.0, Dimension::ANGLE),
            "s" => (1.0, Dimension::TIME),
            "ms" => (0.001, Dimension::TIME),
            "hz" => (1.0, Dimension::FREQUENCY),
            "khz" => (1000.0, Dimension::FREQUENCY),
            unit => (self.length(unit)?, Dimension::LENGTH),
        };
        Some(Quantity {
            value: number.value * scale,
            percent: None,
            dimension,
        })
    }

    /// Reads a number of any kind. `None` if the value is not one.
    #[must_use]
    pub fn amount(&self, value: &Value<'_>, percent: Percent) -> Option<Amount> {
        let calculator = Calculator {
            units: self,
            percent,
            is_linear: Cell::new(true),
        };
        let (quantity, is_calculated) = match value {
            Value::Function(name, inside) => (calculator.call(name, inside, 0)?, true),
            Value::Token(TokenKind::Ident(_)) | Value::Block(..) => return None,
            _ => (calculator.operand(value.clone(), 0)?, false),
        };
        let kind = match quantity.dimension {
            Dimension::NUMBER => Kind::Number,
            Dimension::PERCENTAGE => Kind::Percentage,
            Dimension::LENGTH => Kind::Length,
            Dimension::ANGLE => Kind::Angle,
            Dimension::TIME => Kind::Time,
            Dimension::FREQUENCY => Kind::Frequency,
            Dimension::RESOLUTION => Kind::Resolution,
            _ => return None,
        };
        let known = |value: f64| if value.is_nan() { 0.0 } else { value };
        Some(Amount {
            value: known(quantity.value),
            percent: quantity.percent.map(known),
            kind,
            is_calculated,
            is_linear: calculator.is_linear.get(),
        })
    }

    /// How many CSS pixels a unit of length is.
    fn length(&self, unit: &str) -> Option<f64> {
        let font = |font: &FontSizes, unit: &str| {
            Some(match unit {
                "em" => font.size,
                "ex" => font.x_height,
                "cap" => font.cap_height,
                "ch" => font.zero_width,
                "ic" => font.ideograph_width,
                "lh" => font.line_height,
                _ => return None,
            })
        };
        Some(match unit {
            "px" => 1.0,
            "in" => 96.0,
            "cm" => 96.0 / 2.54,
            "mm" => 96.0 / 25.4,
            "q" => 96.0 / 101.6,
            "pt" => 96.0 / 72.0,
            "pc" => 16.0,
            "rem" => self.root_font.size,
            _ => {
                let window = |unit: &str| {
                    let size = match unit {
                        "vw" | "vi" => self.width,
                        "vh" | "vb" => self.height,
                        "vmin" => self.width.min(self.height),
                        "vmax" => self.width.max(self.height),
                        _ => return None,
                    };
                    Some(size / 100.0)
                };
                // Small, large and dynamic are the same: nothing slides in or out.
                let any_window = || window(unit.strip_prefix(['s', 'l', 'd'])?);
                return font(&self.font, unit)
                    .or_else(|| font(&self.root_font, unit.strip_prefix('r')?))
                    .or_else(|| window(unit))
                    .or_else(any_window);
            }
        })
    }

    /// The result of `calc()` or another function of mathematics. `None` if it is not
    /// one, or not valid. It is never NaN, but can be infinite.
    pub(crate) fn function(&self, name: &str, inside: &Values<'_>) -> Option<Quantity> {
        let calculator = Calculator {
            units: self,
            percent: Percent::No,
            is_linear: Cell::new(true),
        };
        let quantity = calculator.call(name, inside, 0)?;
        Some(Quantity {
            value: if quantity.value.is_nan() {
                0.0
            } else {
                quantity.value
            },
            ..quantity
        })
    }
}

/// Works out one function and all that is in it.
struct Calculator<'u> {
    units: &'u Units,
    percent: Percent,
    is_linear: Cell<bool>,
}

impl Calculator<'_> {
    /// Notes that a percentage of what is not known was used in a way that is not just
    /// adding.
    fn uses(&self, quantity: Quantity) -> Quantity {
        if quantity.percent.is_some() {
            self.is_linear.set(false);
        }
        quantity
    }

    fn call(&self, name: &str, inside: &Values<'_>, depth: u8) -> Option<Quantity> {
        let depth = depth.checked_add(1).filter(|depth| *depth <= MAX_DEPTH)?;
        let name = name.to_ascii_lowercase();
        let mut parts = inside.split_all();
        if name == "clamp" {
            return self
                .clamp([parts.next()?, parts.next()?, parts.next()?], depth)
                .filter(|_| parts.next().is_none());
        }
        let mut strategy = Strategy::Nearest;
        if name == "round" {
            let mut rest = inside.split_all();
            if let Some(named) = rest.next().and_then(Strategy::from_values) {
                strategy = named;
                parts.next();
            }
        }
        let mut first = self.sum(parts.next()?, depth)?;
        if name != "calc" {
            first = self.uses(first);
        }
        let Quantity {
            value, dimension, ..
        } = first;
        let number = |value| Some(Quantity::number(value));
        let one = match name.as_str() {
            "calc" => Some(first),
            "abs" => Some(Quantity {
                value: value.abs(),
                ..first
            }),
            "sign" if value == 0.0 || value.is_nan() => number(value),
            "sign" => number(value.signum()),
            // Exact by IEEE 754. `sin()`, `pow()` and the like are not, and so could tell
            // machines apart: they wait until we have our own.
            "sqrt" if dimension == Dimension::NUMBER => number(value.sqrt()),
            _ => None,
        };
        if let Some(one) = one {
            return parts.next().is_none().then_some(one);
        }
        if let "min" | "max" = name.as_str() {
            let mut result = value;
            for part in parts {
                let next = self
                    .sum(part, depth)
                    .filter(|next| next.dimension == dimension)
                    .map(|next| self.uses(next))?;
                result = if name == "min" {
                    min(result, next.value)
                } else {
                    max(result, next.value)
                };
            }
            return Some(Quantity {
                value: result,
                ..first
            });
        }
        let second = match parts.next() {
            Some(part) => self
                .sum(part, depth)
                .filter(|second| second.dimension == dimension)
                .map(|second| self.uses(second))?,
            None if name == "round" && dimension == Dimension::NUMBER => Quantity::number(1.0),
            None => return None,
        };
        let value = match name.as_str() {
            "round" => strategy.round(value, second.value),
            "mod" => modulo(value, second.value),
            // As the standard has it, also for what is infinite.
            "rem" => value % second.value,
            _ => return None,
        };
        parts
            .next()
            .is_none()
            .then_some(Quantity { value, ..first })
    }

    fn clamp(&self, parts: [Values<'_>; 3], depth: u8) -> Option<Quantity> {
        let [low, middle, high] = parts;
        let result = self.uses(self.sum(middle, depth)?);
        let limit = |part: Values<'_>, none: f64| {
            if matches!(part.clone().only(), Some(Value::Token(TokenKind::Ident(name)))
                if name.eq_ignore_ascii_case("none"))
            {
                return Some(none);
            }
            let limit = self.uses(self.sum(part, depth)?);
            (limit.dimension == result.dimension).then_some(limit.value)
        };
        let high = limit(high, f64::INFINITY)?;
        let low = limit(low, f64::NEG_INFINITY)?;
        Some(Quantity {
            value: max(low, min(result.value, high)),
            ..result
        })
    }

    /// Reads values with `+` and `-` between them, which need white space on both
    /// sides.
    fn sum(&self, mut values: Values<'_>, depth: u8) -> Option<Quantity> {
        let mut total = self.product(&mut values, depth)?;
        loop {
            let space = values.eat(&TokenKind::Whitespace);
            values.skip_whitespace();
            let sign = match values.next() {
                None => return Some(total),
                Some(Value::Token(TokenKind::Delim('+'))) => 1.0,
                Some(Value::Token(TokenKind::Delim('-'))) => -1.0,
                _ => return None,
            };
            if !space || !values.eat(&TokenKind::Whitespace) {
                return None;
            }
            let next = self.product(&mut values, depth)?;
            if next.dimension != total.dimension {
                return None;
            }
            total.value += sign * next.value;
            total.percent = match (total.percent, next.percent) {
                (None, None) => None,
                (a, b) => Some(a.unwrap_or(0.0) + sign * b.unwrap_or(0.0)),
            };
        }
    }

    /// Reads values with `*` and `/` between them.
    fn product(&self, values: &mut Values<'_>, depth: u8) -> Option<Quantity> {
        values.skip_whitespace();
        let mut total = self.operand(values.next()?, depth)?;
        loop {
            let mut next = values.clone();
            next.skip_whitespace();
            let is_times = next.eat(&TokenKind::Delim('*'));
            if !is_times && !next.eat(&TokenKind::Delim('/')) {
                return Some(total);
            }
            next.skip_whitespace();
            let by = self.operand(next.next()?, depth)?;
            if !is_times || total.percent.is_some() {
                self.uses(by);
            }
            total = if is_times {
                Quantity {
                    value: total.value * by.value,
                    percent: match (total.percent, by.percent) {
                        (Some(percent), _) => Some(percent * by.value),
                        (None, percent) => percent.map(|percent| percent * total.value),
                    },
                    dimension: total.dimension.combine(by.dimension, i8::checked_add)?,
                }
            } else {
                Quantity {
                    value: total.value / by.value,
                    percent: total.percent.map(|percent| percent / by.value),
                    dimension: total.dimension.combine(by.dimension, i8::checked_sub)?,
                }
            };
            *values = next;
        }
    }

    fn operand(&self, value: Value<'_>, depth: u8) -> Option<Quantity> {
        match value {
            Value::Token(TokenKind::Number(number)) => Some(Quantity::number(number.value)),
            Value::Token(TokenKind::Dimension(number, unit)) => self.units.dimension(*number, unit),
            Value::Token(TokenKind::Percentage(number)) => {
                let (value, percent, dimension) = match self.percent {
                    Percent::No => return None,
                    Percent::Itself => (number.value, None, Dimension::PERCENTAGE),
                    Percent::OfLength => (0.0, Some(number.value), Dimension::LENGTH),
                    Percent::Of(all) => (all * number.value / 100.0, None, Dimension::LENGTH),
                };
                Some(Quantity {
                    value,
                    percent,
                    dimension,
                })
            }
            Value::Token(TokenKind::Ident(name)) => {
                let value = match name.to_ascii_lowercase().as_str() {
                    "e" => std::f64::consts::E,
                    "pi" => std::f64::consts::PI,
                    "infinity" => f64::INFINITY,
                    "-infinity" => f64::NEG_INFINITY,
                    "nan" => f64::NAN,
                    _ => return None,
                };
                Some(Quantity::number(value))
            }
            Value::Function(name, inside) => self.call(name, &inside, depth),
            Value::Block(Bracket::Round, inside) => self.call("calc", &inside, depth),
            _ => None,
        }
    }
}

/// Unlike [`f64::min`], NaN if either is.
fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// What is left of `a` after taking `b` away some times, with the sign of `b`.
fn modulo(a: f64, b: f64) -> f64 {
    let left = a % b;
    if left == 0.0 || (left < 0.0) == (b < 0.0) {
        left
    } else if b.is_infinite() {
        f64::NAN
    } else {
        left + b
    }
}

/// How `round()` rounds.
#[derive(Clone, Copy)]
enum Strategy {
    Nearest,
    Up,
    Down,
    ToZero,
}

impl Strategy {
    fn from_values(values: Values<'_>) -> Option<Self> {
        let Some(Value::Token(TokenKind::Ident(name))) = values.only() else {
            return None;
        };
        Some(match name.to_ascii_lowercase().as_str() {
            "nearest" => Self::Nearest,
            "up" => Self::Up,
            "down" => Self::Down,
            "to-zero" => Self::ToZero,
            _ => return None,
        })
    }

    /// The multiple of a step that a number is rounded to.
    fn round(self, value: f64, step: f64) -> f64 {
        let step = step.abs();
        if step == 0.0 || value.is_nan() || step.is_nan() {
            return f64::NAN;
        }
        if value.is_infinite() {
            return if step.is_infinite() { f64::NAN } else { value };
        }
        if step.is_infinite() {
            return match self {
                Self::Up if value > 0.0 => f64::INFINITY,
                Self::Down if value < 0.0 => f64::NEG_INFINITY,
                _ => 0.0_f64.copysign(value),
            };
        }
        let steps = value / step;
        let below = steps.floor();
        if steps == below {
            return value;
        }
        let up = match self {
            Self::Nearest => steps - below >= 0.5,
            Self::Up => true,
            Self::Down => false,
            Self::ToZero => value < 0.0,
        };
        if up {
            (below + 1.0) * step
        } else {
            below * step
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::Source;

    fn units() -> Units {
        let root_font = FontSizes::assumed(16.0);
        Units {
            font: FontSizes::assumed(10.0),
            root_font,
            width: 800.0,
            height: 600.0,
        }
    }

    fn result(css: &str) -> Option<Quantity> {
        let source = Source::new(css);
        match source.values().only()? {
            Value::Function(name, inside) => units().function(name, &inside),
            _ => None,
        }
    }

    #[test]
    fn calculates() {
        for (css, expected) in [
            ("calc(1 + 2 * 3)", 7.0),
            ("calc((1 + 2) * 3)", 9.0),
            ("calc(10 - 4 - 3)", 3.0),
            ("calc(8/2/2)", 2.0),
            ("CALC(2 * -3)", -6.0),
            ("calc(100vw / 1px)", 800.0),
            ("calc(1px * 6px / 2px / 1px)", 3.0),
            ("calc(1turn / 1deg)", 360.0),
            ("calc(1in / 1cm)", 2.54),
            ("calc(1rem / 1em)", 1.6),
            ("calc(1rlh / 1lh)", 1.6),
            ("calc(1dvmin / 1px)", 6.0),
            ("calc(1x / 1dpi)", 96.0),
            ("min(3, 1, 2)", 1.0),
            ("max(3)", 3.0),
            ("min(1, NaN)", 0.0),
            ("clamp(1, 5, 3)", 3.0),
            ("clamp(4, 5, 3)", 4.0),
            ("clamp(none, 5, none)", 5.0),
            ("round(2.5)", 3.0),
            ("round(-2.5)", -2.0),
            ("round(up, 11, 5)", 15.0),
            ("round(down, -11, 5)", -15.0),
            ("round(to-zero, -11, 5)", -10.0),
            ("round(nearest, 11, -5)", 10.0),
            ("round(1, 0)", 0.0),
            ("round(up, 1, infinity)", f64::INFINITY),
            ("mod(18, 5)", 3.0),
            ("mod(-18, 5)", 2.0),
            ("mod(18, -5)", -2.0),
            ("mod(-18, infinity)", 0.0),
            ("rem(-18, 5)", -3.0),
            ("rem(-18, infinity)", -18.0),
            ("abs(-2)", 2.0),
            ("sign(-2px)", -1.0),
            ("sign(0)", 0.0),
            ("sqrt(16)", 4.0),
            ("calc(1 / 0)", f64::INFINITY),
            ("calc(0 / 0)", 0.0),
            ("calc(1 - infinity)", f64::NEG_INFINITY),
        ] {
            let result = result(css).unwrap();
            assert_eq!(result.dimension, Dimension::NUMBER, "{css}");
            assert!(
                result.value == expected || (result.value - expected).abs() < 1e-12,
                "{css} is {}",
                result.value
            );
        }
        assert_eq!(
            result("calc(1px + 1rem)").unwrap().dimension,
            Dimension::LENGTH
        );
    }

    #[test]
    fn what_is_not_valid() {
        for css in [
            "calc()",
            "calc(1px + 1)",
            "calc(1px+ 1px)",
            "calc(1px +1px)",
            "calc(1 +(2))",
            "calc(1 2)",
            "calc(1 *)",
            "calc(* 1)",
            "calc(1px + 1s)",
            "calc(1kg)",
            "calc(1, 2)",
            "calc(50%)",
            "min()",
            "min(1, 2px)",
            "min(1,)",
            "clamp(1, 2)",
            "clamp(1, 2, 3, 4)",
            "clamp(1, none, 2)",
            "round(1px)",
            "round(odd, 1, 2)",
            "mod(1)",
            "sqrt(1px)",
            "sign(1, 2)",
            "foo(1)",
            "calc([1])",
        ] {
            assert_eq!(result(css), None, "{css}");
        }
    }

    #[test]
    fn percentages() {
        let amount = |css: &str, percent| {
            let source = Source::new(css);
            units().amount(&source.values().only()?, percent)
        };
        for (css, value, percent, is_linear) in [
            ("5%", 0.0, Some(5.0), true),
            ("5px", 5.0, None, true),
            ("calc(5px)", 5.0, None, true),
            ("calc(10px - 5%)", 10.0, Some(-5.0), true),
            ("calc(2 * (1em + 5%) / 4)", 5.0, Some(2.5), true),
            ("calc(5% - 5%)", 0.0, Some(0.0), true),
            ("calc(10px * 5% / 1px)", 0.0, Some(50.0), true),
        ] {
            let amount = amount(css, Percent::OfLength).unwrap();
            assert_eq!(amount.kind, Kind::Length, "{css}");
            assert_eq!((amount.value, amount.percent), (value, percent), "{css}");
            assert_eq!(amount.is_linear, is_linear, "{css}");
        }
        for (css, at_200) in [
            ("min(5%, 1px)", 1.0),
            ("max(5%, 1px)", 10.0),
            ("clamp(1%, 50px, 10%)", 20.0),
            ("calc(1px * sign(5% - 100px))", -1.0),
            ("calc(5% * 5% / 1px)", 100.0),
            ("calc(20px * 1px / 5%)", 2.0),
            ("round(7%, 10px)", 10.0),
            ("mod(15px, 5%)", 5.0),
        ] {
            assert!(!amount(css, Percent::OfLength).unwrap().is_linear, "{css}");
            let known = amount(css, Percent::Of(200.0)).unwrap();
            assert_eq!((known.value, known.percent), (at_200, None), "{css}");
            assert!(known.is_linear, "{css}");
        }
        assert_eq!(
            amount("5%", Percent::Itself).unwrap().kind,
            Kind::Percentage
        );
        assert_eq!(amount("5%", Percent::No), None);
        assert_eq!(amount("calc(1px + 5%)", Percent::Itself), None);
        assert_eq!(amount("calc(1 + 5%)", Percent::OfLength), None);
        assert_eq!(amount("calc(1px * 1px)", Percent::No), None);
        assert_eq!(amount("(1px)", Percent::No), None);
        assert_eq!(amount("pi", Percent::No), None);
    }

    #[test]
    fn depth_has_an_end() {
        let nested = |depth: usize| format!("calc({}1{})", "(".repeat(depth), ")".repeat(depth));
        assert!(result(&nested(31)).is_some());
        assert!(result(&nested(32)).is_none());
        assert!(result(&nested(1_000_000)).is_none());
    }
}

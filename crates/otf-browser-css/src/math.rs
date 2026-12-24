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
}

impl Dimension {
    pub(crate) const NUMBER: Self = Self {
        length: 0,
        angle: 0,
        time: 0,
        frequency: 0,
        resolution: 0,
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

    fn combine(self, other: Self, step: impl Fn(i8, i8) -> Option<i8>) -> Option<Self> {
        Some(Self {
            length: step(self.length, other.length)?,
            angle: step(self.angle, other.angle)?,
            time: step(self.time, other.time)?,
            frequency: step(self.frequency, other.frequency)?,
            resolution: step(self.resolution, other.resolution)?,
        })
    }
}

/// A number and what it counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Quantity {
    pub(crate) value: f64,
    pub(crate) dimension: Dimension,
}

impl Quantity {
    fn number(value: f64) -> Self {
        Self {
            value,
            dimension: Dimension::NUMBER,
        }
    }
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
            dimension,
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
        let Quantity { value, dimension } = self.call(name, inside, 0)?;
        Some(Quantity {
            value: if value.is_nan() { 0.0 } else { value },
            dimension,
        })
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
        let first = self.sum(parts.next()?, depth)?;
        let Quantity { value, dimension } = first;
        let number = |value| Some(Quantity::number(value));
        let one = match name.as_str() {
            "calc" => Some(first),
            "abs" => Some(Quantity {
                value: value.abs(),
                dimension,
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
                    .filter(|next| next.dimension == dimension)?;
                result = if name == "min" {
                    min(result, next.value)
                } else {
                    max(result, next.value)
                };
            }
            return Some(Quantity {
                value: result,
                dimension,
            });
        }
        let second = match parts.next() {
            Some(part) => self
                .sum(part, depth)
                .filter(|second| second.dimension == dimension)?,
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
            .then_some(Quantity { value, dimension })
    }

    fn clamp(&self, parts: [Values<'_>; 3], depth: u8) -> Option<Quantity> {
        let [low, middle, high] = parts;
        let result = self.sum(middle, depth)?;
        let limit = |part: Values<'_>, none: f64| {
            if matches!(part.clone().only(), Some(Value::Token(TokenKind::Ident(name)))
                if name.eq_ignore_ascii_case("none"))
            {
                return Some(none);
            }
            let limit = self.sum(part, depth)?;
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
            total = if is_times {
                Quantity {
                    value: total.value * by.value,
                    dimension: total.dimension.combine(by.dimension, i8::checked_add)?,
                }
            } else {
                Quantity {
                    value: total.value / by.value,
                    dimension: total.dimension.combine(by.dimension, i8::checked_sub)?,
                }
            };
            *values = next;
        }
    }

    fn operand(&self, value: Value<'_>, depth: u8) -> Option<Quantity> {
        match value {
            Value::Token(TokenKind::Number(number)) => Some(Quantity::number(number.value)),
            Value::Token(TokenKind::Dimension(number, unit)) => self.dimension(*number, unit),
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
    fn depth_has_an_end() {
        let nested = |depth: usize| format!("calc({}1{})", "(".repeat(depth), ")".repeat(depth));
        assert!(result(&nested(31)).is_some());
        assert!(result(&nested(32)).is_none());
        assert!(result(&nested(1_000_000)).is_none());
    }
}

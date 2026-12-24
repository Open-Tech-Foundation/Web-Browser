use crate::math::{Dimension, Quantity, Units};
use crate::token::{Bracket, TokenKind};
use crate::values::{Value, Values};

/// How deep the conditions of a media query may be inside each other. What is
/// deeper is not understood.
const MAX_DEPTH: u8 = 32;

/// What a page is told of where it is shown.
///
/// Most of what media queries can ask has the same answer for every user, so it is
/// not here: see SPEC §6.1. What is here must be made the same for as many users as
/// can be, by who fills it in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Device {
    /// The size of the page's window, and the default font.
    pub units: Units,
    /// How many device pixels are on the side of a CSS pixel.
    pub pixel_ratio: f64,
    /// Whether the user wants light text on a dark ground.
    pub is_dark: bool,
    /// Whether the user wants less motion.
    pub reduces_motion: bool,
    /// The contrast that the user wants.
    pub contrast: Contrast,
    /// Whether scripts run.
    pub has_scripts: bool,
}

/// How much contrast is wanted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Contrast {
    /// Nothing was said.
    #[default]
    Any,
    /// More.
    More,
    /// Less.
    Less,
}

/// The answer to a media query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaAnswer {
    /// It is so.
    Yes,
    /// It is not so.
    No,
    /// It asks for what we do not know, and that matters. Counts as no.
    Unknown,
    /// It is not a media query. Counts as no.
    Invalid,
}

/// Yes, no, or `None` for what is not known.
type Answer = Option<bool>;

/// What does not follow the syntax.
struct Invalid;

impl Device {
    /// Whether media queries, with commas between them, match: if any does, or if
    /// there are none.
    #[must_use]
    pub fn matches(&self, queries: &Values<'_>) -> bool {
        let mut answers = self.answers(queries).peekable();
        answers.peek().is_none() || answers.any(|answer| answer == MediaAnswer::Yes)
    }

    /// The answer to each of some media queries.
    pub fn answers<'a>(&self, queries: &Values<'a>) -> impl Iterator<Item = MediaAnswer> + use<'a> {
        let mut rest = queries.clone();
        rest.skip_whitespace();
        let count = if rest.is_empty() { 0 } else { usize::MAX };
        let device = *self;
        rest.split_all()
            .take(count)
            .map(move |query| match device.query(query) {
                Ok(Some(true)) => MediaAnswer::Yes,
                Ok(Some(false)) => MediaAnswer::No,
                Ok(None) => MediaAnswer::Unknown,
                Err(Invalid) => MediaAnswer::Invalid,
            })
    }

    fn query(&self, mut values: Values<'_>) -> Result<Answer, Invalid> {
        values.skip_whitespace();
        let mut rest = values.clone();
        let Some(mut first) = take_ident(&mut rest) else {
            return self.condition(values, true, 0);
        };
        let is_not = first.eq_ignore_ascii_case("not");
        if is_not || first.eq_ignore_ascii_case("only") {
            rest.skip_whitespace();
            first = match take_ident(&mut rest) {
                Some(next) => next,
                None if is_not => return self.condition(values, true, 0),
                None => return Err(Invalid),
            };
        }
        let kind = first.to_ascii_lowercase();
        if matches!(kind.as_str(), "not" | "only" | "and" | "or" | "layer") {
            return Err(Invalid);
        }
        let is_kind = matches!(kind.as_str(), "all" | "screen");
        rest.skip_whitespace();
        let answer = if rest.is_empty() {
            Some(is_kind)
        } else {
            if !take_ident(&mut rest).is_some_and(|word| word.eq_ignore_ascii_case("and")) {
                return Err(Invalid);
            }
            and(Some(is_kind), self.condition(rest, false, 0)?)
        };
        Ok(if is_not { not(answer) } else { answer })
    }

    /// Features with `not`, `and` or `or`.
    fn condition(
        &self,
        mut values: Values<'_>,
        has_or: bool,
        depth: u8,
    ) -> Result<Answer, Invalid> {
        values.skip_whitespace();
        let mut rest = values.clone();
        if take_ident(&mut rest).is_some_and(|word| word.eq_ignore_ascii_case("not")) {
            let answer = self.in_brackets(&mut rest, depth)?;
            rest.skip_whitespace();
            return if rest.is_empty() {
                Ok(not(answer))
            } else {
                Err(Invalid)
            };
        }
        let mut answer = self.in_brackets(&mut values, depth)?;
        // Which of the two it is, once there is one.
        let mut is_or = None;
        loop {
            values.skip_whitespace();
            if values.is_empty() {
                return Ok(answer);
            }
            let word = take_ident(&mut values).ok_or(Invalid)?;
            let next_is_or = word.eq_ignore_ascii_case("or");
            if !next_is_or && !word.eq_ignore_ascii_case("and")
                || next_is_or && !has_or
                || is_or.is_some_and(|is_or| is_or != next_is_or)
            {
                return Err(Invalid);
            }
            is_or = Some(next_is_or);
            let next = self.in_brackets(&mut values, depth)?;
            answer = if next_is_or {
                not(and(not(answer), not(next)))
            } else {
                and(answer, next)
            };
        }
    }

    fn in_brackets(&self, values: &mut Values<'_>, depth: u8) -> Result<Answer, Invalid> {
        values.skip_whitespace();
        let inside = match values.next() {
            Some(Value::Block(Bracket::Round, inside)) => {
                let depth = depth.saturating_add(1);
                if depth < MAX_DEPTH
                    && let Ok(answer) = self.condition(inside.clone(), true, depth)
                {
                    return Ok(answer);
                }
                if let Some(answer) = self.feature(inside.clone()) {
                    return Ok(Some(answer));
                }
                inside
            }
            Some(Value::Function(_, inside)) => inside,
            _ => return Err(Invalid),
        };
        // This may come to mean something, but does not yet.
        if inside.is_any_value() {
            Ok(None)
        } else {
            Err(Invalid)
        }
    }

    /// Whether a feature is so. `None` if it, or its value, is not known.
    fn feature(&self, mut values: Values<'_>) -> Answer {
        values.skip_whitespace();
        let mut rest = values.clone();
        if let Some(name) = take_ident(&mut rest) {
            rest.skip_whitespace();
            if rest.is_empty() {
                return Some(self.state_of(name)?.is_something());
            }
            if rest.eat(&TokenKind::Colon) {
                let state = self.state_of(name);
                if let Some(state) = state {
                    return state.is(self, rest);
                }
                let (start, name) = name.split_at_checked(4)?;
                let is_max = start.eq_ignore_ascii_case("max-");
                if !is_max && !start.eq_ignore_ascii_case("min-") {
                    return None;
                }
                let comparison = Comparison {
                    is_less: is_max,
                    is_greater: !is_max,
                    or_equal: true,
                };
                let (number, other) = self.state_of(name)?.compared_with(self, rest)?;
                return Some(comparison.holds(number, other));
            }
        }
        self.range(values)
    }

    /// `(width > 1px)`, or `(1px < width <= 2px)`.
    fn range(&self, values: Values<'_>) -> Answer {
        let (first, sign, rest) = split_comparison(&values)?;
        let (second, third) = match split_comparison(&rest) {
            None => (rest, None),
            Some((second, sign, rest)) => (second, Some((sign, rest))),
        };
        let name = |values: &Values<'_>| match values.clone().only() {
            Some(Value::Token(TokenKind::Ident(name))) => self.state_of(name),
            _ => None,
        };
        if let Some((second_sign, third)) = third {
            // Both must point the same way.
            if sign.is_less != second_sign.is_less
                || sign.is_greater != second_sign.is_greater
                || !sign.is_less && !sign.is_greater
            {
                return None;
            }
            let state = name(&second)?;
            let (number, low) = state.compared_with(self, first)?;
            let (_, high) = state.compared_with(self, third)?;
            return Some(sign.holds(low, number) && second_sign.holds(number, high));
        }
        if let Some(state) = name(&first) {
            let (number, other) = state.compared_with(self, second)?;
            return Some(sign.holds(number, other));
        }
        let (number, other) = name(&second)?.compared_with(self, first)?;
        Some(sign.holds(other, number))
    }

    /// How it is with a feature, if there is such a one.
    fn state_of(&self, name: &str) -> Option<State> {
        let Units { width, height, .. } = self.units;
        let ratio = if height == 0.0 {
            f64::INFINITY
        } else {
            width / height
        };
        let words = |now, all| State::Word { now, none: "", all };
        let with_none = |now, none, all| State::Word { now, none, all };
        let preference = |now, all| State::Word {
            now,
            none: "no-preference",
            all,
        };
        Some(match name.to_ascii_lowercase().as_str() {
            // The screen is said to be as large as the page.
            "width" | "device-width" => State::Length(width),
            "height" | "device-height" => State::Length(height),
            "aspect-ratio" | "device-aspect-ratio" => State::Ratio(ratio),
            "orientation" => {
                let now = if height >= width {
                    "portrait"
                } else {
                    "landscape"
                };
                words(now, &["portrait", "landscape"])
            }
            "resolution" => State::Resolution(self.pixel_ratio),
            "prefers-color-scheme" => words(
                if self.is_dark { "dark" } else { "light" },
                &["light", "dark"],
            ),
            "prefers-reduced-motion" => {
                let now = if self.reduces_motion {
                    "reduce"
                } else {
                    "no-preference"
                };
                preference(now, &["no-preference", "reduce"])
            }
            "prefers-contrast" => {
                let now = match self.contrast {
                    Contrast::Any => "no-preference",
                    Contrast::More => "more",
                    Contrast::Less => "less",
                };
                preference(now, &["no-preference", "more", "less", "custom"])
            }
            "scripting" => {
                let now = if self.has_scripts { "enabled" } else { "none" };
                with_none(now, "none", &["none", "initial-only", "enabled"])
            }

            // The same for every user.
            "color" => State::Integer(8.0),
            "color-index" | "monochrome" => State::Integer(0.0),
            "color-gamut" | "video-color-gamut" => words("srgb", &["srgb", "p3", "rec2020"]),
            "dynamic-range" | "video-dynamic-range" => words("standard", &["standard", "high"]),
            "hover" | "any-hover" => with_none("hover", "none", &["none", "hover"]),
            "pointer" | "any-pointer" => with_none("fine", "none", &["none", "coarse", "fine"]),
            "update" => with_none("fast", "none", &["none", "slow", "fast"]),
            "overflow-block" => with_none("scroll", "none", &["none", "scroll", "paged"]),
            "overflow-inline" => with_none("scroll", "none", &["none", "scroll"]),
            "display-mode" => words(
                "browser",
                &[
                    "browser",
                    "application",
                    "fullscreen",
                    "standalone",
                    "minimal-ui",
                    "picture-in-picture",
                ],
            ),
            "grid" => State::Grid,
            // Only televisions have one.
            "scan" => words("", &["interlace", "progressive"]),
            "forced-colors" => with_none("none", "none", &["none", "active"]),
            "inverted-colors" => with_none("none", "none", &["none", "inverted"]),
            "prefers-reduced-transparency" | "prefers-reduced-data" => {
                preference("no-preference", &["no-preference", "reduce"])
            }
            _ => return None,
        })
    }
}

/// How it is with a feature.
#[derive(Clone, Copy)]
enum State {
    /// In CSS pixels.
    Length(f64),
    /// Of a width to a height.
    Ratio(f64),
    /// In device pixels per CSS pixel.
    Resolution(f64),
    /// Always a whole number.
    Integer(f64),
    /// 0, where 1 is possible.
    Grid,
    Word {
        now: &'static str,
        /// The one that counts as no when no value is given.
        none: &'static str,
        all: &'static [&'static str],
    },
}

impl State {
    /// Whether the feature is so when no value is given.
    fn is_something(self) -> bool {
        match self {
            Self::Length(n) | Self::Ratio(n) | Self::Resolution(n) | Self::Integer(n) => n != 0.0,
            Self::Grid => false,
            Self::Word { now, none, .. } => now != none && !now.is_empty(),
        }
    }

    /// Whether the feature has this value.
    fn is(self, device: &Device, values: Values<'_>) -> Answer {
        match self {
            Self::Word { now, all, .. } => {
                let Some(Value::Token(TokenKind::Ident(word))) = values.only() else {
                    return None;
                };
                let word = all.iter().find(|known| word.eq_ignore_ascii_case(known))?;
                Some(*word == now)
            }
            Self::Grid => {
                let value = integer(device, values).filter(|n| *n == 0.0 || *n == 1.0)?;
                Some(value == 0.0)
            }
            _ => {
                let (number, other) = self.compared_with(device, values)?;
                Some(is_same(number, other))
            }
        }
    }

    /// Its number and the one that is written, for a feature that has an order.
    fn compared_with(self, device: &Device, values: Values<'_>) -> Option<(f64, f64)> {
        Some(match self {
            Self::Length(now) => (now, length(device, values)?),
            Self::Ratio(now) => (now, ratio(device, values)?),
            Self::Resolution(now) => (now, resolution(device, values)?),
            Self::Integer(now) => (now, integer(device, values)?),
            Self::Grid | Self::Word { .. } => return None,
        })
    }
}

/// `<`, `<=`, `=`, `>=` or `>`.
#[derive(Clone, Copy)]
struct Comparison {
    is_less: bool,
    is_greater: bool,
    or_equal: bool,
}

impl Comparison {
    fn holds(self, a: f64, b: f64) -> bool {
        if is_same(a, b) {
            return self.or_equal;
        }
        self.is_less && a < b || self.is_greater && a > b
    }
}

/// Whether two numbers are the same but for what is lost in calculating, as with
/// `2.54cm` and `96px`.
fn is_same(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-9 * a.abs().min(b.abs())
}

/// What is before the first comparison, the comparison, and what is after.
fn split_comparison<'a>(values: &Values<'a>) -> Option<(Values<'a>, Comparison, Values<'a>)> {
    let is_sign = |kind: &TokenKind| matches!(kind, TokenKind::Delim('<' | '>' | '='));
    let (before, mut after) = values.split_at(values.position_of(is_sign));
    let Some(Value::Token(TokenKind::Delim(sign))) = after.next() else {
        return None;
    };
    let or_equal = *sign == '=' || after.eat(&TokenKind::Delim('='));
    Some((
        before,
        Comparison {
            is_less: *sign == '<',
            is_greater: *sign == '>',
            or_equal,
        },
        after,
    ))
}

fn take_ident<'a>(values: &mut Values<'a>) -> Option<&'a str> {
    let mut next = values.clone();
    let Some(Value::Token(TokenKind::Ident(name))) = next.next() else {
        return None;
    };
    *values = next;
    Some(name)
}

fn not(answer: Answer) -> Answer {
    answer.map(|answer| !answer)
}

/// No if either is, whatever the other may be.
fn and(a: Answer, b: Answer) -> Answer {
    match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

/// The result of a function of mathematics, if it counts this.
fn calculated(device: &Device, value: &Value<'_>, wanted: Dimension) -> Option<f64> {
    let Value::Function(name, inside) = value else {
        return None;
    };
    let Quantity { value, dimension } = device.units.function(name, inside)?;
    (dimension == wanted).then_some(value)
}

fn length(device: &Device, values: Values<'_>) -> Option<f64> {
    match values.only()? {
        Value::Token(TokenKind::Number(number)) if number.value == 0.0 => Some(0.0),
        Value::Token(TokenKind::Dimension(number, unit)) => device
            .units
            .dimension(*number, unit)
            .filter(|quantity| quantity.dimension == Dimension::LENGTH)
            .map(|quantity| quantity.value),
        value => calculated(device, &value, Dimension::LENGTH),
    }
}

fn integer(device: &Device, values: Values<'_>) -> Option<f64> {
    match values.only()? {
        Value::Token(TokenKind::Number(number)) => number.integer.map(f64::from),
        value => Some((calculated(device, &value, Dimension::NUMBER)? + 0.5).floor()),
    }
}

/// Written numbers may not be below 0 here. Those that are calculated become 0.
fn resolution(device: &Device, values: Values<'_>) -> Option<f64> {
    match values.only()? {
        Value::Token(TokenKind::Ident(word)) if word.eq_ignore_ascii_case("infinite") => {
            Some(f64::INFINITY)
        }
        Value::Token(TokenKind::Dimension(number, unit)) => device
            .units
            .dimension(*number, unit)
            .filter(|quantity| quantity.dimension == Dimension::RESOLUTION)
            .map(|quantity| quantity.value)
            .filter(|value| *value >= 0.0),
        value => Some(calculated(device, &value, Dimension::RESOLUTION)?.max(0.0)),
    }
}

/// The same for the two numbers of a ratio. What is to 0 is infinite, 0 included.
fn ratio(device: &Device, values: Values<'_>) -> Option<f64> {
    let part = |values: Values<'_>| match values.only()? {
        Value::Token(TokenKind::Number(number)) => Some(number.value).filter(|value| *value >= 0.0),
        value => Some(calculated(device, &value, Dimension::NUMBER)?.max(0.0)),
    };
    let slash = values.position_of(|kind| *kind == TokenKind::Delim('/'));
    let (width, mut rest) = values.split_at(slash);
    let width = part(width)?;
    if rest.next().is_none() {
        return Some(width);
    }
    let height = part(rest)?;
    Some(if height == 0.0 {
        f64::INFINITY
    } else {
        width / height
    })
}

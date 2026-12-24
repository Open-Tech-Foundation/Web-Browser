use std::fmt;
use std::sync::Arc;

use otf_browser_css::{Kind, Percent, TokenKind, Value, Values};

use super::keywords::Word;
use super::number::{Decimal, angle, number_from, positive};
use super::{Reader, optional, word};
use crate::declaration::Keyword;

/// A font to use, if it is there and has the character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Family {
    /// The one of this name.
    Named(Arc<str>),
    /// The one the browser has for a purpose.
    Generic(Generic),
}

macro_rules! generics {
    ($($value:ident $word:literal,)*) => {
        /// What a font is for.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Generic {
            $(#[doc = concat!("`", $word, "`")] $value,)*
        }

        impl Word for Generic {
            fn from_word(word: &str) -> Option<Self> {
                $(if word.eq_ignore_ascii_case($word) {
                    return Some(Self::$value);
                })*
                None
            }
        }

        impl fmt::Display for Generic {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(match self { $(Self::$value => $word,)* })
            }
        }
    };
}

generics! {
    Serif "serif",
    SansSerif "sans-serif",
    Cursive "cursive",
    Fantasy "fantasy",
    Monospace "monospace",
    SystemUi "system-ui",
    Math "math",
    UiSerif "ui-serif",
    UiSansSerif "ui-sans-serif",
    UiMonospace "ui-monospace",
    UiRounded "ui-rounded",
}

/// Takes a list of fonts, which goes on to the end.
pub(crate) fn families(values: &mut Values<'_>, _: &Reader) -> Option<Arc<[Family]>> {
    let ends_with_comma = values
        .clone()
        .filter(|value| !matches!(value, Value::Token(TokenKind::Whitespace)))
        .last()
        .is_some_and(|last| matches!(last, Value::Token(TokenKind::Comma)));
    let families: Option<Arc<[Family]>> = values.split_commas().map(|part| family(&part)).collect();
    while values.next().is_some() {}
    families.filter(|families| !families.is_empty() && !ends_with_comma)
}

fn family(values: &Values<'_>) -> Option<Family> {
    if let Some(Value::Token(TokenKind::String(name))) = values.clone().only() {
        return Some(Family::Named((&**name).into()));
    }
    if let Some(generic) = values.as_word().and_then(Generic::from_word) {
        return Some(Family::Generic(generic));
    }
    // A name without quotes is words with one space between them. It cannot begin with
    // the name of a purpose, which would be read first.
    let mut rest = values.clone();
    let first = rest.clone().take_one()?;
    if first.as_word().and_then(Generic::from_word).is_some() {
        return None;
    }
    let mut name = String::new();
    while let Some(one) = rest.take_one().filter(|one| !one.is_empty()) {
        let word = one.as_word()?;
        if Keyword::from_word(word).is_some() || word.eq_ignore_ascii_case("default") {
            return None;
        }
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(word);
        rest.skip_whitespace();
    }
    (!name.is_empty()).then(|| Family::Named(name.into()))
}

/// How the letters of a font lean.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slant {
    /// Not.
    Normal,
    /// As in handwriting.
    Italic,
    /// By so many degrees.
    Oblique(f64),
}

/// How much letters lean if it is not said.
const USUAL_ANGLE: f64 = 14.0;

impl fmt::Display for Slant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Normal => f.write_str("normal"),
            Self::Italic => f.write_str("italic"),
            Self::Oblique(angle) if *angle == USUAL_ANGLE => f.write_str("oblique"),
            Self::Oblique(angle) => write!(f, "oblique {}deg", Decimal(*angle)),
        }
    }
}

pub(crate) fn slant(values: &mut Values<'_>, reader: &Reader) -> Option<Slant> {
    let word = word(values)?;
    if word.eq_ignore_ascii_case("normal") {
        return Some(Slant::Normal);
    } else if word.eq_ignore_ascii_case("italic") {
        return Some(Slant::Italic);
    } else if !word.eq_ignore_ascii_case("oblique") {
        return None;
    }
    let mut rest = values.clone();
    let one = rest.take_one();
    let is_calculated = matches!(one.and_then(Values::only), Some(Value::Function(..)));
    let angle = match optional(values, reader, angle) {
        Some(angle) if is_calculated => angle.clamp(-90.0, 90.0),
        Some(angle) if (-90.0..=90.0).contains(&angle) => angle,
        Some(_) => return None,
        None => USUAL_ANGLE,
    };
    Some(if angle == 0.0 {
        Slant::Normal
    } else {
        Slant::Oblique(angle)
    })
}

/// How bold a font is, from 1 to 1000. `bolder` and `lighter` are by the parent.
pub(crate) fn font_weight(values: &mut Values<'_>, reader: &Reader) -> Option<f64> {
    let named = optional(values, reader, |values, reader| {
        let parent = reader.parent_weight;
        Some(match word(values)?.to_ascii_lowercase().as_str() {
            "normal" => 400.0,
            "bold" => 700.0,
            "bolder" if parent < 350.0 => 400.0,
            "bolder" if parent < 550.0 => 700.0,
            "bolder" => parent.max(900.0),
            "lighter" if parent < 550.0 => parent.min(100.0),
            "lighter" if parent < 750.0 => 400.0,
            "lighter" => 700.0,
            _ => return None,
        })
    });
    if named.is_some() {
        return named;
    }
    let is_calculated = matches!(
        values.clone().take_one().and_then(Values::only),
        Some(Value::Function(..))
    );
    let weight = number_from(values, reader, 1.0)?;
    (weight <= 1000.0 || is_calculated).then_some(weight.min(1000.0))
}

/// How wide the letters are, in percent.
pub(crate) fn stretch(values: &mut Values<'_>, reader: &Reader) -> Option<f64> {
    if let Some(width) = optional(values, reader, |values, _| stretch_word(word(values)?)) {
        return Some(width);
    }
    let one = values.take_one()?.only()?;
    let amount = reader.units.amount(&one, Percent::Itself)?;
    let is_valid = amount.kind == Kind::Percentage && (amount.value >= 0.0 || amount.is_calculated);
    is_valid.then_some(amount.value.clamp(0.0, 1000.0))
}

pub(crate) fn stretch_word(word: &str) -> Option<f64> {
    [
        ("normal", 100.0),
        ("ultra-condensed", 50.0),
        ("extra-condensed", 62.5),
        ("condensed", 75.0),
        ("semi-condensed", 87.5),
        ("semi-expanded", 112.5),
        ("expanded", 125.0),
        ("extra-expanded", 150.0),
        ("ultra-expanded", 200.0),
    ]
    .into_iter()
    .find(|(name, _)| word.eq_ignore_ascii_case(name))
    .map(|(_, width)| width)
}

/// The size of a font, in CSS pixels.
pub(crate) fn font_size(values: &mut Values<'_>, reader: &Reader) -> Option<f64> {
    let named = optional(values, reader, |values, reader| {
        Some(match word(values)?.to_ascii_lowercase().as_str() {
            "xx-small" => MEDIUM * 3.0 / 5.0,
            "x-small" => MEDIUM * 3.0 / 4.0,
            "small" => MEDIUM * 8.0 / 9.0,
            "medium" => MEDIUM,
            "large" => MEDIUM * 6.0 / 5.0,
            "x-large" => MEDIUM * 3.0 / 2.0,
            "xx-large" => MEDIUM * 2.0,
            "xxx-large" => MEDIUM * 3.0,
            "smaller" => reader.parent_size / 1.2,
            "larger" => reader.parent_size * 1.2,
            _ => return None,
        })
    });
    let size = match named {
        Some(size) => size,
        None => positive(values, reader)?.resolve(reader.parent_size),
    };
    Some(size.clamp(0.0, MAX_FONT_SIZE))
}

/// The size of a font if nothing is said, in CSS pixels. It is the same for all users,
/// who can zoom instead.
pub(crate) const MEDIUM: f64 = 16.0;

/// Letters are not larger than this, in CSS pixels.
const MAX_FONT_SIZE: f64 = 10_000.0;

/// How high a line is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineHeight {
    /// As the font has it.
    Normal,
    /// So many times the size of the font, also in what is in the element.
    Number(f64),
    /// So many CSS pixels.
    Length(f64),
}

impl fmt::Display for LineHeight {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Normal => f.write_str("normal"),
            Self::Number(number) => Decimal(*number).fmt(f),
            Self::Length(length) => write!(f, "{}px", Decimal(*length)),
        }
    }
}

pub(crate) fn line_height(values: &mut Values<'_>, reader: &Reader) -> Option<LineHeight> {
    if super::eat_word(values, "normal") {
        return Some(LineHeight::Normal);
    }
    if let Some(number) = optional(values, reader, super::number) {
        return Some(LineHeight::Number(number));
    }
    let length = positive(values, reader)?;
    let size = reader.units.font.size;
    Some(LineHeight::Length(length.resolve(size).max(0.0)))
}

/// Whether the name of a font can be written without quotes.
fn is_plain(name: &str) -> bool {
    name.split(' ').all(|word| {
        word.starts_with(|c: char| c.is_ascii_alphabetic())
            && word
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            && Generic::from_word(word).is_none()
            && Keyword::from_word(word).is_none()
            && !word.eq_ignore_ascii_case("default")
    })
}

/// Fonts, the best first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Families(pub Arc<[Family]>);

impl fmt::Display for Families {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, family) in self.0.iter().enumerate() {
            f.write_str(if index == 0 { "" } else { ", " })?;
            match family {
                Family::Named(name) if is_plain(name) => f.write_str(name)?,
                Family::Named(name) => write!(f, "{name:?}")?,
                Family::Generic(generic) => generic.fmt(f)?,
            }
        }
        Ok(())
    }
}

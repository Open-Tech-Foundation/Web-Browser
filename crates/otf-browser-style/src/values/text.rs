use std::fmt;
use std::sync::Arc;

use otf_browser_css::{TokenKind, Value, Values};

use super::number::Decimal;
use super::{
    LengthPercentage, Reader, eat_word, length, length_percentage, number, optional, word,
};
use crate::declaration::Keyword;

/// How far the first line of a paragraph is from the others.
#[derive(Clone, Debug, PartialEq)]
pub struct TextIndent {
    /// By this.
    pub length: LengthPercentage,
    /// Whether it is the other lines instead.
    pub hanging: bool,
    /// Whether it is so after each line break of the text.
    pub each_line: bool,
}

impl fmt::Display for TextIndent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.length.fmt(f)?;
        f.write_str(if self.hanging { " hanging" } else { "" })?;
        f.write_str(if self.each_line { " each-line" } else { "" })
    }
}

pub(crate) fn text_indent(values: &mut Values<'_>, reader: &Reader) -> Option<TextIndent> {
    let mut length = None;
    let mut hanging = false;
    let mut each_line = false;
    loop {
        if length.is_none() {
            length = optional(values, reader, length_percentage);
            if length.is_some() {
                continue;
            }
        }
        if !hanging && eat_word(values, "hanging") {
            hanging = true;
        } else if !each_line && eat_word(values, "each-line") {
            each_line = true;
        } else {
            break;
        }
    }
    Some(TextIndent {
        length: length?,
        hanging,
        each_line,
    })
}

/// How much is added between letters.
#[derive(Clone, Debug, PartialEq)]
pub struct LetterSpacing(pub LengthPercentage);

impl fmt::Display for LetterSpacing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 == LengthPercentage::ZERO {
            return f.write_str("normal");
        }
        self.0.fmt(f)
    }
}

pub(crate) fn letter_spacing(values: &mut Values<'_>, reader: &Reader) -> Option<LetterSpacing> {
    word_spacing(values, reader).map(LetterSpacing)
}

pub(crate) fn word_spacing(values: &mut Values<'_>, reader: &Reader) -> Option<LengthPercentage> {
    if eat_word(values, "normal") {
        return Some(LengthPercentage::ZERO);
    }
    length_percentage(values, reader)
}

/// How far apart the places are that a tab goes to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TabSize {
    /// So many spaces.
    Spaces(f64),
    /// So many CSS pixels.
    Length(f64),
}

impl fmt::Display for TabSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spaces(number) => Decimal(*number).fmt(f),
            Self::Length(length) => write!(f, "{}px", Decimal(*length)),
        }
    }
}

pub(crate) fn tab_size(values: &mut Values<'_>, reader: &Reader) -> Option<TabSize> {
    if let Some(spaces) = optional(values, reader, number) {
        return Some(TabSize::Spaces(spaces));
    }
    length(values, reader).map(TabSize::Length)
}

/// Which letters are shown instead of those of the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextTransform {
    /// Capital or small ones.
    pub case: Option<Case>,
    /// Those as wide as an ideograph.
    pub full_width: bool,
    /// Large kana for small ones.
    pub full_size_kana: bool,
}

/// Capital or small letters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// The first of each word is a capital.
    Capitalize,
    /// All are capitals.
    Upper,
    /// None are.
    Lower,
}

impl fmt::Display for TextTransform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let case = match self.case {
            Some(Case::Capitalize) => "capitalize",
            Some(Case::Upper) => "uppercase",
            Some(Case::Lower) => "lowercase",
            None => "",
        };
        let width = if self.full_width { "full-width" } else { "" };
        let kana = if self.full_size_kana {
            "full-size-kana"
        } else {
            ""
        };
        let mut is_first = true;
        for word in [case, width, kana]
            .into_iter()
            .filter(|word| !word.is_empty())
        {
            f.write_str(if is_first { "" } else { " " })?;
            f.write_str(word)?;
            is_first = false;
        }
        f.write_str(if is_first { "none" } else { "" })
    }
}

pub(crate) fn text_transform(values: &mut Values<'_>, _: &Reader) -> Option<TextTransform> {
    let mut result = TextTransform::default();
    if eat_word(values, "none") {
        return Some(result);
    }
    while let Some(one) = values.take_one().filter(|one| !one.is_empty()) {
        let case = match one.as_word()?.to_ascii_lowercase().as_str() {
            "full-width" if !result.full_width => {
                result.full_width = true;
                continue;
            }
            "full-size-kana" if !result.full_size_kana => {
                result.full_size_kana = true;
                continue;
            }
            "capitalize" => Case::Capitalize,
            "uppercase" => Case::Upper,
            "lowercase" => Case::Lower,
            _ => return None,
        };
        if result.case.replace(case).is_some() {
            return None;
        }
    }
    (result != TextTransform::default()).then_some(result)
}

/// The marker of a list item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListStyleType {
    /// None.
    None,
    /// Always this text.
    Text(Arc<str>),
    /// By the style of counting of this name. If there is none, it is `decimal`.
    Counter(Arc<str>),
}

impl fmt::Display for ListStyleType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("none"),
            Self::Text(text) => write!(f, "{text:?}"),
            Self::Counter(name) => f.write_str(name),
        }
    }
}

pub(crate) fn list_style_type(values: &mut Values<'_>, _: &Reader) -> Option<ListStyleType> {
    let one = values.take_one()?;
    if let Value::Token(TokenKind::String(text)) = one.clone().only()? {
        return Some(ListStyleType::Text((&**text).into()));
    }
    let name = word(&mut one.clone())?;
    if name.eq_ignore_ascii_case("none") {
        return Some(ListStyleType::None);
    }
    if Keyword::from_word(name).is_some() || name.eq_ignore_ascii_case("default") {
        return None;
    }
    // The names of the standard are the same in capitals. Others are not.
    let lower = name.to_ascii_lowercase();
    Some(ListStyleType::Counter(if COUNTERS.contains(&&*lower) {
        lower.into()
    } else {
        name.into()
    }))
}

const COUNTERS: [&str; 17] = [
    "disc",
    "circle",
    "square",
    "disclosure-open",
    "disclosure-closed",
    "decimal",
    "decimal-leading-zero",
    "lower-roman",
    "upper-roman",
    "lower-greek",
    "lower-latin",
    "upper-latin",
    "armenian",
    "georgian",
    "lower-alpha",
    "upper-alpha",
    "hebrew",
];

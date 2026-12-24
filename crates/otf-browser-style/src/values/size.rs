use std::fmt;

use super::number::{Decimal, positive};
use super::{
    LengthPercentage, Reader, eat_sign, eat_word, integer, length, number, optional, word,
};
use otf_browser_css::Values;

/// How wide or high a box is to be.
#[derive(Clone, Debug, PartialEq)]
pub enum Size {
    /// What fits the place. Not for the greatest size.
    Auto,
    /// No limit. Only for the greatest size.
    None,
    /// What `width` or `height` says. Only for `flex-basis`.
    Content,
    /// The least that the content fits in.
    MinContent,
    /// What the content takes if there is room for all of it.
    MaxContent,
    /// The room there is, but no more than the content takes and no less than it needs.
    FitContent,
    /// The room there is.
    Stretch,
    /// The same as `FitContent`, if this were the room there is.
    FitContentIn(LengthPercentage),
    /// Just this.
    Length(LengthPercentage),
}

impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => f.write_str("auto"),
            Self::None => f.write_str("none"),
            Self::Content => f.write_str("content"),
            Self::MinContent => f.write_str("min-content"),
            Self::MaxContent => f.write_str("max-content"),
            Self::FitContent => f.write_str("fit-content"),
            Self::Stretch => f.write_str("stretch"),
            Self::FitContentIn(length) => write!(f, "fit-content({length})"),
            Self::Length(length) => length.fmt(f),
        }
    }
}

/// Reads any size, `word` being what else can be there.
fn any_size(values: &mut Values<'_>, reader: &Reader, own: &[(&str, Size)]) -> Option<Size> {
    use otf_browser_css::Value;
    let mut one = values.take_one()?;
    if let Some(word) = one.as_word() {
        let common = [
            ("min-content", Size::MinContent),
            ("max-content", Size::MaxContent),
            ("fit-content", Size::FitContent),
            ("stretch", Size::Stretch),
        ];
        let mut all = own.iter().chain(&common);
        return all
            .find(|(name, _)| word.eq_ignore_ascii_case(name))
            .map(|(_, size)| size.clone());
    }
    if let Some(Value::Function(name, mut inside)) = one.clone().only()
        && name.eq_ignore_ascii_case("fit-content")
    {
        let length = positive(&mut inside, reader)?;
        inside.skip_whitespace();
        return inside.is_empty().then_some(Size::FitContentIn(length));
    }
    positive(&mut one, reader).map(Size::Length)
}

pub(crate) fn size(values: &mut Values<'_>, reader: &Reader) -> Option<Size> {
    any_size(values, reader, &[("auto", Size::Auto)])
}

pub(crate) fn min_size(values: &mut Values<'_>, reader: &Reader) -> Option<Size> {
    size(values, reader)
}

pub(crate) fn max_size(values: &mut Values<'_>, reader: &Reader) -> Option<Size> {
    any_size(values, reader, &[("none", Size::None)])
}

pub(crate) fn flex_basis(values: &mut Values<'_>, reader: &Reader) -> Option<Size> {
    let own = [("auto", Size::Auto), ("content", Size::Content)];
    any_size(values, reader, &own)
}

/// A margin, or how far a positioned box is from an edge.
#[derive(Clone, Debug, PartialEq)]
pub enum AutoLength {
    /// For layout to choose.
    Auto,
    /// Just this, which can be negative.
    Length(LengthPercentage),
}

impl AutoLength {
    /// No length.
    pub const ZERO: Self = Self::Length(LengthPercentage::ZERO);
}

impl fmt::Display for AutoLength {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => f.write_str("auto"),
            Self::Length(length) => length.fmt(f),
        }
    }
}

pub(crate) fn auto_length(values: &mut Values<'_>, reader: &Reader) -> Option<AutoLength> {
    if eat_word(values, "auto") {
        return Some(AutoLength::Auto);
    }
    super::length_percentage(values, reader).map(AutoLength::Length)
}

pub(crate) fn padding(values: &mut Values<'_>, reader: &Reader) -> Option<LengthPercentage> {
    positive(values, reader)
}

/// The gap between the rows or columns of a flexbox or grid.
#[derive(Clone, Debug, PartialEq)]
pub enum Gap {
    /// None there, and some between the columns of text.
    Normal,
    /// Just this.
    Length(LengthPercentage),
}

impl fmt::Display for Gap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Normal => f.write_str("normal"),
            Self::Length(length) => length.fmt(f),
        }
    }
}

pub(crate) fn gap(values: &mut Values<'_>, reader: &Reader) -> Option<Gap> {
    if eat_word(values, "normal") {
        return Some(Gap::Normal);
    }
    positive(values, reader).map(Gap::Length)
}

/// The width of a border, in whole pixels of the screen, but at least one.
pub(crate) fn border_width(values: &mut Values<'_>, reader: &Reader) -> Option<f64> {
    let width = match optional(values, reader, |values, _| width_word(word(values)?)) {
        Some(width) => width,
        None => length(values, reader)?,
    };
    let pixels = width * reader.pixel_ratio;
    Some(if pixels > 0.0 && pixels < 1.0 {
        1.0 / reader.pixel_ratio
    } else {
        pixels.floor() / reader.pixel_ratio
    })
}

fn width_word(word: &str) -> Option<f64> {
    [("thin", 1.0), ("medium", 3.0), ("thick", 5.0)]
        .into_iter()
        .find(|(name, _)| word.eq_ignore_ascii_case(name))
        .map(|(_, width)| width)
}

/// The distance between the cells of a table, across and down.
pub(crate) fn border_spacing(values: &mut Values<'_>, reader: &Reader) -> Option<(f64, f64)> {
    let across = length(values, reader)?;
    let down = optional(values, reader, length).unwrap_or(across);
    Some((across, down))
}

/// Where a positioned box is on the page's stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZIndex {
    /// With its parent.
    Auto,
    /// Here, with a stack of its own.
    Index(i32),
}

impl fmt::Display for ZIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => f.write_str("auto"),
            Self::Index(index) => index.fmt(f),
        }
    }
}

pub(crate) fn z_index(values: &mut Values<'_>, reader: &Reader) -> Option<ZIndex> {
    if eat_word(values, "auto") {
        return Some(ZIndex::Auto);
    }
    integer(values, reader).map(ZIndex::Index)
}

/// The width of a box for its height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AspectRatio {
    /// Whether an image has its own.
    pub is_auto: bool,
    /// A width and a height, if there are any.
    pub ratio: Option<(f64, f64)>,
}

impl AspectRatio {
    /// That of the image, if it is one.
    pub const AUTO: Self = Self {
        is_auto: true,
        ratio: None,
    };
}

impl fmt::Display for AspectRatio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_auto {
            f.write_str(if self.ratio.is_some() {
                "auto "
            } else {
                "auto"
            })?;
        }
        match self.ratio {
            Some((width, height)) => write!(f, "{} / {}", Decimal(width), Decimal(height)),
            None => Ok(()),
        }
    }
}

pub(crate) fn aspect_ratio(values: &mut Values<'_>, reader: &Reader) -> Option<AspectRatio> {
    let mut is_auto = eat_word(values, "auto");
    let ratio = optional(values, reader, |values, reader| {
        let width = number(values, reader)?;
        let height = if eat_sign(values, '/') {
            number(values, reader)?
        } else {
            1.0
        };
        Some((width, height))
    });
    is_auto = is_auto || eat_word(values, "auto");
    (is_auto || ratio.is_some()).then_some(AspectRatio { is_auto, ratio })
}

/// Two distances in CSS pixels, across and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing(pub f64, pub f64);

impl fmt::Display for Spacing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}px", Decimal(self.0))?;
        if self.0 != self.1 {
            write!(f, " {}px", Decimal(self.1))?;
        }
        Ok(())
    }
}

//! Gradients, and how backgrounds are placed.

use std::fmt;
use std::sync::Arc;

use otf_browser_css::{TokenKind, Value, Values};

use super::keywords::{Extent, Tile};
use super::number::{Decimal, angle, length, positive};
use super::size::{AutoLength, auto_length};
use super::{Color, LengthPercentage, Read, Reader, color, eat_word, length_percentage};
use super::{keyword, optional, whole, word};

/// Some values with commas between them. There is at least one.
#[derive(Clone, Debug, PartialEq)]
pub struct List<T>(pub Arc<[T]>);

impl<T> List<T> {
    /// The value for the background image of this number: they begin again if there are too
    /// few.
    #[must_use]
    pub fn cycle(&self, index: usize) -> Option<&T> {
        self.0.get(index.checked_rem(self.0.len())?)
    }
}

impl<T: fmt::Display> fmt::Display for List<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, one) in self.0.iter().enumerate() {
            f.write_str(if index == 0 { "" } else { ", " })?;
            one.fmt(f)?;
        }
        Ok(())
    }
}

/// The parts between commas. Nothing after a comma is not valid.
pub(crate) fn parts<'a>(values: &Values<'a>) -> Option<Vec<Values<'a>>> {
    let parts: Vec<Values<'a>> = values.split_commas().collect();
    let is_comma = |value: &Value<'_>| matches!(value, Value::Token(TokenKind::Comma));
    let commas = values.clone().filter(is_comma).count();
    (commas.checked_add(1) == Some(parts.len())).then_some(parts)
}

/// Takes all there is, as values with commas between them.
pub(crate) fn list<T>(values: &mut Values<'_>, reader: &Reader, read: Read<T>) -> Option<List<T>> {
    let all = parts(values)?;
    while values.next().is_some() {}
    let all: Option<Arc<[T]>> = all.iter().map(|one| whole(one, reader, read)).collect();
    all.map(List)
}

/// An image that a page draws by itself. Those of other files are not known yet.
#[derive(Clone, Debug, PartialEq)]
pub enum Image {
    /// `none`
    None,
    /// `linear-gradient()` and the like.
    Gradient(Arc<Gradient>),
}

/// Colours that go over into each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    /// Along what.
    pub shape: GradientShape,
    /// Whether the colours begin again after the last one.
    pub repeats: bool,
    /// The colours. The first and the last stop have one.
    pub stops: Vec<Stop>,
}

/// Along what the colours of a gradient change.
#[derive(Clone, Debug, PartialEq)]
pub enum GradientShape {
    /// In a direction, in degrees: up is 0, and right is 90.
    Linear(f64),
    /// Towards a side or a corner: to the right by the first number, and down by the second
    /// one, each of them being -1, 0 or 1.
    Towards(i8, i8),
    /// From a point to all sides.
    Radial(Ending, Edge, Edge),
}

/// Where a radial gradient ends.
#[derive(Clone, Debug, PartialEq)]
pub enum Ending {
    /// A circle that goes so far.
    Circle(Extent),
    /// An ellipse.
    Ellipse(Extent),
    /// A circle with a radius.
    Radius(f64),
    /// An ellipse with two.
    Radii(LengthPercentage, LengthPercentage),
}

/// A place on a gradient.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    /// The colour there. If there is none, it is half way between the two around it.
    pub color: Option<Color>,
    /// Where it is, if that was said.
    pub at: Option<LengthPercentage>,
}

/// A distance from the left or the top, or from the other side.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    /// Whether it is from the right or the bottom.
    pub is_from_end: bool,
    /// How far. Percentages are of the room that is left.
    pub offset: LengthPercentage,
}

impl Edge {
    /// At the left or the top.
    pub const START: Self = Self {
        is_from_end: false,
        offset: LengthPercentage::ZERO,
    };

    fn percent(percent: f64) -> Self {
        Self {
            is_from_end: false,
            offset: LengthPercentage::Sum {
                length: 0.0,
                percent: Some(percent),
            },
        }
    }

    /// How far it is from the left or the top, if `room` is left.
    #[must_use]
    pub fn resolve(&self, room: f64) -> f64 {
        let offset = self.offset.resolve(room);
        if self.is_from_end {
            room - offset
        } else {
            offset
        }
    }
}

impl fmt::Display for Edge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_from_end {
            write!(f, "calc(100% - {})", self.offset)
        } else {
            self.offset.fmt(f)
        }
    }
}

/// How large a background image is.
#[derive(Clone, Debug, PartialEq)]
pub enum BackgroundSize {
    /// As large as it must be to leave nothing free.
    Cover,
    /// As large as it can be with all of it seen.
    Contain,
    /// Its width and height.
    Of(AutoLength, AutoLength),
}

/// How a background image is repeated, across and down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackgroundRepeat(pub Tile, pub Tile);

/// A shadow of a box.
#[derive(Clone, Debug, PartialEq)]
pub struct Shadow {
    /// How far to the right.
    pub x: f64,
    /// How far down.
    pub y: f64,
    /// How soft its edge is.
    pub blur: f64,
    /// How much larger than the box it is.
    pub spread: f64,
    /// Its colour.
    pub color: Color,
    /// Whether it falls into the box.
    pub is_inset: bool,
}

/// The shadows of a box, the topmost first.
#[derive(Clone, Debug, PartialEq)]
pub struct Shadows(pub Arc<[Shadow]>);

/// How far a corner is rounded, across and down. Percentages are of the size of the box.
#[derive(Clone, Debug, PartialEq)]
pub struct Radius(pub LengthPercentage, pub LengthPercentage);

impl Radius {
    /// A corner that is not rounded.
    pub const ZERO: Self = Self(LengthPercentage::ZERO, LengthPercentage::ZERO);
}

pub(crate) fn radius(values: &mut Values<'_>, reader: &Reader) -> Option<Radius> {
    let across = positive(values, reader)?;
    let down = optional(values, reader, positive).unwrap_or_else(|| across.clone());
    Some(Radius(across, down))
}

/// Takes a length, also a negative one.
fn signed(values: &mut Values<'_>, reader: &Reader) -> Option<f64> {
    match length_percentage(values, reader)? {
        LengthPercentage::Sum {
            length,
            percent: None,
        } => Some(length),
        _ => None,
    }
}

fn shadow(values: &mut Values<'_>, reader: &Reader) -> Option<Shadow> {
    let (mut found, mut is_inset, mut lengths) = (None, false, None);
    loop {
        values.skip_whitespace();
        if values.is_empty() {
            break;
        }
        if !is_inset && eat_word(values, "inset") {
            is_inset = true;
        } else if lengths.is_none()
            && let Some(x) = optional(values, reader, signed)
        {
            let y = signed(values, reader)?;
            let blur = optional(values, reader, length);
            let spread = blur.and_then(|_| optional(values, reader, signed));
            lengths = Some((x, y, blur.unwrap_or(0.0), spread.unwrap_or(0.0)));
        } else if found.is_none() {
            found = Some(color(values, reader)?);
        } else {
            return None;
        }
    }
    let (x, y, blur, spread) = lengths?;
    Some(Shadow {
        x,
        y,
        blur,
        spread,
        color: found.unwrap_or(Color::Current),
        is_inset,
    })
}

pub(crate) fn shadows(values: &mut Values<'_>, reader: &Reader) -> Option<Shadows> {
    if eat_word(values, "none") {
        return Some(Shadows([].into()));
    }
    list(values, reader, shadow).map(|list| Shadows(list.0))
}

/// The places across and down in one to four values, each of them a word, a length, or a word
/// with a length.
pub(crate) type Places<'a> = (Vec<Values<'a>>, Vec<Values<'a>>);

pub(crate) fn places<'a>(all: &[Values<'a>]) -> Option<Places<'a>> {
    let is = |value: &Values<'_>, words: &[&str]| {
        let word = value.as_word();
        word.is_some_and(|word| words.iter().any(|one| word.eq_ignore_ascii_case(one)))
    };
    let across = |value: &Values<'_>| is(value, &["left", "right"]);
    let down = |value: &Values<'_>| is(value, &["top", "bottom"]);
    match all {
        [one] if down(one) => Some((Vec::new(), vec![one.clone()])),
        [one] => Some((vec![one.clone()], Vec::new())),
        [one, two] => {
            let is_turned = down(one) || across(two);
            // Only words can be the other way round.
            if is_turned && (one.as_word().is_none() || two.as_word().is_none()) {
                return None;
            }
            let (x, y) = if is_turned { (two, one) } else { (one, two) };
            Some((vec![x.clone()], vec![y.clone()]))
        }
        [_, _, _] | [_, _, _, _] => {
            let mut groups: Vec<Vec<Values<'a>>> = Vec::new();
            for value in all {
                match groups.last_mut() {
                    _ if value.as_word().is_some() => groups.push(vec![value.clone()]),
                    Some(group) => group.push(value.clone()),
                    None => return None,
                }
            }
            let [one, two] = <[Vec<Values<'a>>; 2]>::try_from(groups).ok()?;
            let is_turned = one.first().is_some_and(down) || two.first().is_some_and(across);
            Some(if is_turned { (two, one) } else { (one, two) })
        }
        _ => None,
    }
}

/// Reads one place, with the names that the start and the end have. Nothing is the middle.
fn edge_of(values: &[Values<'_>], reader: &Reader, names: [&str; 2]) -> Option<Edge> {
    let (first, rest) = match values {
        [] => return Some(Edge::percent(50.0)),
        [first, rest @ ..] => (first, rest),
    };
    let offset = |value| whole(value, reader, length_percentage);
    let Some(word) = first.as_word() else {
        let offset = offset(first).filter(|_| rest.is_empty())?;
        return Some(Edge {
            is_from_end: false,
            offset,
        });
    };
    if word.eq_ignore_ascii_case("center") {
        return rest.is_empty().then(|| Edge::percent(50.0));
    }
    let side = names
        .iter()
        .position(|name| word.eq_ignore_ascii_case(name))?;
    let is_from_end = side == 1;
    let offset = match rest {
        [] => return Some(Edge::percent(if is_from_end { 100.0 } else { 0.0 })),
        [one] => offset(one)?,
        _ => return None,
    };
    Some(match offset {
        LengthPercentage::Sum { length, percent } if is_from_end => Edge {
            is_from_end: false,
            offset: LengthPercentage::Sum {
                length: 0.0 - length,
                percent: Some(100.0 - percent.unwrap_or(0.0)),
            },
        },
        offset => Edge {
            is_from_end,
            offset,
        },
    })
}

/// The values one by one, if there are no more than four.
pub(crate) fn up_to_four<'a>(values: &mut Values<'a>) -> Option<Vec<Values<'a>>> {
    let mut found = Vec::new();
    loop {
        values.skip_whitespace();
        if values.is_empty() {
            return Some(found);
        }
        if found.len() == 4 {
            return None;
        }
        found.push(values.take_one()?);
    }
}

fn edge(values: &mut Values<'_>, reader: &Reader, names: [&str; 2]) -> Option<Edge> {
    let values = up_to_four(values).filter(|values| !values.is_empty())?;
    edge_of(&values, reader, names)
}

const ACROSS: [&str; 2] = ["left", "right"];
const DOWN: [&str; 2] = ["top", "bottom"];

pub(crate) fn edge_across(values: &mut Values<'_>, reader: &Reader) -> Option<Edge> {
    // Lines go across, as there is no vertical text yet.
    if eat_word(values, "x-start") {
        return Some(Edge::percent(0.0));
    }
    if eat_word(values, "x-end") {
        return Some(Edge::percent(100.0));
    }
    edge(values, reader, ACROSS)
}

pub(crate) fn edge_down(values: &mut Values<'_>, reader: &Reader) -> Option<Edge> {
    if eat_word(values, "y-start") {
        return Some(Edge::percent(0.0));
    }
    if eat_word(values, "y-end") {
        return Some(Edge::percent(100.0));
    }
    edge(values, reader, DOWN)
}

pub(crate) fn background_size(values: &mut Values<'_>, reader: &Reader) -> Option<BackgroundSize> {
    if eat_word(values, "cover") {
        return Some(BackgroundSize::Cover);
    }
    if eat_word(values, "contain") {
        return Some(BackgroundSize::Contain);
    }
    let one: Read<AutoLength> = |values, reader| {
        let value = values.take_one()?;
        if value.as_word().is_some() {
            auto_length(&mut value.clone(), reader)
        } else {
            positive(&mut value.clone(), reader).map(AutoLength::Length)
        }
    };
    let width = one(values, reader)?;
    let height = optional(values, reader, one).unwrap_or(AutoLength::Auto);
    Some(BackgroundSize::Of(width, height))
}

pub(crate) fn background_repeat(
    values: &mut Values<'_>,
    reader: &Reader,
) -> Option<BackgroundRepeat> {
    if eat_word(values, "repeat-x") {
        return Some(BackgroundRepeat(Tile::Repeat, Tile::None));
    }
    if eat_word(values, "repeat-y") {
        return Some(BackgroundRepeat(Tile::None, Tile::Repeat));
    }
    let across = keyword(values, reader)?;
    let down = optional(values, reader, keyword).unwrap_or(across);
    Some(BackgroundRepeat(across, down))
}

pub(crate) fn image(values: &mut Values<'_>, reader: &Reader) -> Option<Image> {
    if eat_word(values, "none") {
        return Some(Image::None);
    }
    let Value::Function(name, inside) = values.take_one()?.only()? else {
        return None;
    };
    let name = name.to_ascii_lowercase();
    let plain = name.strip_prefix("repeating-");
    let first: Read<GradientShape> = match plain.unwrap_or(&name) {
        "linear-gradient" => linear,
        "radial-gradient" => radial,
        _ => return None,
    };
    let parts = parts(&inside)?;
    let mut rest = &parts[..];
    let mut shape = if name.ends_with("linear-gradient") {
        GradientShape::Linear(180.0)
    } else {
        let middle = Edge::percent(50.0);
        GradientShape::Radial(
            Ending::Ellipse(Extent::FarthestCorner),
            middle.clone(),
            middle,
        )
    };
    if let [one, others @ ..] = rest
        && let Some(found) = whole(one, reader, first)
    {
        shape = found;
        rest = others;
    }
    let mut stops: Vec<Stop> = Vec::new();
    let mut may_be_hint = false;
    for part in rest {
        let mut values = part.clone();
        if let Some(at) = whole(part, reader, length_percentage) {
            // It stands between two colours.
            if !may_be_hint {
                return None;
            }
            stops.push(Stop {
                color: None,
                at: Some(at),
            });
            may_be_hint = false;
            continue;
        }
        // The places can be before the colour or after it.
        let mut at = optional(&mut values, reader, length_percentage);
        let mut second = at
            .as_ref()
            .and_then(|_| optional(&mut values, reader, length_percentage));
        let color = color(&mut values, reader)?;
        if at.is_none() {
            at = optional(&mut values, reader, length_percentage);
            second = at
                .as_ref()
                .and_then(|_| optional(&mut values, reader, length_percentage));
        }
        values.skip_whitespace();
        if !values.is_empty() {
            return None;
        }
        let color = Some(color);
        stops.push(Stop { color, at });
        if second.is_some() {
            stops.push(Stop { color, at: second });
        }
        may_be_hint = true;
    }
    if !may_be_hint {
        return None;
    }
    Some(Image::Gradient(Arc::new(Gradient {
        shape,
        repeats: plain.is_some(),
        stops,
    })))
}

fn linear(values: &mut Values<'_>, reader: &Reader) -> Option<GradientShape> {
    if !eat_word(values, "to") {
        let is_zero = matches!(values.clone().only(),
            Some(Value::Token(TokenKind::Number(number))) if number.value == 0.0);
        if is_zero {
            values.take_one()?;
            return Some(GradientShape::Linear(0.0));
        }
        return angle(values, reader).map(GradientShape::Linear);
    }
    let (mut across, mut down) = (0, 0);
    loop {
        values.skip_whitespace();
        if values.is_empty() {
            break;
        }
        let word = word(values)?.to_ascii_lowercase();
        let (place, value) = match &*word {
            "left" => (&mut across, -1),
            "right" => (&mut across, 1),
            "top" => (&mut down, -1),
            "bottom" => (&mut down, 1),
            _ => return None,
        };
        if *place != 0 {
            return None;
        }
        *place = value;
    }
    (across != 0 || down != 0).then_some(GradientShape::Towards(across, down))
}

fn radial(values: &mut Values<'_>, reader: &Reader) -> Option<GradientShape> {
    let (mut is_circle, mut extent, mut radii) = (None, None, Vec::new());
    let mut center = None;
    let mut is_any = false;
    loop {
        values.skip_whitespace();
        if values.is_empty() {
            break;
        }
        is_any = true;
        if eat_word(values, "at") {
            let all = up_to_four(values)?;
            // Three values are only for backgrounds.
            if all.is_empty() || all.len() == 3 {
                return None;
            }
            let (x, y) = places(&all)?;
            center = Some((edge_of(&x, reader, ACROSS)?, edge_of(&y, reader, DOWN)?));
        } else if is_circle.is_none() && eat_word(values, "circle") {
            is_circle = Some(true);
        } else if is_circle.is_none() && eat_word(values, "ellipse") {
            is_circle = Some(false);
        } else if extent.is_some() || !radii.is_empty() {
            return None;
        } else if let Some(found) = optional(values, reader, keyword) {
            extent = Some(found);
        } else {
            radii.push(positive(values, reader)?);
            radii.extend(optional(values, reader, positive));
        }
    }
    if !is_any {
        return None;
    }
    let extent = extent.unwrap_or(Extent::FarthestCorner);
    let ending = match (&radii[..], is_circle) {
        ([], Some(true)) => Ending::Circle(extent),
        ([], _) => Ending::Ellipse(extent),
        ([one], None | Some(true)) if !one.has_percent() => Ending::Radius(one.resolve(0.0)),
        ([across, down], None | Some(false)) => Ending::Radii(across.clone(), down.clone()),
        _ => return None,
    };
    let middle = || Edge::percent(50.0);
    let (x, y) = center.unwrap_or_else(|| (middle(), middle()));
    Some(GradientShape::Radial(ending, x, y))
}

impl fmt::Display for Radius {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)?;
        if self.0 != self.1 {
            write!(f, " {}", self.1)?;
        }
        Ok(())
    }
}

impl fmt::Display for BackgroundSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cover => f.write_str("cover"),
            Self::Contain => f.write_str("contain"),
            Self::Of(AutoLength::Auto, AutoLength::Auto) => f.write_str("auto"),
            Self::Of(width, height) => write!(f, "{width} {height}"),
        }
    }
}

impl fmt::Display for BackgroundRepeat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self(Tile::Repeat, Tile::None) => f.write_str("repeat-x"),
            Self(Tile::None, Tile::Repeat) => f.write_str("repeat-y"),
            Self(across, down) if across == down => across.fmt(f),
            Self(across, down) => write!(f, "{across} {down}"),
        }
    }
}

impl fmt::Display for Shadows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return f.write_str("none");
        }
        for (index, shadow) in self.0.iter().enumerate() {
            f.write_str(if index == 0 { "" } else { ", " })?;
            shadow.color.fmt(f)?;
            for length in [shadow.x, shadow.y, shadow.blur, shadow.spread] {
                write!(f, " {}px", Decimal(length))?;
            }
            f.write_str(if shadow.is_inset { " inset" } else { "" })?;
        }
        Ok(())
    }
}

impl fmt::Display for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("none"),
            Self::Gradient(gradient) => gradient.fmt(f),
        }
    }
}

impl fmt::Display for Gradient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.repeats { "repeating-" } else { "" })?;
        let mut parts: Vec<String> = Vec::new();
        match &self.shape {
            GradientShape::Linear(angle) => {
                f.write_str("linear")?;
                if *angle != 180.0 {
                    parts.push(format!("{}deg", Decimal(*angle)));
                }
            }
            GradientShape::Towards(across, down) => {
                f.write_str("linear")?;
                let side = |place: i8, [start, end]: [&'static str; 2]| match place {
                    0 => "",
                    ..0 => start,
                    _ => end,
                };
                let words = [side(*across, ACROSS), side(*down, DOWN)];
                if words != ["", "bottom"] {
                    parts.push(format!("to {}", words.join(" ").trim()));
                }
            }
            GradientShape::Radial(ending, x, y) => {
                f.write_str("radial")?;
                let far = Extent::FarthestCorner;
                let mut words = match ending {
                    Ending::Circle(extent) if *extent == far => "circle".to_owned(),
                    Ending::Circle(extent) => format!("circle {extent}"),
                    Ending::Ellipse(extent) if *extent == far => String::new(),
                    Ending::Ellipse(extent) => extent.to_string(),
                    Ending::Radius(radius) => format!("{}px", Decimal(*radius)),
                    Ending::Radii(across, down) => format!("{across} {down}"),
                };
                let middle = Edge::percent(50.0);
                if (x, y) != (&middle, &middle) {
                    words = format!("{words} at {x} {y}");
                }
                if !words.is_empty() {
                    parts.push(words.trim().to_owned());
                }
            }
        }
        parts.extend(self.stops.iter().map(|stop| {
            let color = stop.color.map(|color| color.to_string());
            let at = stop.at.as_ref().map(ToString::to_string);
            [color, at]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        }));
        write!(f, "-gradient({})", parts.join(", "))
    }
}

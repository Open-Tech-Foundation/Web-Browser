//! The values of grids: their tracks, which are rows or columns, their areas, and where
//! items go.

use std::collections::HashMap;
use std::fmt::{self, Display, Write as _};
use std::sync::Arc;

use otf_browser_css::{Bracket, TokenKind, Value, Values};

use super::number::{Decimal, positive};
use super::{LengthPercentage, Reader, eat_word, integer, optional, word};
use crate::declaration::Keyword;

/// A name that a page gives to a line or an area.
pub type Name = Arc<str>;

/// A name as CSS writes it, with what else would mean something escaped.
struct Written<'a>(&'a str);

impl Display for Written<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, c) in self.0.chars().enumerate() {
            let is_first = index == 0 || index == 1 && self.0.starts_with('-');
            if c.is_ascii_digit() && is_first || c.is_ascii_control() {
                write!(f, "\\{:x} ", u32::from(c))?;
            } else {
                let is_plain = c.is_ascii_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii();
                if !is_plain || self.0 == "-" {
                    f.write_char('\\')?;
                }
                f.write_char(c)?;
            }
        }
        Ok(())
    }
}

/// One limit of the size of a track.
#[derive(Clone, Debug, PartialEq)]
pub enum Breadth {
    /// Just this.
    Length(LengthPercentage),
    /// A share of the room that is left. Never the least size.
    Flex(f64),
    /// The least that the items in it fit in.
    MinContent,
    /// What the items in it take if there is room for all of them.
    MaxContent,
    /// As the least, what the items must have; as the most, `MaxContent`, and any room
    /// that is left.
    Auto,
}

impl Display for Breadth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Length(length) => length.fmt(f),
            Self::Flex(share) => write!(f, "{}fr", Decimal(*share)),
            Self::MinContent => f.write_str("min-content"),
            Self::MaxContent => f.write_str("max-content"),
            Self::Auto => f.write_str("auto"),
        }
    }
}

/// How wide a column is, or how high a row.
#[derive(Clone, Debug, PartialEq)]
pub enum TrackSize {
    /// Both limits in one.
    Breadth(Breadth),
    /// `minmax()`: the least, and the most.
    MinMax(Breadth, Breadth),
    /// `fit-content()`: as `auto`, but it does not grow beyond this.
    FitContent(LengthPercentage),
}

impl TrackSize {
    /// Whether it depends on the size of the grid.
    #[must_use]
    pub fn has_percent(&self) -> bool {
        let is_percent =
            |breadth: &Breadth| matches!(breadth, Breadth::Length(length) if length.has_percent());
        match self {
            Self::Breadth(both) => is_percent(both),
            Self::MinMax(least, most) => is_percent(least) || is_percent(most),
            Self::FitContent(length) => length.has_percent(),
        }
    }

    /// Whether one of the limits is a length, so that it can be counted how many fit.
    fn is_fixed(&self) -> bool {
        let is = |breadth: &Breadth| matches!(breadth, Breadth::Length(_));
        match self {
            Self::Breadth(breadth) => is(breadth),
            Self::MinMax(least, most) => is(least) || is(most),
            Self::FitContent(_) => false,
        }
    }
}

impl Display for TrackSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Breadth(breadth) => breadth.fmt(f),
            Self::MinMax(least, most) => write!(f, "minmax({least}, {most})"),
            Self::FitContent(length) => write!(f, "fit-content({length})"),
        }
    }
}

/// How often tracks are repeated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    /// So many times.
    Times(u32),
    /// As often as there is room.
    Fill,
    /// The same, and those without items have no size.
    Fit,
}

/// A part of a list of tracks.
#[derive(Clone, Debug, PartialEq)]
pub enum TrackPart {
    /// The names of the line here.
    Names(Arc<[Name]>),
    /// A track.
    Track(TrackSize),
    /// `repeat()`. There is no other in it.
    Repeat(Repeat, Arc<[TrackPart]>),
}

/// The tracks that a page asks for, with the names of the lines between them.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackList(pub Arc<[TrackPart]>);

impl TrackList {
    /// Whether some are repeated as often as there is room.
    #[must_use]
    pub fn repeats_to_fill(&self) -> bool {
        let is_open =
            |part: &TrackPart| matches!(part, TrackPart::Repeat(Repeat::Fill | Repeat::Fit, _));
        self.0.iter().any(is_open)
    }

    /// `none`.
    pub(crate) fn none() -> Self {
        Self([].into())
    }
}

impl Display for TrackList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return f.write_str("none");
        }
        for (index, part) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_char(' ')?;
            }
            let TrackPart::Repeat(times, parts) = part else {
                one_part(part, f)?;
                continue;
            };
            match times {
                Repeat::Times(times) => write!(f, "repeat({times},")?,
                Repeat::Fill => f.write_str("repeat(auto-fill,")?,
                Repeat::Fit => f.write_str("repeat(auto-fit,")?,
            }
            for part in &**parts {
                f.write_char(' ')?;
                one_part(part, f)?;
            }
            f.write_char(')')?;
        }
        Ok(())
    }
}

/// A part that is not a `repeat()`.
fn one_part(part: &TrackPart, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match part {
        TrackPart::Track(size) => size.fmt(f),
        TrackPart::Names(names) => {
            f.write_char('[')?;
            for (index, name) in names.iter().enumerate() {
                f.write_str(if index > 0 { " " } else { "" })?;
                Written(name).fmt(f)?;
            }
            f.write_char(']')
        }
        TrackPart::Repeat(..) => Ok(()),
    }
}

/// The sizes of the tracks that a page did not ask for. They are used in turn.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoTracks(pub Arc<[TrackSize]>);

impl AutoTracks {
    /// `auto`.
    pub(crate) fn auto() -> Self {
        Self([TrackSize::Breadth(Breadth::Auto)].into())
    }
}

impl Display for AutoTracks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, size) in self.0.iter().enumerate() {
            f.write_str(if index > 0 { " " } else { "" })?;
            size.fmt(f)?;
        }
        Ok(())
    }
}

/// A name that a page may give to a line.
fn name(values: &mut Values<'_>) -> Option<Name> {
    let name = word(values)?;
    let is_other = ["span", "auto", "default"]
        .iter()
        .any(|other| name.eq_ignore_ascii_case(other));
    (!is_other && Keyword::from_word(name).is_none()).then(|| name.into())
}

/// The names of a line, in square brackets. There can be none in them.
fn names(values: &mut Values<'_>) -> Option<Arc<[Name]>> {
    let Value::Block(Bracket::Square, mut inside) = values.take_one()?.only()? else {
        return None;
    };
    let mut names = Vec::new();
    inside.skip_whitespace();
    while !inside.is_empty() {
        names.push(name(&mut inside)?);
        inside.skip_whitespace();
    }
    Some(names.into())
}

fn breadth(values: &mut Values<'_>, reader: &Reader) -> Option<Breadth> {
    let mut one = values.take_one()?;
    if let Some(word) = one.as_word() {
        return [
            ("auto", Breadth::Auto),
            ("min-content", Breadth::MinContent),
            ("max-content", Breadth::MaxContent),
        ]
        .into_iter()
        .find(|(name, _)| word.eq_ignore_ascii_case(name))
        .map(|(_, breadth)| breadth);
    }
    if let Some(Value::Token(TokenKind::Dimension(number, unit))) = one.clone().only()
        && unit.eq_ignore_ascii_case("fr")
    {
        let share = number.value.min(f64::from(f32::MAX));
        return (share >= 0.0).then_some(Breadth::Flex(share));
    }
    positive(&mut one, reader).map(Breadth::Length)
}

pub(crate) fn track_size(values: &mut Values<'_>, reader: &Reader) -> Option<TrackSize> {
    let mut one = values.take_one()?;
    let Some(Value::Function(name, mut inside)) = one.clone().only() else {
        return breadth(&mut one, reader).map(TrackSize::Breadth);
    };
    if name.eq_ignore_ascii_case("fit-content") {
        let length = positive(&mut inside, reader)?;
        inside.skip_whitespace();
        return inside.is_empty().then_some(TrackSize::FitContent(length));
    }
    if !name.eq_ignore_ascii_case("minmax") {
        return breadth(&mut one, reader).map(TrackSize::Breadth);
    }
    let least = breadth(&mut inside, reader)?;
    inside.skip_whitespace();
    if !inside.eat(&TokenKind::Comma) || matches!(least, Breadth::Flex(_)) {
        return None;
    }
    let most = breadth(&mut inside, reader)?;
    inside.skip_whitespace();
    inside.is_empty().then_some(TrackSize::MinMax(least, most))
}

/// Tracks and names, where two names are never beside each other. `repeat` reads what
/// else there can be.
fn track_parts(
    values: &mut Values<'_>,
    reader: &Reader,
    repeat: fn(&mut Values<'_>, &Reader) -> Option<TrackPart>,
) -> Option<Arc<[TrackPart]>> {
    let mut parts = Vec::new();
    let mut has_tracks = false;
    let mut was_names = false;
    values.skip_whitespace();
    while !values.is_empty() {
        if let Some(names) = optional(values, reader, |values, _| names(values)) {
            if was_names {
                return None;
            }
            was_names = true;
            if !names.is_empty() {
                parts.push(TrackPart::Names(names));
            }
        } else {
            has_tracks = true;
            was_names = false;
            parts.push(match optional(values, reader, repeat) {
                Some(repeated) => repeated,
                None => TrackPart::Track(track_size(values, reader)?),
            });
        }
        values.skip_whitespace();
    }
    has_tracks.then(|| parts.into())
}

fn repeat(values: &mut Values<'_>, reader: &Reader) -> Option<TrackPart> {
    let Value::Function(name, mut inside) = values.take_one()?.only()? else {
        return None;
    };
    if !name.eq_ignore_ascii_case("repeat") {
        return None;
    }
    let times = if eat_word(&mut inside, "auto-fill") {
        Repeat::Fill
    } else if eat_word(&mut inside, "auto-fit") {
        Repeat::Fit
    } else {
        Repeat::Times(count(&mut inside, reader)?)
    };
    inside.skip_whitespace();
    if !inside.eat(&TokenKind::Comma) {
        return None;
    }
    let parts = track_parts(&mut inside, reader, |_, _| None)?;
    Some(TrackPart::Repeat(times, parts))
}

/// An integer of at least 1. One that was calculated is brought into range.
fn count(values: &mut Values<'_>, reader: &Reader) -> Option<u32> {
    let is_calculated = matches!(values.clone().take_one()?.only()?, Value::Function(..));
    let count = integer(values, reader)?;
    let count = if is_calculated { count.max(1) } else { count };
    u32::try_from(count).ok().filter(|count| *count > 0)
}

pub(crate) fn track_list(values: &mut Values<'_>, reader: &Reader) -> Option<TrackList> {
    if eat_word(values, "none") {
        return Some(TrackList::none());
    }
    let parts = track_parts(values, reader, repeat)?;
    let is_auto =
        |part: &&TrackPart| matches!(part, TrackPart::Repeat(Repeat::Fill | Repeat::Fit, _));
    let automatic = parts.iter().filter(is_auto).count();
    // How often tracks fit can only be told if all have a length.
    let is_fixed = |part: &TrackPart| match part {
        TrackPart::Track(size) => size.is_fixed(),
        _ => true,
    };
    let all_fixed = || {
        parts.iter().all(|part| match part {
            TrackPart::Repeat(_, parts) => parts.iter().all(is_fixed),
            part => is_fixed(part),
        })
    };
    (automatic == 0 || automatic == 1 && all_fixed()).then_some(TrackList(parts))
}

/// Whether these are tracks without a `repeat()`, as `grid-template` wants them after
/// areas.
pub(crate) fn is_plain_tracks(values: &Values<'_>) -> bool {
    track_parts(&mut values.clone(), &Reader::any(), |_, _| None).is_some()
}

/// Whether this is the names of a line.
pub(crate) fn is_names(values: &Values<'_>) -> bool {
    names(&mut values.clone()).is_some()
}

pub(crate) fn auto_tracks(values: &mut Values<'_>, reader: &Reader) -> Option<AutoTracks> {
    let mut sizes = Vec::new();
    values.skip_whitespace();
    while !values.is_empty() {
        sizes.push(track_size(values, reader)?);
        values.skip_whitespace();
    }
    (!sizes.is_empty()).then(|| AutoTracks(sizes.into()))
}

/// A part of a grid with a name. Lines are counted from 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    /// The name.
    pub name: Name,
    /// The lines above and below it.
    pub rows: (u32, u32),
    /// The lines before and after it.
    pub columns: (u32, u32),
}

/// The areas of a grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Areas {
    /// How many rows are written.
    pub rows: u32,
    /// How many columns.
    pub columns: u32,
    /// Those with a name, in the order of their first cells.
    pub areas: Arc<[Area]>,
    /// Each row, with one space between its cells.
    written: Arc<[Box<str>]>,
}

impl Areas {
    /// `none`.
    pub(crate) fn none() -> Self {
        Self {
            rows: 0,
            columns: 0,
            areas: [].into(),
            written: [].into(),
        }
    }
}

impl Display for Areas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.written.is_empty() {
            return f.write_str("none");
        }
        for (index, row) in self.written.iter().enumerate() {
            f.write_str(if index > 0 { " " } else { "" })?;
            write!(f, "\"{row}\"")?;
        }
        Ok(())
    }
}

/// The cells of a row: names, or `.` for one without.
fn cells(row: &str) -> Option<Vec<&str>> {
    let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii();
    let is_space = |c: char| matches!(c, ' ' | '\t' | '\n');
    let mut rest = row.trim_start_matches(is_space);
    let mut cells = Vec::new();
    while let Some(first) = rest.chars().next() {
        let after = if first == '.' {
            rest.trim_start_matches('.')
        } else {
            rest.trim_start_matches(is_name)
        };
        let cell = rest.strip_suffix(after).filter(|cell| !cell.is_empty())?;
        cells.push(if first == '.' { "." } else { cell });
        rest = after.trim_start_matches(is_space);
    }
    (!cells.is_empty()).then_some(cells)
}

pub(crate) fn areas(values: &mut Values<'_>, _: &Reader) -> Option<Areas> {
    if eat_word(values, "none") {
        return Some(Areas::none());
    }
    let mut written: Vec<Box<str>> = Vec::new();
    let mut areas: Vec<Area> = Vec::new();
    // Where each is among them, and how many cells it has.
    let mut known: HashMap<Name, (usize, u64)> = HashMap::new();
    let mut columns = None;
    let mut row = 0_u32;
    values.skip_whitespace();
    while !values.is_empty() {
        let Value::Token(TokenKind::String(text)) = values.take_one()?.only()? else {
            return None;
        };
        let cells = cells(text)?;
        if *columns.get_or_insert(cells.len()) != cells.len() {
            return None;
        }
        let below = row.checked_add(1)?;
        for (column, cell) in (0_u32..).zip(&cells).filter(|(_, cell)| **cell != ".") {
            let after = column.checked_add(1)?;
            if let Some((index, count)) = known.get_mut(*cell) {
                let area = areas.get_mut(*index)?;
                area.rows.1 = below;
                area.columns.0 = area.columns.0.min(column);
                area.columns.1 = area.columns.1.max(after);
                *count = count.checked_add(1)?;
            } else {
                let name: Name = (*cell).into();
                known.insert(Arc::clone(&name), (areas.len(), 1));
                areas.push(Area {
                    name,
                    rows: (row, below),
                    columns: (column, after),
                });
            }
        }
        written.push(cells.join(" ").into());
        row = below;
        values.skip_whitespace();
    }
    // Each must be one rectangle: then it has as many cells as that.
    let is_full = |area: &Area| {
        let across = u64::from(area.columns.1.abs_diff(area.columns.0));
        let down = u64::from(area.rows.1.abs_diff(area.rows.0));
        let count = known.get(&area.name).map(|(_, count)| *count);
        count == across.checked_mul(down)
    };
    let columns = u32::try_from(columns?).ok()?;
    areas.iter().all(is_full).then(|| Areas {
        rows: row,
        columns,
        areas: areas.into(),
        written: written.into(),
    })
}

/// In which order the cells are filled with items that say no place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoFlow {
    /// Column by column, and not row by row.
    pub is_column: bool,
    /// Whether later items go into gaps that others left.
    pub is_dense: bool,
}

impl AutoFlow {
    /// `row`.
    pub(crate) const ROW: Self = Self {
        is_column: false,
        is_dense: false,
    };
}

impl Display for AutoFlow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match (self.is_column, self.is_dense) {
            (false, false) => "row",
            (false, true) => "dense",
            (true, false) => "column",
            (true, true) => "column dense",
        })
    }
}

pub(crate) fn auto_flow(values: &mut Values<'_>, _: &Reader) -> Option<AutoFlow> {
    let direction = |values: &mut Values<'_>| {
        if eat_word(values, "row") {
            Some(false)
        } else {
            eat_word(values, "column").then_some(true)
        }
    };
    let before = direction(values);
    let is_dense = eat_word(values, "dense");
    let is_column = before.or_else(|| direction(values));
    (is_dense || is_column.is_some()).then_some(AutoFlow {
        is_column: is_column.unwrap_or(false),
        is_dense,
    })
}

/// Where an edge of an item is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GridLine {
    /// Wherever there is room, or one track from the other edge.
    Auto,
    /// The edge of the area of this name, or else the first line with it.
    Named(Name),
    /// The line of this number, from 1, or from the last one if it is negative. With a
    /// name, only lines with that count.
    Line(i32, Option<Name>),
    /// So many lines from the other edge. With a name, only lines with that count.
    Span(u32, Option<Name>),
}

impl Display for GridLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => f.write_str("auto"),
            Self::Named(name) => Written(name).fmt(f),
            Self::Line(number, None) => number.fmt(f),
            Self::Line(number, Some(name)) => write!(f, "{number} {}", Written(name)),
            Self::Span(count, None) => write!(f, "span {count}"),
            Self::Span(1, Some(name)) => write!(f, "span {}", Written(name)),
            Self::Span(count, Some(name)) => write!(f, "span {count} {}", Written(name)),
        }
    }
}

pub(crate) fn grid_line(values: &mut Values<'_>, reader: &Reader) -> Option<GridLine> {
    if eat_word(values, "auto") {
        return Some(GridLine::Auto);
    }
    let span_first = eat_word(values, "span");
    let one_name = |values: &mut Values<'_>| optional(values, reader, |values, _| name(values));
    let mut found = one_name(values);
    let is_calculated = matches!(
        values.clone().take_one().and_then(Values::only),
        Some(Value::Function(..))
    );
    let number = optional(values, reader, integer);
    if found.is_none() {
        found = one_name(values);
    }
    let is_span = span_first || eat_word(values, "span");
    match (is_span, number, found) {
        (_, None, None) => None,
        (true, number, name) => {
            let count = number.unwrap_or(1);
            let count = if is_calculated { count.max(1) } else { count };
            let count = u32::try_from(count).ok().filter(|count| *count > 0)?;
            Some(GridLine::Span(count, name))
        }
        (false, None, Some(name)) => Some(GridLine::Named(name)),
        (false, Some(number), name) => (number != 0).then_some(GridLine::Line(number, name)),
    }
}

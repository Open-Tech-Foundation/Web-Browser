//! Which cells of a grid each item gets: CSS Grid Layout 2 §8.
//!
//! Lines are counted from 0, the first one that the page asked for. Items can add lines
//! before it, which are negative.

use std::collections::HashMap;

use otf_browser_style::AreaStyle;
use otf_browser_style::values::{Areas, GridLine, Name, Repeat, TrackList, TrackPart, TrackSize};

use crate::engine::Cx;

/// How far lines can be from the first one. §5.4 lets us choose, but not less.
pub(crate) const MAX_LINE: i32 = 10_000;

/// From one line to another, which is after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Span {
    pub start: i32,
    pub end: i32,
}

impl Span {
    /// §5.4: what is out of reach is put into the last track there.
    fn limited(self) -> Self {
        let start = self.start.clamp(-MAX_LINE, MAX_LINE.saturating_sub(1));
        let end = self.end.min(MAX_LINE).max(start.saturating_add(1));
        Self { start, end }
    }

    fn at(start: i32, count: i32) -> Self {
        Self {
            start,
            end: start.saturating_add(count),
        }
    }
}

/// The tracks of a grid in one direction that the page asked for.
#[derive(Debug, Default)]
pub(crate) struct Explicit<'a> {
    pub tracks: Vec<&'a TrackSize>,
    /// Those that `auto-fit` made, from the first to the one after the last.
    pub fitted: (usize, usize),
    /// How many there are, with those that only areas need.
    pub count: i32,
    /// The lines with each name, in order.
    names: HashMap<Name, Vec<i32>>,
}

impl<'a> Explicit<'a> {
    /// `times` is how often `auto-fill` and `auto-fit` repeat. Of the areas, `edges` gives
    /// the count of tracks, and the two lines of each.
    pub fn new(
        list: &'a TrackList,
        times: usize,
        areas: &Areas,
        edges: impl Fn(&otf_browser_style::values::Area) -> (u32, u32),
        count: u32,
    ) -> Self {
        let mut all = Self::default();
        for part in &*list.0 {
            match part {
                TrackPart::Repeat(repeat, parts) => {
                    let times = match repeat {
                        Repeat::Times(times) => usize::try_from(*times).unwrap_or(usize::MAX),
                        _ => times,
                    };
                    let from = all.tracks.len();
                    for _ in 0..times {
                        if all.is_full() {
                            break;
                        }
                        parts.iter().for_each(|part| all.add(part));
                    }
                    if *repeat == Repeat::Fit {
                        all.fitted = (from, all.tracks.len());
                    }
                }
                part => all.add(part),
            }
        }
        let line = |line: u32| i32::try_from(line).unwrap_or(MAX_LINE).min(MAX_LINE);
        all.count = i32::try_from(all.tracks.len())
            .unwrap_or(MAX_LINE)
            .max(line(count));
        for area in &*areas.areas {
            let (start, end) = edges(area);
            all.name(format!("{}-start", area.name).into(), line(start));
            all.name(format!("{}-end", area.name).into(), line(end));
        }
        for lines in all.names.values_mut() {
            lines.sort_unstable();
            lines.dedup();
        }
        all
    }

    fn is_full(&self) -> bool {
        i32::try_from(self.tracks.len()).is_ok_and(|count| count >= MAX_LINE)
            || self.tracks.len() > 1_000_000
    }

    fn add(&mut self, part: &'a TrackPart) {
        if self.is_full() {
            return;
        }
        match part {
            TrackPart::Track(size) => self.tracks.push(size),
            TrackPart::Names(names) => {
                let line = i32::try_from(self.tracks.len()).unwrap_or(MAX_LINE);
                for name in &**names {
                    self.name(name.clone(), line);
                }
            }
            TrackPart::Repeat(..) => {}
        }
    }

    fn name(&mut self, name: Name, line: i32) {
        self.names.entry(name).or_default().push(line);
    }

    fn named(&self, name: &str) -> &[i32] {
        self.names.get(name).map_or(&[], |lines| lines)
    }

    /// The line that is so many after `from`, or before it if `forward` is false. Lines
    /// that nobody asked for have every name.
    fn step(&self, from: i32, count: i32, name: Option<&Name>, forward: bool) -> i32 {
        let Some(name) = name else {
            return if forward {
                from.saturating_add(count)
            } else {
                from.saturating_sub(count)
            };
        };
        let lines = self.named(name);
        let nth = usize::try_from(count.saturating_sub(1)).unwrap_or(0);
        let missing = |found: usize| {
            let found = i32::try_from(found).unwrap_or(i32::MAX);
            count.saturating_sub(found)
        };
        if forward {
            let after = lines.partition_point(|line| *line <= from);
            let lines = lines.get(after..).unwrap_or_default();
            let beyond = self.count.max(from).saturating_add(missing(lines.len()));
            lines.get(nth).copied().unwrap_or(beyond)
        } else {
            let before = lines.partition_point(|line| *line < from);
            let lines = lines.get(..before).unwrap_or_default();
            let beyond = from.min(0).saturating_sub(missing(lines.len()));
            lines.iter().rev().nth(nth).copied().unwrap_or(beyond)
        }
    }

    /// The line of an edge, if it says one. `suffix` is what areas add to their names there.
    fn line(&self, edge: &GridLine, suffix: &str) -> Option<i32> {
        let (number, name) = match edge {
            GridLine::Auto | GridLine::Span(..) => return None,
            GridLine::Named(name) => {
                let of_area = self.named(&format!("{name}{suffix}"));
                if let Some(first) = of_area.first() {
                    return Some(*first);
                }
                (1, Some(name))
            }
            GridLine::Line(number, name) => (*number, name.as_ref()),
        };
        Some(if number > 0 {
            // One before the first is where counting begins.
            self.step(-1, number, name, true)
        } else {
            let after = self.count.saturating_add(1);
            self.step(after, number.saturating_neg(), name, false)
        })
    }

    /// §8.3: where an item goes in this direction, or how many tracks it needs.
    pub fn place(&self, start: &GridLine, end: &GridLine) -> Place {
        let count = |span: &u32| i32::try_from(*span).unwrap_or(MAX_LINE).min(MAX_LINE);
        let from = self.line(start, "-start");
        let to = self.line(end, "-end");
        let span = match (from, to) {
            (Some(from), Some(to)) => Span {
                start: from.min(to),
                end: from.max(to),
            },
            (Some(from), None) => Span {
                start: from,
                end: match end {
                    GridLine::Span(span, name) => self.step(from, count(span), name.as_ref(), true),
                    _ => from.saturating_add(1),
                },
            },
            (None, Some(to)) => Span {
                start: match start {
                    GridLine::Span(span, name) => self.step(to, count(span), name.as_ref(), false),
                    _ => to.saturating_sub(1),
                },
                end: to,
            },
            (None, None) => {
                let span = if *start == GridLine::Auto { end } else { start };
                return Place::Auto(match span {
                    GridLine::Span(span, None) => count(span),
                    _ => 1,
                });
            }
        };
        Place::At(span.limited())
    }

    /// §10.1: the lines between which something absolutely positioned is. Edges that say
    /// none, or one that does not exist, have none. `lines` are the first and the last.
    pub fn lines_around(&self, start: &GridLine, end: &GridLine, lines: Span) -> [Option<i32>; 2] {
        let is_open = |edge: &GridLine| matches!(edge, GridLine::Auto);
        let Place::At(span) = self.place(start, end) else {
            return [None, None];
        };
        let exists = |line: i32| (lines.start..=lines.end).contains(&line).then_some(line);
        [
            exists(span.start).filter(|_| !is_open(start)),
            exists(span.end).filter(|_| !is_open(end)),
        ]
    }
}

/// Where an item goes in one direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Place {
    At(Span),
    /// Where there is room for so many tracks.
    Auto(i32),
}

impl Place {
    fn count(self) -> i32 {
        match self {
            Self::At(span) => span.end.saturating_sub(span.start),
            Self::Auto(count) => count,
        }
    }
}

/// Which cells are taken. The *major* direction is the one in which the grid grows: rows,
/// unless `grid-auto-flow` is `column`.
#[derive(Default)]
struct Cells(HashMap<i32, Vec<Span>>);

impl Cells {
    fn take(&mut self, cx: &Cx<'_>, major: Span, minor: Span) {
        for track in major.start..major.end {
            cx.charge(4);
            self.0.entry(track).or_default().push(minor);
        }
    }

    /// Where to go on if something is in the way. If nothing is, there is none.
    fn blocked(&self, cx: &Cx<'_>, major: Span, minor: Span) -> Option<i32> {
        let mut after = None;
        for track in major.start..major.end {
            let taken = self.0.get(&track).map_or(&[][..], |taken| taken);
            cx.charge(taken.len().saturating_add(16));
            let hit = taken
                .iter()
                .filter(|other| other.start < minor.end && minor.start < other.end);
            after = after.max(hit.map(|other| other.end).max());
            if after.is_some() || cx.is_over() {
                break;
            }
        }
        after
    }
}

/// Where all items are, and from which line to which the grid goes.
#[derive(Debug, Default)]
pub(crate) struct Placement {
    /// Rows and columns of each item.
    pub items: Vec<(Span, Span)>,
    pub rows: Span,
    pub columns: Span,
}

/// §8.5: finds a place for each item, in the order in which they are given.
pub(crate) async fn place_all(
    cx: &Cx<'_>,
    items: impl Iterator<Item = &AreaStyle>,
    (rows, columns): (&Explicit<'_>, &Explicit<'_>),
    (is_column, is_dense): (bool, bool),
) -> Placement {
    let places: Vec<(Place, Place)> = items
        .map(|area| {
            let row = rows.place(&area.row_start, &area.row_end);
            let column = columns.place(&area.column_start, &area.column_end);
            if is_column {
                (column, row)
            } else {
                (row, column)
            }
        })
        .collect();
    let (major_count, minor_count) = if is_column {
        (columns.count, rows.count)
    } else {
        (rows.count, columns.count)
    };
    let mut found: Vec<Option<(Span, Span)>> = Vec::with_capacity(places.len());
    let mut cells = Cells::default();
    // The first and the last line that anything says.
    let all_of = |count: i32, spans: &mut dyn Iterator<Item = Place>| {
        let mut all = Span {
            start: 0,
            end: count,
        };
        for place in spans {
            if let Place::At(span) = place {
                all.start = all.start.min(span.start);
                all.end = all.end.max(span.end);
            }
        }
        all
    };
    let mut minor_all = all_of(minor_count, &mut places.iter().map(|(_, minor)| *minor));
    let major_all = all_of(major_count, &mut places.iter().map(|(major, _)| *major));
    for place in &places {
        if let (Place::At(major), Place::At(minor)) = *place {
            cells.take(cx, major, minor);
            found.push(Some((major, minor)));
        } else {
            found.push(None);
        }
    }
    cx.go_on().await;

    // Those that only say the major one go to the first place there, or after each other.
    let mut ends: HashMap<i32, i32> = HashMap::new();
    for (place, found) in places.iter().zip(&mut found) {
        let &(Place::At(major), Place::Auto(count)) = place else {
            continue;
        };
        let first = minor_all.start;
        let from = if is_dense {
            first
        } else {
            ends.get(&major.start).copied().unwrap_or(first)
        };
        let mut minor = Span::at(from, count);
        while let Some(after) = cells.blocked(cx, major, minor) {
            cx.go_on().await;
            minor = Span::at(after, count);
        }
        let minor = minor.limited();
        ends.insert(major.start, minor.end);
        cells.take(cx, major, minor);
        *found = Some((major, minor));
    }

    let taken = found.iter().flatten();
    minor_all.end = taken.fold(minor_all.end, |end, (_, minor)| end.max(minor.end));
    let widest = places.iter().map(|(_, minor)| minor.count()).max();
    let least = minor_all.start.saturating_add(widest.unwrap_or(0));
    minor_all.end = minor_all.end.max(least).min(MAX_LINE);

    let begin = (major_all.start, minor_all.start);
    let mut cursor = begin;
    // Cells are never given back, so that others of the same size need not look before.
    let mut looked: HashMap<(i32, Place), (i32, i32)> = HashMap::new();
    for (&(major, minor), found) in places.iter().zip(&mut found) {
        if found.is_some() {
            continue;
        }
        let key = (major.count(), minor);
        if is_dense {
            cursor = looked.get(&key).copied().unwrap_or(begin);
        }
        let count = major.count();
        let spans = loop {
            cx.go_on().await;
            let major = Span::at(cursor.0, count);
            // There is no more room: it goes over others.
            let is_end = major.end >= MAX_LINE;
            match minor {
                Place::At(minor) => {
                    if minor.start < cursor.1 {
                        cursor = (cursor.0.saturating_add(1), minor.start);
                        continue;
                    }
                    cursor.1 = minor.start;
                    if is_end || cells.blocked(cx, major, minor).is_none() {
                        break (major, minor);
                    }
                    cursor.0 = cursor.0.saturating_add(1);
                }
                Place::Auto(count) => {
                    let minor = Span::at(cursor.1, count);
                    if is_end {
                        break (major, Span::at(minor_all.start, count));
                    }
                    let after = if minor.end > minor_all.end {
                        None
                    } else {
                        let Some(after) = cells.blocked(cx, major, minor) else {
                            break (major, minor);
                        };
                        Some(after)
                    };
                    cursor = match after {
                        Some(after) => (cursor.0, after),
                        None => (cursor.0.saturating_add(1), minor_all.start),
                    };
                }
            }
        };
        let spans = (spans.0.limited(), spans.1.limited());
        if is_dense {
            looked.insert(key, cursor);
        }
        cells.take(cx, spans.0, spans.1);
        *found = Some(spans);
    }

    let mut major_all = major_all;
    let items: Vec<(Span, Span)> = found.into_iter().flatten().collect();
    for (major, _) in &items {
        major_all.end = major_all.end.max(major.end);
    }
    if is_column {
        Placement {
            items: items
                .into_iter()
                .map(|(column, row)| (row, column))
                .collect(),
            rows: minor_all,
            columns: major_all,
        }
    } else {
        Placement {
            items,
            rows: major_all,
            columns: minor_all,
        }
    }
}

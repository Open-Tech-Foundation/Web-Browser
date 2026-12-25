//! Grids: CSS Grid Layout 2.
//!
//! [`grid_place`](crate::grid_place) finds the cells of each item, and
//! [`grid_tracks`](crate::grid_tracks) the sizes of rows and columns. This asks the items
//! what they need for that, and puts them into their areas.
//!
//! Places across are counted from where text begins, and only turned into left at the end.

use std::collections::HashMap;
use std::ops::Range;

use otf_browser_style::values::{
    self, AlignTo, Alignment, AutoTracks, Gap, GridLine, Repeat, Size as Wanted, TrackList,
    TrackPart, TrackSize,
};

use crate::block::{Inner, seen};
use crate::boxes::{Content, LayoutBox};
use crate::engine::{self, Answer, Cx, Room, Widths};
use crate::flex::{Child, Place, Start, is_auto, items_of, part_at};
use crate::grid_place::{Explicit, MAX_LINE, Span, place_all};
use crate::grid_tracks::{self as tracks, Need, Space, Track};
use crate::positioned::{self, Anchor, Area, Waiting};
use crate::sizes::{self, Edges, Height, Ratio, margins};
use crate::{BoxId, Fragment, Length, Placed, Point, Sides, Size};

/// A size that decides how often `auto-fill` repeats.
#[derive(Clone, Copy)]
enum Fill {
    /// All must fit in it.
    Within(Length),
    /// It must be filled.
    AtLeast(Length),
    Unknown,
}

impl Fill {
    fn new(known: Option<Length>, most: Option<Length>, least: Option<Length>) -> Self {
        // The least size wins, as always.
        let most = most.map(|most| most.max(least.unwrap_or_default()));
        let within = known.or(most).map(Self::Within);
        within.or(least.map(Self::AtLeast)).unwrap_or(Self::Unknown)
    }
}

/// §7.2.3.2: how often `auto-fill` and `auto-fit` repeat.
fn repeats(list: &TrackList, gap: Length, fill: Fill, percent_of: Option<Length>) -> usize {
    let (all, is_least) = match fill {
        Fill::Within(all) => (all, false),
        Fill::AtLeast(all) => (all, true),
        Fill::Unknown => return 1,
    };
    let size_of = |parts: &[TrackPart]| {
        let (mut size, mut count) = (0.0, 0.0);
        for part in parts {
            if let TrackPart::Track(track) = part {
                size += Track::new(track, percent_of).definite().to_px();
                count += 1.0;
            }
        }
        (size, count)
    };
    let (mut fixed, mut repeated) = (size_of(&list.0), None);
    for part in &*list.0 {
        match part {
            TrackPart::Repeat(Repeat::Times(times), parts) => {
                let (size, count) = size_of(parts);
                fixed.0 += size * f64::from(*times);
                fixed.1 += count * f64::from(*times);
            }
            TrackPart::Repeat(_, parts) => repeated = Some(size_of(parts)),
            _ => {}
        }
    }
    let Some((size, count)) = repeated else {
        return 1;
    };
    let gap = gap.to_px();
    let rest = all.to_px() + gap - fixed.0 - fixed.1 * gap;
    // Tracks without a size would fit in without end.
    let times = rest / (size + count * gap).max(1.0);
    let times = if is_least {
        times.ceil()
    } else {
        times.floor()
    };
    whole(times.clamp(1.0, f64::from(MAX_LINE)))
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast of a float stops at the end of the range"
)]
fn whole(number: f64) -> usize {
    number as usize
}

fn read_gap(gap: &Gap, all: Option<Length>) -> Length {
    match gap {
        Gap::Normal => Length::ZERO,
        Gap::Length(length) => Length::of(length, all.unwrap_or_default()).or_zero(),
    }
}

/// The rows or the columns of a grid, before they have sizes.
struct Lines<'a> {
    explicit: Explicit<'a>,
    auto: &'a AutoTracks,
    /// The first and the last line.
    all: Span,
    /// Which of `auto-fit` have no items.
    gone: Vec<bool>,
}

impl<'a> Lines<'a> {
    fn new(explicit: Explicit<'a>, auto: &'a AutoTracks, all: Span) -> Self {
        Self {
            explicit,
            auto,
            all,
            gone: Vec::new(),
        }
    }

    /// Which tracks are between two lines.
    fn range(&self, span: Span) -> Range<usize> {
        let index = |line: i32| usize::try_from(line.saturating_sub(self.all.start)).unwrap_or(0);
        index(span.start)..index(span.end)
    }

    /// §7.2.3.2: finds those of `auto-fit` that nothing is in.
    fn collapse(&mut self, taken: impl Iterator<Item = Range<usize>>) {
        let (from, to) = self.explicit.fitted;
        if from == to {
            return;
        }
        let shift = self.range(Span::default()).start;
        let fitted = from.saturating_add(shift)..to.saturating_add(shift);
        let count = self.range(self.all).end;
        self.gone = (0..count).map(|at| fitted.contains(&at)).collect();
        for range in taken {
            self.gone.get_mut(range).unwrap_or_default().fill(false);
        }
    }

    /// The tracks, without what is in them. Percentages are of `all`.
    fn tracks(&self, all: Option<Length>) -> Vec<Track> {
        let explicit = i32::try_from(self.explicit.tracks.len()).unwrap_or(MAX_LINE);
        let auto = &self.auto.0;
        let sizes = (self.all.start..self.all.end)
            .enumerate()
            .map(|(at, line)| {
                if self.gone.get(at).is_some_and(|is_gone| *is_gone) {
                    return Track::gone();
                }
                let own = usize::try_from(line)
                    .ok()
                    .and_then(|line| self.explicit.tracks.get(line).copied());
                let size = own.or_else(|| {
                    // They go round, before the first line too.
                    let after = if line < 0 {
                        line
                    } else {
                        line.saturating_sub(explicit)
                    };
                    let count = i32::try_from(auto.len()).ok()?;
                    let at = after.checked_rem_euclid(count)?;
                    auto.get(usize::try_from(at).ok()?)
                });
                size.map_or_else(Track::gone, |size| Track::new(size, all))
            });
        sizes.collect()
    }

    fn has_percent(&self) -> bool {
        let explicit = self.explicit.tracks.iter().copied();
        explicit
            .chain(self.auto.0.iter())
            .any(TrackSize::has_percent)
    }
}

/// Something that is laid out in the grid.
struct Item<'a> {
    id: BoxId,
    source: &'a LayoutBox,
    rows: Range<usize>,
    columns: Range<usize>,
    justify: Aligned,
    align: Aligned,
    /// Its margins, once it is known how wide its area is.
    margin: Sides,
    answer: Option<Answer>,
}

/// Where an item goes in its area in one direction.
#[derive(Clone, Copy)]
struct Aligned {
    place: Place,
    start: Start,
    /// Whether it is as large as the area.
    stretches: bool,
    /// Whether its style says so, and not only nothing else.
    is_asked: bool,
}

impl Aligned {
    fn new(own: Alignment, around: Alignment, is_other_way: bool, is_rtl: bool) -> Self {
        let Alignment { to, overflowing } = if own.to == AlignTo::Auto { around } else { own };
        let is_reverse = match to {
            AlignTo::SelfStart | AlignTo::SelfEnd => is_other_way,
            // These are real sides.
            AlignTo::Left | AlignTo::Right => is_rtl,
            _ => false,
        };
        Self {
            place: Place::new(to, is_reverse),
            start: Start::new(overflowing, false),
            stretches: to == AlignTo::Stretch,
            is_asked: to == AlignTo::Stretch,
        }
    }

    fn is_normal(own: Alignment, around: Alignment) -> bool {
        let to = if own.to == AlignTo::Auto {
            around.to
        } else {
            own.to
        };
        matches!(to, AlignTo::Normal | AlignTo::Auto)
    }
}

impl<'a> Item<'a> {
    fn new(
        source: &LayoutBox,
        (id, child): Child<'a>,
        rows: Range<usize>,
        columns: Range<usize>,
    ) -> Self {
        let (own, around) = (&child.style.flex, &source.style.flex);
        let boxes = &child.style.boxes;
        let (is_rtl, is_own_rtl) = (source.is_rtl(), child.is_rtl());
        let is_replaced = matches!(child.content, Content::Replaced(_));
        let is_other = is_rtl != is_own_rtl;
        let mut justify = Aligned::new(own.justify_self, around.justify_items, is_other, is_rtl);
        let mut align = Aligned::new(own.align_self, around.align_items, false, false);
        // §6.2: `normal` lets a box with a size or a ratio of its own have that. One that is
        // no image is still as wide as it can be, like any block.
        justify.stretches |=
            !is_replaced && Aligned::is_normal(own.justify_self, around.justify_items);
        align.stretches |= !is_replaced
            && Ratio::new(boxes).is_none()
            && Aligned::is_normal(own.align_self, around.align_items);
        let has_auto_across = is_auto(&boxes.margin_left) || is_auto(&boxes.margin_right);
        let has_auto_down = is_auto(&boxes.margin_top) || is_auto(&boxes.margin_bottom);
        justify.stretches &= boxes.width == Wanted::Auto && !has_auto_across;
        align.stretches &= boxes.height == Wanted::Auto && !has_auto_down;
        // Nothing stands on lines of text that are across.
        if matches!(justify.place, Place::Baseline) {
            justify.place = Place::First;
        }
        if matches!(justify.place, Place::LastBaseline) {
            justify.place = Place::Last;
        }
        if has_auto_down && matches!(align.place, Place::Baseline | Place::LastBaseline) {
            align.place = Place::First;
        }
        Self {
            id,
            source: child,
            rows,
            columns,
            justify,
            align,
            margin: Sides::default(),
            answer: None,
        }
    }

    /// The height of its area, if all its rows have that whatever is in them.
    fn fixed_height(&self, rows: &[Track], gap: Length) -> Option<Length> {
        tracks::fixed_total(rows.get(self.rows.clone())?, gap)
    }

    /// Whether how wide it is may depend on the height of its area.
    fn follows_height(&self) -> bool {
        self.align.stretches || self.source.uses_height_around()
    }

    /// Which row it shares a line of text with others in, and whether that is its last one.
    fn baseline_group(&self) -> Option<(usize, bool)> {
        match self.align.place {
            Place::Baseline => Some((self.rows.start, false)),
            Place::LastBaseline => Some((self.rows.end.saturating_sub(1), true)),
            _ => None,
        }
    }

    /// Aligns it as it would be if nothing had lines of text.
    fn leave_baseline(&mut self) {
        self.align.place = match self.align.place {
            Place::Baseline => Place::First,
            Place::LastBaseline => Place::Last,
            place => place,
        };
    }

    /// How far that line is from its outer edge: the upper one, or else the lower one.
    fn baseline(&self) -> Length {
        let Some(answer) = &self.answer else {
            return Length::ZERO;
        };
        let height = answer.fragment.size.height;
        let (first, last) = answer.fragment.baselines.unwrap_or((height, height));
        if self.align.place == Place::LastBaseline {
            height - last + self.margin.bottom
        } else {
            first + self.margin.top
        }
    }

    /// §12.5: how much width it needs. `height` is that of its area, if it is known.
    async fn across(
        &self,
        cx: &Cx<'_>,
        columns: &[Track],
        (gap, space): (Length, Space),
        height: Option<Length>,
    ) -> Need {
        let mut need = Need {
            tracks: self.columns.clone(),
            least: Length::ZERO,
            min_content: Length::ZERO,
            max_content: Length::ZERO,
        };
        let own = columns.get(self.columns.clone()).unwrap_or_default();
        if !tracks::asks(own, space) {
            return need;
        }
        let boxes = &self.source.style.boxes;
        // Percentages are of nothing yet.
        let edges = Edges::new(self.source, Length::ZERO);
        let margin = margins(boxes, Length::ZERO);
        let mut room = Room {
            around_height: height,
            ..Room::default()
        };
        if let Some(height) = height.filter(|_| self.align.stretches) {
            let fill = height - margin.down();
            room.decided_height = Some(sizes::filling_down(boxes, &room, &edges, fill));
        }
        let Widths { least, most } =
            sizes::widths_in(cx, self.id, self.source, &room, &edges).await;
        (need.min_content, need.max_content) = (least, most);
        need.least = if is_open(&boxes.width) {
            let content = least - margin.across();
            let content = Widths {
                least: content,
                most: most - margin.across(),
            };
            let least = match &boxes.min_width {
                Wanted::Auto if sizes::scrolls(boxes.overflow_x) => None,
                Wanted::Auto => automatic_least(own, gap, content.least, margin.across()),
                size if is_open(size) => None,
                size => sizes::width_of(size, content, boxes, &room, &edges),
            };
            least.unwrap_or_default().max(edges.across()) + margin.across()
        } else {
            least
        };
        need
    }

    /// The same for the height, now that it was laid out as if its area had none.
    fn down(&self, rows: &[Track], gap: Length) -> Need {
        let own = rows.get(self.rows.clone()).unwrap_or_default();
        let boxes = &self.source.style.boxes;
        let height =
            (self.answer.as_ref()).map_or(Length::ZERO, |answer| answer.fragment.size.height);
        let margin = self.margin.down();
        let least = if is_open(&boxes.height) {
            let edges = self.answer.as_ref().map_or(Length::ZERO, |answer| {
                answer.fragment.border.down() + answer.fragment.padding.down()
            });
            let least = match &boxes.min_height {
                Wanted::Auto if sizes::scrolls(boxes.overflow_y) => None,
                Wanted::Auto => automatic_least(own, gap, height, margin),
                size if is_open(size) => None,
                Wanted::Length(length) => {
                    let length = Length::of(length, Length::ZERO);
                    Some(sizes::outer(length, boxes.sizing, edges))
                }
                _ => Some(height),
            };
            least.unwrap_or_default().max(edges)
        } else {
            height
        };
        Need {
            tracks: self.rows.clone(),
            least: least + margin,
            min_content: height + margin,
            max_content: height + margin,
        }
    }

    /// Lays it out in an area. Its height is only given once it is known.
    async fn lay_out(&self, cx: &Cx<'_>, width: Length, height: Option<Length>) -> Answer {
        let boxes = &self.source.style.boxes;
        let edges = Edges::new(self.source, width);
        let mut room = Room {
            width: width - self.margin.across(),
            around_width: width,
            around_height: height,
            fits: !self.justify.stretches,
            ..Room::default()
        };
        if self.justify.stretches && self.justify.is_asked {
            let width = sizes::filling(cx, self.id, self.source, &room, &edges).await;
            room.decided_width = Some(width);
        }
        if let Some(height) = height {
            let fill = height - self.margin.down();
            room.fill_height = Some(fill);
            if self.align.stretches {
                room.decided_height = Some(sizes::filling_down(boxes, &room, &edges, fill));
            }
        }
        engine::lay_out(cx, self.id, room).await
    }
}

/// Whether a size counts as `auto` as long as the area is not known.
fn is_open(size: &Wanted) -> bool {
    match size {
        Wanted::Auto | Wanted::Stretch => true,
        Wanted::Length(length) => length.has_percent(),
        _ => false,
    }
}

/// §6.6: the size with borders that `min-width: auto` stands for. There is none if the
/// tracks do not care for it.
fn automatic_least(own: &[Track], gap: Length, content: Length, margin: Length) -> Option<Length> {
    let counts = own.iter().any(Track::has_auto_least)
        && (own.len() == 1 || !own.iter().any(Track::is_flexible));
    let most = tracks::most_total(own, gap).map_or(Length::MAX, |most| most - margin);
    counts.then(|| content.min(most))
}

/// The items, with the rows and columns that they are in.
struct Grid<'a> {
    rows: Lines<'a>,
    columns: Lines<'a>,
    items: Vec<Item<'a>>,
    positioned: Vec<Child<'a>>,
}

impl<'a> Grid<'a> {
    async fn new(cx: &Cx<'a>, source: &'a LayoutBox, rows: usize, columns: usize) -> Self {
        let style = &source.style.grid;
        let areas = &style.areas;
        let explicit =
            |list: &'a TrackList, times, edges: fn(&values::Area) -> (u32, u32), count| {
                Explicit::new(list, times, areas, edges, count)
            };
        let rows = explicit(&style.rows, rows, |area| area.rows, areas.rows);
        let columns = explicit(&style.columns, columns, |area| area.columns, areas.columns);
        cx.charge(rows.tracks.len().saturating_add(columns.tracks.len()));
        cx.go_on().await;
        let (children, positioned) = items_of(cx, source);
        let flow = (style.auto_flow.is_column, style.auto_flow.is_dense);
        let places = children.iter().map(|(_, child)| &*child.style.area);
        let placement = place_all(cx, places, (&rows, &columns), flow).await;
        let mut rows = Lines::new(rows, &style.auto_rows, placement.rows);
        let mut columns = Lines::new(columns, &style.auto_columns, placement.columns);
        let items: Vec<Item<'_>> = (children.into_iter().zip(placement.items))
            .map(|(child, (row, column))| {
                Item::new(source, child, rows.range(row), columns.range(column))
            })
            .collect();
        rows.collapse(items.iter().map(|item| item.rows.clone()));
        columns.collapse(items.iter().map(|item| item.columns.clone()));
        // Each step of the sizing goes through all tracks, and those of each item.
        let spans = items.iter().fold(0_usize, |all, item| {
            all.saturating_add(item.rows.len())
                .saturating_add(item.columns.len())
        });
        let all = rows
            .range(rows.all)
            .end
            .saturating_add(columns.range(columns.all).end);
        cx.charge(spans.saturating_add(all).saturating_mul(16));
        cx.go_on().await;
        Self {
            rows,
            columns,
            items,
            positioned,
        }
    }

    /// What all items need across. `rows` are as far as they are known.
    async fn across(
        &self,
        cx: &Cx<'_>,
        columns: &[Track],
        (gap, space): (Length, Space),
        heights: impl Fn(&Item<'_>) -> Option<Length>,
    ) -> Vec<Need> {
        let mut needs = Vec::with_capacity(self.items.len());
        for item in &self.items {
            let height = heights(item);
            needs.push(item.across(cx, columns, (gap, space), height).await);
        }
        needs
    }

    /// Lays all items out in their columns, as if the rows had no height yet, and gives
    /// what they need down.
    async fn down(
        &mut self,
        cx: &Cx<'_>,
        columns: &[Track],
        rows: &[Track],
        (gap, space): (Length, Space),
    ) -> Vec<Need> {
        for item in &mut self.items {
            // §11.4: one whose height follows from a row that follows from it stands on no
            // line of text.
            if item.source.uses_height_around() && item.fixed_height(rows, gap).is_none() {
                let own = rows.get(item.rows.clone()).unwrap_or_default();
                if tracks::asks(own, space) {
                    item.leave_baseline();
                }
            }
            let (from, to) = tracks::area(columns, &item.columns);
            let width = to - from;
            item.margin = margins(&item.source.style.boxes, width);
            // Nobody asks how high it is.
            if item.fixed_height(rows, gap).is_some() && item.baseline_group().is_none() {
                item.answer = None;
                continue;
            }
            item.answer = Some(item.lay_out(cx, width, None).await);
        }
        let lines = self.baselines();
        let needs = self.items.iter().map(|item| {
            let mut need = item.down(rows, gap);
            let more = lines.shift(item);
            need.least += more;
            need.min_content += more;
            need.max_content += more;
            need
        });
        needs.collect()
    }

    /// The lines of text that items share.
    fn baselines(&self) -> Shared {
        let mut shared = Shared::default();
        for item in &self.items {
            if let Some(group) = item.baseline_group() {
                let own = item.baseline();
                let most = shared.0.entry(group).or_insert(own);
                *most = (*most).max(own);
            }
        }
        shared
    }

    /// §11.6: its first and its last line of text, once all items are at their places.
    fn own_baselines(&self, tops: &[Length]) -> Option<(Length, Length)> {
        let row = self.items.iter().map(|item| item.rows.start).min()?;
        let last_row = self.items.iter().map(|item| item.rows.end).max()?;
        let pick = |is_last: bool| {
            let in_row = |item: &Item<'_>| {
                if is_last {
                    item.rows.end == last_row
                } else {
                    item.rows.start == row
                }
            };
            let items = self.items.iter().zip(tops).filter(|(item, _)| in_row(item));
            // One that shares its line goes before the others.
            let key = |item: &Item<'_>| {
                let line = if is_last {
                    last_row.saturating_sub(1)
                } else {
                    row
                };
                let shares = item.baseline_group().is_some_and(|(of, _)| of == line);
                let (row, column) = (item.rows.start, item.columns.start);
                (shares, row, column)
            };
            let found = if is_last {
                items.max_by_key(|(item, _)| key(item))
            } else {
                items.min_by_key(|(item, _)| {
                    let (shares, row, column) = key(item);
                    (!shares, row, column)
                })
            };
            let (item, top) = found?;
            let fragment = &item.answer.as_ref()?.fragment;
            let height = fragment.size.height;
            let (first, last) = fragment.baselines.unwrap_or((height, height));
            Some(*top + if is_last { last } else { first })
        };
        Some((pick(false)?, pick(true)?))
    }
}

/// How far the lines that items share are from the edges of their rows.
#[derive(Default)]
struct Shared(HashMap<(usize, bool), Length>);

impl Shared {
    /// How far an item is moved to stand on its line.
    fn shift(&self, item: &Item<'_>) -> Length {
        let line = item.baseline_group().and_then(|group| self.0.get(&group));
        line.map_or(Length::ZERO, |line| *line - item.baseline())
    }
}

/// Lays out a grid.
pub(crate) async fn lay_out(cx: &Cx<'_>, id: BoxId, room: Room) -> Answer {
    let Some(source) = cx.boxes.get(id) else {
        return Answer::new(Fragment::new(id, Size::default()), None);
    };
    let edges = Edges::new(source, room.around_width);
    let width = sizes::width(cx, id, source, &room, &edges).await;
    let boxes = &source.style.boxes;
    let height = Height::new(boxes, &room, &edges, width);
    let is_decided = room.decided_height.is_some();
    // The height of the content, given what is in it.
    let height_for = |content: Length| {
        let with_edges = content + edges.down();
        (height.with(with_edges, is_decided) - edges.down()).or_zero()
    };
    let known = height
        .definite
        .map(|height| (height - edges.down()).or_zero());
    let inner = Inner {
        awaits_height: false,
        left: edges.left(),
        width: (width - edges.across()).or_zero(),
        height: known.filter(|_| !room.is_open),
        keeps_margins: (true, true),
        direction: source.style.direction.direction,
    };
    // Without a height, the rows are as high as they need, within its limits.
    let known = known.filter(|_| !height.needs_content());
    let least = height_for(Length::ZERO);
    let most = (height.for_lines() - edges.down()).or_zero();
    let down_space = match known {
        Some(height) => Space::Known(height),
        None => Space::Open { least, most },
    };

    let (style, flex) = (&source.style.grid, &source.style.flex);
    let gap = read_gap(&flex.column_gap, Some(inner.width));
    let mut row_gap = read_gap(&flex.row_gap, known);
    let has_most = height.for_lines() < Length::MAX;
    let has_least = least > Length::ZERO;
    let fill = Fill::new(known, has_most.then_some(most), has_least.then_some(least));
    let mut grid = Grid::new(
        cx,
        source,
        repeats(&style.rows, row_gap, fill, known),
        repeats(
            &style.columns,
            gap,
            Fill::Within(inner.width),
            Some(inner.width),
        ),
    )
    .await;

    let is_rtl = source.is_rtl();
    let justify = content_place(flex.justify_content, is_rtl);
    let align = content_place(flex.align_content, false);
    let across_space = Space::Known(inner.width);
    let mut rows = grid.rows.tracks(known);
    let mut columns = grid.columns.tracks(Some(inner.width));
    let mut needs = {
        let height = |item: &Item<'_>| item.fixed_height(&rows, row_gap);
        grid.across(cx, &columns, (gap, across_space), height).await
    };
    // §12.1: the columns once more if the height of the rows changes what items need.
    let mut is_first = true;
    let mut content;
    loop {
        tracks::size(&mut columns, &needs, gap, across_space, justify.stretches);
        let at = justify.spread(&columns, gap, inner.width);
        tracks::line_up(&mut columns, gap, at);
        let down = grid.down(cx, &columns, &rows, (row_gap, down_space)).await;
        tracks::size(&mut rows, &down, row_gap, down_space, align.stretches);
        content = tracks::total(&rows, row_gap);
        let all = height_for(content);
        let has_percent = grid.rows.has_percent()
            || matches!(&flex.row_gap, Gap::Length(length) if length.has_percent());
        if known.is_none() && has_percent {
            // They are of the height that came out without them.
            row_gap = read_gap(&flex.row_gap, Some(all));
            rows = grid.rows.tracks(Some(all));
            let down = grid.down(cx, &columns, &rows, (row_gap, down_space)).await;
            tracks::size(
                &mut rows,
                &down,
                row_gap,
                Space::Known(all),
                align.stretches,
            );
        }
        let at = align.spread(&rows, row_gap, all);
        tracks::line_up(&mut rows, row_gap, at);
        let is_known = |item: &Item<'_>| {
            let fixed = grid.rows.tracks(known);
            item.fixed_height(&fixed, row_gap).is_some()
        };
        if !std::mem::take(&mut is_first)
            || !grid.items.iter().any(Item::follows_height)
            || known.is_some() && grid.items.iter().all(is_known)
        {
            break;
        }
        let fresh = grid.columns.tracks(Some(inner.width));
        let again = {
            let height = |item: &Item<'_>| {
                let (from, to) = tracks::area(&rows, &item.rows);
                item.follows_height().then_some(to - from)
            };
            grid.across(cx, &fresh, (gap, across_space), height).await
        };
        if again == needs {
            break;
        }
        needs = again;
        columns = fresh;
        row_gap = read_gap(&flex.row_gap, known);
        rows = grid.rows.tracks(known);
    }
    let all = Size {
        width: inner.width,
        height: height_for(content),
    };

    for item in &mut grid.items {
        let (left, right) = tracks::area(&columns, &item.columns);
        let (top, bottom) = tracks::area(&rows, &item.rows);
        item.answer = Some(item.lay_out(cx, right - left, Some(bottom - top)).await);
    }
    let shared = grid.baselines();
    let mut fragment = Fragment::new(
        id,
        Size {
            width,
            height: all.height + edges.down(),
        },
    );
    // What is absolutely positioned refers to some of the lines, wherever in the grid it is.
    let (grid_rows, grid_columns) = (&grid.rows, &grid.columns);
    let area_of = |child: &LayoutBox, is_child: bool| {
        let area = &child.style.area;
        let (start, finish) = (&area.column_start, &area.column_end);
        let [mut left, mut right] = grid_columns.edges(&columns, start, finish);
        if is_rtl {
            let flip = |edge: Option<Length>| edge.map(|edge| all.width - edge);
            (left, right) = (flip(right), flip(left));
        }
        let [top, bottom] = grid_rows.edges(&rows, &area.row_start, &area.row_end);
        let across = |edge: Option<Length>| edge.map(|edge| edges.left() + edge);
        let down = |edge: Option<Length>| edge.map(|edge| edges.top() + edge);
        let edges = [down(top), across(right), down(bottom), across(left)];
        Some(Area { edges, is_child })
    };
    let mut waiting = Vec::new();
    // §5.3: the grid counts in what can be scrolled to, whether something is in it or not.
    let extent = |tracks: &[Track]| tracks::area(tracks, &(0..tracks.len()));
    let (grid_top, grid_bottom) = extent(&rows);
    let mut grid_sides = extent(&columns);
    if is_rtl {
        grid_sides = (all.width - grid_sides.1, all.width - grid_sides.0);
    }
    let mut end = edges.top() + grid_bottom.or_zero();
    let mut tops = Vec::with_capacity(grid.items.len());
    for item in &mut grid.items {
        let shift = shared.shift(item);
        let (left, right) = tracks::area(&columns, &item.columns);
        let (top, bottom) = tracks::area(&rows, &item.rows);
        let Some(answer) = &item.answer else {
            continue;
        };
        let size = answer.fragment.size;
        let boxes = &item.source.style.boxes;
        let rest = right - left - size.width - item.margin.across();
        let (mut start, mut finish) = (item.margin.left, item.margin.right);
        let mut autos = (is_auto(&boxes.margin_left), is_auto(&boxes.margin_right));
        if is_rtl {
            std::mem::swap(&mut start, &mut finish);
            autos = (autos.1, autos.0);
        }
        let across = in_area(item.justify, rest, autos, (&mut start, &mut finish));
        if is_rtl {
            std::mem::swap(&mut start, &mut finish);
        }
        (item.margin.left, item.margin.right) = (start, finish);
        let rest = bottom - top - size.height - item.margin.down();
        let autos = (is_auto(&boxes.margin_top), is_auto(&boxes.margin_bottom));
        let (mut start, mut finish) = (item.margin.top, item.margin.bottom);
        let down = match item.align.place {
            Place::Baseline => shift,
            Place::LastBaseline => rest - shift,
            _ => in_area(item.align, rest, autos, (&mut start, &mut finish)),
        };
        (item.margin.top, item.margin.bottom) = (start, finish);
        let mut x = left + across;
        if is_rtl {
            x = all.width - x - size.width - item.margin.across();
        }
        let place = Point {
            x: edges.left() + x + item.margin.left,
            y: edges.top() + top + down + item.margin.top,
        };
        tops.push(place.y);
        end = end.max(place.y + size.height + item.margin.bottom);
        let area = Inner {
            awaits_height: false,
            left: edges.left(),
            width: right - left,
            height: Some(bottom - top),
            keeps_margins: (true, true),
            direction: inner.direction,
        };
        let moved = positioned::moved(cx, item.source, &area);
        let at = Point {
            x: place.x + moved.x,
            y: place.y + moved.y,
        };
        cx.charge(answer.waiting.len());
        let inside = answer.waiting.iter();
        waiting.extend(inside.map(|waiting| {
            let mut waiting = waiting.seen_from(at, item.source);
            waiting.area = (cx.boxes.get(waiting.id)).and_then(|child| area_of(child, false));
            waiting
        }));
        fragment.children.push(Placed {
            at,
            margin: item.margin,
            fragment: answer.fragment.clone(),
        });
    }
    let baselines = grid.own_baselines(&tops);

    for &(id, child) in &grid.positioned {
        let item = Item::new(source, (id, child), 0..0, 0..0);
        let part = |aligned: Aligned, flips| match aligned.place {
            // There are no other lines of text to stand on.
            Place::Baseline => part_at(Place::First, flips),
            place => part_at(place, flips),
        };
        let part = (part(item.justify, is_rtl), part(item.align, false));
        let place = |part: Anchor, all: Length| match part {
            Anchor::Start => Length::ZERO,
            Anchor::Center => all.half(),
            Anchor::End => all,
        };
        let at = Point {
            x: edges.left() + place(part.0, all.width),
            y: edges.top() + place(part.1, all.height),
        };
        let mut one = Waiting::new(id, child, at, part);
        one.area = area_of(child, true);
        waiting.push(one);
    }

    fragment.baselines = seen(source, baselines, fragment.size.height);
    fragment.border = edges.border;
    fragment.padding = edges.padding;
    let follows = Sides {
        top: edges.top() + grid_top,
        right: edges.left() + grid_sides.1,
        bottom: end,
        left: edges.left() + grid_sides.0,
    };
    let waiting = positioned::complete(
        cx,
        source,
        (&edges, &inner),
        &mut fragment,
        waiting,
        (follows, end),
    )
    .await;
    Answer {
        waiting: waiting.into(),
        content: content + edges.down(),
        ..Answer::new(fragment, Some(room.margins.length()))
    }
}

impl Lines<'_> {
    /// §10.1: the edges of the area of something absolutely positioned, as far as it has any.
    fn edges(&self, tracks: &[Track], start: &GridLine, end: &GridLine) -> [Option<Length>; 2] {
        let [start, end] = self.explicit.lines_around(start, end, self.all);
        let at = |line: i32| {
            self.range(Span {
                start: line,
                end: line,
            })
            .start
        };
        let before = |line: i32| {
            let track = tracks.get(at(line).checked_sub(1)?)?;
            Some(track.start + track.size)
        };
        let after = |line: i32| Some(tracks.get(at(line))?.start);
        [
            start.and_then(|line| after(line).or_else(|| before(line))),
            end.and_then(|line| before(line).or_else(|| after(line))),
        ]
    }
}

/// `justify-content` or `align-content`.
struct ContentPlace {
    place: Place,
    start: Start,
    /// Whether `auto` tracks take what is left.
    stretches: bool,
}

fn content_place(alignment: Alignment, is_rtl: bool) -> ContentPlace {
    let Alignment { to, overflowing } = alignment;
    let is_reverse = is_rtl && matches!(to, AlignTo::Left | AlignTo::Right);
    let place = match Place::new(to, is_reverse) {
        Place::Baseline => Place::First,
        Place::LastBaseline => Place::Last,
        place => place,
    };
    ContentPlace {
        place,
        start: Start::new(overflowing, false),
        stretches: place == Place::Stretch,
    }
}

impl ContentPlace {
    /// Where the first track goes, and what is added to each gap.
    fn spread(&self, tracks: &[Track], gap: Length, all: Length) -> (Length, Length) {
        let rest = all - tracks::total(tracks, gap);
        self.place.spread(rest, tracks::count(tracks), self.start)
    }
}

/// How far an item is from the beginning of its area, in which it leaves `rest`. Margins
/// that are `auto` get that.
fn in_area(
    aligned: Aligned,
    rest: Length,
    autos: (bool, bool),
    (start, end): (&mut Length, &mut Length),
) -> Length {
    if !autos.0 && !autos.1 {
        return aligned.place.spread(rest, 1, aligned.start).0;
    }
    let rest = rest.or_zero();
    match autos {
        (true, true) => {
            *start += rest.half();
            *end += rest - rest.half();
        }
        (true, false) => *start += rest,
        _ => *end += rest,
    }
    Length::ZERO
}

/// How wide the columns are together, as narrow and as wide as they can be: §5.2. `height`
/// is that of the content of the grid, and `around` the width that percentages are of, if
/// they are known.
pub(crate) async fn widths_inside(
    cx: &Cx<'_>,
    id: BoxId,
    (height, around): (Option<Length>, Option<Length>),
) -> Widths {
    let Some(source) = cx.boxes.get(id) else {
        return Widths::default();
    };
    let (style, flex) = (&source.style.grid, &source.style.flex);
    let boxes = &source.style.boxes;
    let edges = Edges::new(source, around.unwrap_or_default());
    let room = Room {
        around_width: around.unwrap_or_default(),
        ..Room::default()
    };
    let limit = |size: &Wanted, is_across: bool| {
        let is_known = is_across && around.is_some();
        let (size, edges) = match size {
            Wanted::Length(length) if length.has_percent() && !is_known => return None,
            Wanted::Length(_) if is_across => {
                let all = sizes::width_of(size, Widths::default(), boxes, &room, &edges)?;
                (all, edges.across())
            }
            Wanted::Length(_) => (sizes::height_of(size, boxes, &room, &edges)?, edges.down()),
            _ => return None,
        };
        Some((size - edges).or_zero())
    };
    let gap = read_gap(&flex.column_gap, None);
    let row_gap = read_gap(&flex.row_gap, height);
    // Limits of the height count here through the ratio.
    let (least, most) = sizes::limits_from_height(boxes, &room, &edges);
    let least = (least > edges.across()).then(|| least - edges.across());
    let most = (most < Length::MAX).then(|| (most - edges.across()).or_zero());
    let across = Fill::new(
        limit(&boxes.width, true),
        [limit(&boxes.max_width, true), most]
            .into_iter()
            .flatten()
            .min(),
        limit(&boxes.min_width, true).max(least),
    );
    let down = Fill::new(
        height,
        limit(&boxes.max_height, false),
        limit(&boxes.min_height, false),
    );
    let mut grid = Grid::new(
        cx,
        source,
        repeats(&style.rows, row_gap, down, height),
        repeats(&style.columns, gap, across, None),
    )
    .await;
    let rows = grid.rows.tracks(height);
    // §12.1: as in the layout, the columns once more if the height of the rows matters.
    let is_open = |item: &Item<'_>| {
        item.source.uses_height_around() && item.fixed_height(&rows, row_gap).is_none()
    };
    let has_open = grid.items.iter().any(is_open);
    let down_space = match height {
        Some(height) => Space::Known(height),
        None => Space::Open {
            least: limit(&boxes.min_height, false).unwrap_or_default(),
            most: limit(&boxes.max_height, false).unwrap_or(Length::MAX),
        },
    };
    let stretches = content_place(flex.align_content, false).stretches;
    let mut widths = [Length::ZERO; 2];
    for (width, space) in widths.iter_mut().zip([Space::Least, Space::Most]) {
        let mut columns = grid.columns.tracks(None);
        let fixed = |item: &Item<'_>| item.fixed_height(&rows, row_gap);
        let needs = grid.across(cx, &columns, (gap, space), fixed).await;
        tracks::size(&mut columns, &needs, gap, space, false);
        if has_open {
            tracks::line_up(&mut columns, gap, Default::default());
            let mut rows = rows.clone();
            let down = grid.down(cx, &columns, &rows, (row_gap, down_space)).await;
            tracks::size(&mut rows, &down, row_gap, down_space, stretches);
            tracks::line_up(&mut rows, row_gap, Default::default());
            let height = |item: &Item<'_>| {
                let (from, to) = tracks::area(&rows, &item.rows);
                Some(to - from)
            };
            columns = grid.columns.tracks(None);
            let needs = grid.across(cx, &columns, (gap, space), height).await;
            tracks::size(&mut columns, &needs, gap, space, false);
        }
        *width = tracks::total(&columns, gap);
    }
    let [least, most] = widths;
    Widths {
        least,
        most: most.max(least),
    }
}

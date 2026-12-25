//! Tables: CSS Tables 3. The boxes of a table are complete already: see `build.rs`.
//!
//! The box of a table holds its captions, too, above and below the part with the borders.

use std::collections::HashMap;
use std::ops::Range;

use otf_browser_style::BorderBoxStyle;
use otf_browser_style::values::{
    AlignmentBaseline, BaselineShift, BorderCollapse, BorderStyle, BoxSizing, CaptionSide,
    LengthPercentage, Size as Wanted, TableLayout, TablePart, Visibility,
};

use crate::block::{Inner, seen};
use crate::boxes::{Content, LayoutBox};
use crate::engine::{self, Answer, CellRoom, Cx, Room, Widths};
use crate::flex::{Child, is_auto};
use crate::positioned::{self, Waiting};
use crate::sizes::{self, Edges, Height, margins, outer};
use crate::table_columns::{
    self as columns, Column, For, Row, Wide, grow, in_steps, limit_parts, share, share_fixed, widen,
};
use crate::{BoxId, Fragment, Length, Placed, Point, Sides, Size};

/// How many columns a table can have. What is beyond is in the last one.
const MAX_COLUMNS: usize = 10_000;

/// What stands for a width without end, in pixels.
const FILLS: f64 = 1_000_000.0;

/// Rows that belong together. Cells do not reach out of them.
struct Group<'a> {
    /// There is none for rows that are right in the table.
    of: Option<Child<'a>>,
    rows: Range<usize>,
}

/// A box for columns, whose cells are elsewhere.
struct ColumnBox<'a> {
    of: Child<'a>,
    /// Which box in the list is the group around it.
    group: Option<usize>,
    columns: Range<usize>,
}

struct Cell<'a> {
    id: BoxId,
    source: &'a LayoutBox,
    rows: Range<usize>,
    columns: Range<usize>,
    border: Sides,
}

/// What is in a table, and where.
struct Table<'a> {
    source: &'a LayoutBox,
    captions: Vec<Child<'a>>,
    boxes: Vec<ColumnBox<'a>>,
    groups: Vec<Group<'a>>,
    /// There is no box for one that only stands for the height of a group without rows.
    rows: Vec<Option<Child<'a>>>,
    cells: Vec<Cell<'a>>,
    /// How many columns there are.
    count: usize,
    /// Between cells, across and down.
    gap: (Length, Length),
    /// The borders of the table, if the cells share theirs.
    border: Option<Sides>,
}

fn children<'a>(cx: &Cx<'a>, source: &'a LayoutBox) -> Vec<Child<'a>> {
    let Content::Blocks(blocks) = &source.content else {
        return Vec::new();
    };
    cx.charge(blocks.len());
    let children = blocks.iter();
    let children = children.filter_map(|&id| Some((id, cx.boxes.get(id)?)));
    children.collect()
}

fn count_of(number: u32) -> usize {
    usize::try_from(number).unwrap_or(usize::MAX)
}

fn times(length: Length, count: usize) -> Length {
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    Length::from_px(length.to_px() * f64::from(count))
}

/// Whether the page gives it a height.
fn is_given(source: &LayoutBox) -> bool {
    length(&source.style.boxes.height).is_some() || part(&source.style.boxes.height) > 0.0
}

fn is_gone(source: &LayoutBox) -> bool {
    source.style.text.visibility == Visibility::Collapse
}

impl<'a> Table<'a> {
    async fn new(cx: &Cx<'a>, source: &'a LayoutBox) -> Self {
        let mut table = Self {
            source,
            captions: Vec::new(),
            boxes: Vec::new(),
            groups: Vec::new(),
            rows: Vec::new(),
            cells: Vec::new(),
            count: 0,
            gap: <_>::default(),
            border: None,
        };
        let (mut header, mut footer) = (None, None);
        let mut bodies: Vec<(Option<Child<'a>>, Vec<Child<'a>>)> = Vec::new();
        let mut declared = 0_usize;
        for (id, child) in children(cx, source) {
            match child.part() {
                Some(TablePart::Caption) => table.captions.push((id, child)),
                Some(TablePart::Column | TablePart::ColumnGroup) => {
                    table.declare(cx, (id, child), &mut declared);
                }
                Some(TablePart::HeaderGroup) if header.is_none() => header = Some((id, child)),
                Some(TablePart::FooterGroup) if footer.is_none() => footer = Some((id, child)),
                Some(TablePart::Row) => match bodies.last_mut() {
                    Some((None, rows)) => rows.push((id, child)),
                    _ => bodies.push((None, vec![(id, child)])),
                },
                _ => bodies.push((Some((id, child)), children(cx, child))),
            }
        }
        let whole = |of: Option<Child<'a>>| of.map(|of| (Some(of), children(cx, of.1)));
        let groups = whole(header).into_iter().chain(bodies).chain(whole(footer));
        for (of, rows) in groups {
            let start = table.rows.len();
            if rows.is_empty() && of.is_some_and(|(_, of)| is_given(of)) {
                table.rows.push(None);
            }
            table.rows.extend(rows.into_iter().map(Some));
            let rows = start..table.rows.len();
            table.groups.push(Group { of, rows });
        }
        cx.go_on().await;
        table.place(cx, declared).await;

        let style = &source.style.text;
        if style.border_collapse == BorderCollapse::Collapse {
            table.share_borders(cx).await;
        } else {
            let spacing = style.border_spacing;
            table.gap = (Length::from_px(spacing.0), Length::from_px(spacing.1));
        }
        table
    }

    /// Adds the columns that a box stands for.
    fn declare(&mut self, cx: &Cx<'a>, of: Child<'a>, declared: &mut usize) {
        let inside = children(cx, of.1);
        if of.1.part() == Some(TablePart::Column) || inside.is_empty() {
            self.add_columns(of, None, declared);
            return;
        }
        let (start, group) = (*declared, self.boxes.len());
        self.boxes.push(ColumnBox {
            of,
            group: None,
            columns: start..start,
        });
        for column in inside {
            self.add_columns(column, Some(group), declared);
        }
        if let Some(group) = self.boxes.get_mut(group) {
            group.columns = start..*declared;
        }
    }

    fn add_columns(&mut self, of: Child<'a>, group: Option<usize>, declared: &mut usize) {
        let start = *declared;
        let end = start.saturating_add(count_of(of.1.spans.0));
        *declared = end.min(MAX_COLUMNS);
        self.boxes.push(ColumnBox {
            of,
            group,
            columns: start..*declared,
        });
    }

    /// §3.3: finds the place of each cell.
    async fn place(&mut self, cx: &Cx<'a>, declared: usize) {
        // Up to which row there is a cell already.
        let mut taken: Vec<usize> = Vec::new();
        for group in &self.groups {
            for row in group.rows.clone() {
                let Some(&Some((_, source))) = self.rows.get(row) else {
                    continue;
                };
                let mut at = 0_usize;
                for (id, source) in children(cx, source) {
                    while taken.get(at).is_some_and(|until| *until > row) {
                        at = at.saturating_add(1);
                        cx.charge(1);
                    }
                    let start = at.min(MAX_COLUMNS.saturating_sub(1));
                    let end = start.saturating_add(count_of(source.spans.0));
                    let end = end.min(MAX_COLUMNS);
                    let rest = group.rows.end.saturating_sub(row);
                    let rows = match source.spans.1 {
                        0 => rest,
                        rows => count_of(rows).min(rest),
                    };
                    let rows = row..row.saturating_add(rows);
                    if taken.len() < end {
                        taken.resize(end, 0);
                    }
                    for until in taken.get_mut(start..end).unwrap_or_default() {
                        *until = (*until).max(rows.end);
                    }
                    cx.charge(end.saturating_sub(start));
                    cx.go_on().await;
                    at = end;
                    self.cells.push(Cell {
                        id,
                        source,
                        rows,
                        columns: start..end,
                        border: Edges::new(source, Length::ZERO).border,
                    });
                }
            }
        }
        self.count = taken.len().max(declared);
        if !self.is_fixed() {
            self.merge(declared);
        }
    }

    /// §3.3.2: columns in which nothing begins that did not in the one before are none.
    fn merge(&mut self, declared: usize) {
        let mut is_edge = vec![false; self.count.saturating_add(1)];
        if declared > 0 {
            for edge in is_edge.iter_mut().take(declared.saturating_add(1)) {
                *edge = true;
            }
        }
        for cell in &self.cells {
            for at in [cell.columns.start, cell.columns.end] {
                if let Some(edge) = is_edge.get_mut(at) {
                    *edge = true;
                }
            }
        }
        let mut count = 0_usize;
        let mut new = Vec::with_capacity(is_edge.len());
        for edge in is_edge {
            new.push(count);
            if edge {
                count = count.saturating_add(1);
            }
        }
        let of = |at: usize| new.get(at).copied().unwrap_or_default();
        for cell in &mut self.cells {
            cell.columns = of(cell.columns.start)..of(cell.columns.end);
        }
        for found in &mut self.boxes {
            found.columns = of(found.columns.start)..of(found.columns.end);
        }
        self.count = count.saturating_sub(1);
    }

    /// §3.5.1: whether what is in the cells does not matter for the widths.
    fn is_fixed(&self) -> bool {
        let boxes = &self.source.style.boxes;
        boxes.table_layout == TableLayout::Fixed
            && !matches!(boxes.width, Wanted::Auto | Wanted::MaxContent)
    }

    /// The borders and padding of the table.
    fn edges(&self, style: &Edges) -> Edges {
        match self.border {
            Some(border) => Edges {
                border,
                padding: Sides::default(),
            },
            None => *style,
        }
    }

    fn cell_edges(cell: &Cell<'_>, around_width: Length) -> Edges {
        Edges {
            border: cell.border,
            ..Edges::new(cell.source, around_width)
        }
    }

    /// The spacing beside and between the columns.
    fn gaps(&self) -> Length {
        if self.count == 0 {
            // It has no width of its own then. Rows without cells are as wide as the table.
            return Length::ZERO;
        }
        times(self.gap.0, self.count.saturating_add(1))
    }

    /// The boxes that a column has, its group first.
    fn boxes_of(&self) -> Vec<[Option<&'a LayoutBox>; 2]> {
        let mut all = vec![[None, None]; self.count];
        for found in &self.boxes {
            let is_group = found.of.1.part() == Some(TablePart::ColumnGroup);
            for column in all.get_mut(found.columns.clone()).unwrap_or_default() {
                let [group, own] = column;
                *(if is_group { group } else { own }) = Some(found.of.1);
            }
        }
        all
    }

    /// §3.8: what the columns need.
    async fn columns(&self, cx: &Cx<'a>) -> Vec<Column> {
        let mut all = vec![Column::default(); self.count];
        cx.charge(self.count);
        let is_fixed = self.is_fixed();
        for (column, boxes) in all.iter_mut().zip(self.boxes_of()) {
            for source in boxes.into_iter().flatten() {
                let boxes = &source.style.boxes;
                let least = length(&boxes.min_width).unwrap_or(0.0);
                let most = length(&boxes.max_width).unwrap_or(f64::INFINITY);
                let width = length(&boxes.width);
                column.is_fixed |= width.is_some();
                column.least = column.least.max(least).max(width.unwrap_or(0.0));
                let wanted = width.unwrap_or(0.0).min(most).max(least);
                column.most = column.most.max(wanted).max(column.least);
                column.part = column.part.max(part(&boxes.width));
            }
        }
        if is_fixed {
            self.first_row(&mut all);
            return all;
        }

        let mut needs = Vec::with_capacity(self.cells.len());
        for cell in &self.cells {
            let inside = engine::widths(cx, cell.id, None).await;
            let boxes = &cell.source.style.boxes;
            let limit = match &boxes.max_width {
                Wanted::Length(value) if value.has_percent() => pure_part(value),
                _ => None,
            };
            let part = part(&boxes.width).min(limit.unwrap_or(f64::INFINITY));
            if let Some(first) = all.get_mut(cell.columns.start) {
                first.has_cells = true;
                if cell.columns.len() == 1 {
                    first.is_fixed |= length(&boxes.width).is_some();
                }
            }
            needs.push((cell, inside, part));
        }
        let mut wide = Vec::new();
        for (cell, inside, part) in needs {
            let boxes = &cell.source.style.boxes;
            let edges = Self::cell_edges(cell, Length::ZERO).across();
            let of = |size: &Wanted| {
                let content = |width: Length| Some((width + edges).to_px());
                match size {
                    Wanted::MinContent => content(inside.least),
                    Wanted::MaxContent => content(inside.most),
                    Wanted::FitContentIn(width) if !width.has_percent() => {
                        let width = Length::of(width, Length::ZERO);
                        let width = outer(width, boxes.sizing, edges) - edges;
                        content(inside.most.min(width.max(inside.least)))
                    }
                    _ => {
                        let width = Length::from_px(length(size)?);
                        Some(outer(width, boxes.sizing, edges).to_px())
                    }
                }
            };
            let least_inside = (inside.least + edges).to_px();
            let most_inside = (inside.most + edges).to_px();
            let (min, max) = (of(&boxes.min_width), of(&boxes.max_width));
            let (min, max) = (min.unwrap_or(0.0), max.unwrap_or(f64::INFINITY));
            let width = of(&boxes.width);
            // By the text of the standard `max-width` does not count here, but by its test
            // and in browsers it does.
            let least = least_inside.min(max).max(min);
            let first = all.get_mut(cell.columns.start);
            let is_single = cell.columns.len() == 1;
            let wanted = match width {
                Some(width) => width.min(max),
                // Another cell says how wide the column is.
                None if is_single && first.as_ref().is_some_and(|first| first.is_fixed) => 0.0,
                None => most_inside.min(max),
            };
            let most = wanted.max(width.unwrap_or(0.0).min(max)).max(least);
            match first {
                Some(first) if is_single => {
                    first.least = first.least.max(least);
                    first.most = first.most.max(most);
                    first.part = first.part.max(part);
                }
                _ => wide.push(Wide {
                    columns: cell.columns.clone(),
                    least,
                    most,
                    part,
                    is_fixed: width.is_some() || part > 0.0,
                }),
            }
        }
        let slots: usize = wide.iter().map(|cell| cell.columns.len()).sum();
        // Each number of columns is a round over all of them.
        let mut spans: Vec<usize> = wide.iter().map(|cell| cell.columns.len()).collect();
        spans.sort_unstable();
        spans.dedup();
        cx.charge(slots.saturating_add(spans.len().saturating_mul(self.count)));
        cx.go_on().await;
        widen(&mut all, &mut wide, self.gap.0.to_px());
        limit_parts(&mut all);
        all
    }

    /// The widths that the cells of the first row give to columns that have none.
    fn first_row(&self, all: &mut [Column]) {
        for column in all.iter_mut() {
            column.has_cells = true;
            if column.part > 0.0 {
                (column.least, column.most) = (0.0, 0.0);
            }
        }
        for cell in self.cells.iter().take_while(|cell| cell.rows.start == 0) {
            let boxes = &cell.source.style.boxes;
            let count = f64::from(u32::try_from(cell.columns.len()).unwrap_or(u32::MAX));
            let gaps = self.gap.0.to_px() * (count - 1.0);
            let edges = Self::cell_edges(cell, Length::ZERO).across();
            let width = length(&boxes.width).map(|width| {
                let width = outer(Length::from_px(width), boxes.sizing, edges);
                (width.to_px() - gaps).max(0.0) / count
            });
            let part = part(&boxes.width) / count;
            let is_content =
                boxes.sizing == BoxSizing::Content && part > 0.0 && cell.columns.len() == 1;
            let more = if is_content { edges.to_px() } else { 0.0 };
            for column in all.get_mut(cell.columns.clone()).unwrap_or_default() {
                if column.is_fixed || column.part > 0.0 {
                    continue;
                }
                if let Some(width) = width {
                    column.is_fixed = true;
                    (column.least, column.most) = (width, width);
                }
                (column.part, column.more) = (part, more);
            }
        }
    }

    /// Whether the table gets wider for the parts of it that columns want. One in a cell of
    /// another table does not, nor one in a flexbox or a grid.
    fn keeps_parts(&self) -> bool {
        !self.source.is_in_cell
            && !self.source.is_item
            && self.source.style.boxes.width != Wanted::MaxContent
    }
}

/// The length that the page gives. Those with percentages are none.
fn length(size: &Wanted) -> Option<f64> {
    match size {
        Wanted::Length(length) if !length.has_percent() => {
            Some(Length::of(length, Length::ZERO).to_px())
        }
        _ => None,
    }
}

/// The part of the table that the page gives, 1 being all, or 0.
fn part(size: &Wanted) -> f64 {
    match size {
        Wanted::Length(length) => pure_part(length).unwrap_or(0.0),
        _ => 0.0,
    }
}

/// A percentage, if there is nothing added to it.
fn pure_part(value: &LengthPercentage) -> Option<f64> {
    let all = 4096.0;
    if !value.has_percent() || Length::of(value, Length::ZERO) != Length::ZERO {
        return None;
    }
    Some((Length::of(value, Length::from_px(all)).to_px() / all).max(0.0))
}

/// How wide a table is, as narrow and as wide as it can be, without the borders and padding
/// that its style has.
pub(crate) async fn widths_inside(cx: &Cx<'_>, id: BoxId) -> Widths {
    let Some(source) = cx.boxes.get(id) else {
        return Widths::default();
    };
    let table = Table::new(cx, source).await;
    let columns = table.columns(cx).await;
    let (least, most) = columns::total(&columns, table.keeps_parts());
    let style = Edges::new(source, Length::ZERO);
    // The borders that cells share are others.
    let more = table.edges(&style).across() - style.across() + table.gaps();
    let mut widths = Widths {
        least: Length::from_px(least) + more,
        most: Length::from_px(most) + more,
    };
    if table.is_fixed()
        && matches!(&source.style.boxes.width, Wanted::Length(width) if width.has_percent())
    {
        // It has no width of its own, so that it takes all that there is.
        widths.most = Length::from_px(FILLS);
    }
    for &(id, caption) in &table.captions {
        let own = sizes::widths_outside(cx, id, caption, None).await;
        widths.least = widths.least.max(own.least - style.across());
    }
    widths.most = widths.most.max(widths.least);
    widths
}

/// The rows, or the columns, once they have a size.
struct Lines {
    /// Where each begins, from the first gap on, and where it ends.
    all: Vec<(Length, Length)>,
    gone: Vec<bool>,
    end: Length,
}

impl Lines {
    /// Those that are `gone` take no room, nor the gap after them.
    fn new(sizes: &[Length], gap: Length, gone: Vec<bool>) -> Self {
        let mut at = if sizes.is_empty() { Length::ZERO } else { gap };
        let mut all = Vec::with_capacity(sizes.len());
        for (size, gone) in sizes.iter().zip(&gone) {
            if *gone {
                all.push((at, at));
            } else {
                all.push((at, at + *size));
                at += *size + gap;
            }
        }
        Self { all, gone, end: at }
    }

    fn area(&self, range: &Range<usize>) -> (Length, Length) {
        let inside = self.all.get(range.clone()).unwrap_or_default();
        // Without lines it is right after what is before it.
        let before = range.start.checked_sub(1).and_then(|at| self.all.get(at));
        let before = before.map_or(Length::ZERO, |line| line.1);
        let start = inside.first().map_or(before, |line| line.0);
        // One that is gone at the end is after a gap.
        let gone = self.gone.get(range.clone()).unwrap_or_default();
        let there = inside.iter().zip(gone).rfind(|(_, gone)| !**gone);
        (start, there.map_or(start, |(line, _)| line.1))
    }
}

/// Where a cell is in its rows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    Baseline,
    Top,
    Middle,
    Bottom,
}

impl Align {
    fn new(source: &LayoutBox) -> Self {
        let boxes = &source.style.boxes;
        match (&boxes.baseline_shift, boxes.alignment_baseline) {
            (BaselineShift::Top, _) => Self::Top,
            (BaselineShift::Bottom, _) => Self::Bottom,
            (BaselineShift::Center, _) | (_, AlignmentBaseline::Middle) => Self::Middle,
            _ => Self::Baseline,
        }
    }
}

/// A cell that is as high as its content.
struct Natural {
    width: Length,
    height: Length,
    baseline: Length,
    align: Align,
}

impl<'a> Table<'a> {
    /// Whether percentages in a cell are of its height.
    fn has_height(&self, cell: &Cell<'_>) -> bool {
        length(&cell.source.style.boxes.height).is_some() || is_given(self.source)
    }

    /// The question to a cell of this width.
    fn room(&self, cell: &Cell<'_>, width: Length, around: Length) -> Room {
        Room {
            width,
            around_width: around,
            decided_width: Some(width),
            ignores_height: true,
            cell: Some(CellRoom {
                border: cell.border,
                has_height: self.has_height(cell),
                shift: Length::ZERO,
            }),
            ..Room::default()
        }
    }

    /// §3.10.2: lays out all cells as high as they need.
    async fn natural(&self, cx: &Cx<'a>, columns: &Lines, around: Length) -> Vec<Natural> {
        let mut all = Vec::with_capacity(self.cells.len());
        for cell in &self.cells {
            let (left, right) = columns.area(&cell.columns);
            let width = right - left;
            let answer = engine::lay_out(cx, cell.id, self.room(cell, width, around)).await;
            let edges = Self::cell_edges(cell, around);
            let baseline = answer.fragment.baselines.map(|(first, _)| first);
            all.push(Natural {
                width,
                height: answer.content,
                baseline: baseline.unwrap_or(answer.content - edges.bottom()),
                align: Align::new(cell.source),
            });
        }
        all
    }

    /// §3.10: how high the rows are. `known` is the height that percentages are of, and
    /// `fill` tells it for the height that they need.
    async fn rows(
        &self,
        cx: &Cx<'a>,
        natural: &[Natural],
        known: Option<Length>,
        fill: impl Fn(Length) -> Length,
    ) -> Vec<Length> {
        let mut rows = vec![Row::default(); self.rows.len()];
        let mut lines = vec![(Length::ZERO, Length::ZERO); rows.len()];
        cx.charge(self.cells.len().saturating_add(rows.len()));
        for (row, source) in rows.iter_mut().zip(&self.rows) {
            if let Some((_, source)) = source {
                let height = &source.style.boxes.height;
                row.is_fixed = length(height).is_some();
                row.height = length(height).unwrap_or(0.0);
                row.part = part(height);
            }
        }
        let mut wide = Vec::new();
        for (cell, natural) in self.cells.iter().zip(natural) {
            let boxes = &cell.source.style.boxes;
            let edges = Self::cell_edges(cell, Length::ZERO).down();
            let given = length(&boxes.height).map(Length::from_px);
            let given = given.map(|height| outer(height, boxes.sizing, edges));
            let height = natural.height.max(given.unwrap_or_default());
            let (Some(row), Some((above, below))) = (
                rows.get_mut(cell.rows.start),
                lines.get_mut(cell.rows.start),
            ) else {
                continue;
            };
            let is_single = cell.rows.len() == 1;
            if natural.align == Align::Baseline {
                *above = (*above).max(natural.baseline);
                if is_single {
                    *below = (*below).max(natural.height - natural.baseline);
                }
            }
            if is_single {
                row.is_fixed |= given.is_some();
                row.height = row.height.max(height.to_px());
                row.part = row.part.max(part(&boxes.height));
            } else {
                row.has_wide = true;
                wide.push((cell.rows.clone(), height));
            }
        }
        for (row, (above, below)) in rows.iter_mut().zip(&lines) {
            row.height = row.height.max((*above + *below).to_px());
        }

        // A cell inside the rows of another one goes first, then those that begin earlier.
        wide.sort_by_key(|(rows, _)| (rows.end, std::cmp::Reverse(rows.start)));
        let gaps = |rows: &Range<usize>| times(self.gap.1, rows.len().saturating_sub(1));
        for (range, height) in wide {
            cx.charge(range.len().saturating_mul(4));
            cx.go_on().await;
            let height = (height - gaps(&range)).to_px();
            if let Some(rows) = rows.get_mut(range) {
                grow(rows, height, None, For::Cell);
            }
        }
        let known = known.map(Length::to_px);
        for group in &self.groups {
            let Some((_, source)) = group.of else {
                continue;
            };
            let height = &source.style.boxes.height;
            let height = length(height).or(known.map(|known| part(height) * known));
            let gaps = gaps(&group.rows).to_px();
            if let Some(height) = height.filter(|height| *height > 0.0)
                && let Some(rows) = rows.get_mut(group.rows.clone())
            {
                grow(rows, height - gaps, Some(height), For::Whole);
                // They have had what they want.
                for row in rows {
                    (row.is_fixed, row.part) = (true, 0.0);
                }
            }
        }
        let sum = rows.iter().map(|row| row.height).sum::<f64>();
        let all = fill(Length::from_px(sum)).to_px();
        grow(&mut rows, all, known, For::Whole);
        in_steps(&rows.iter().map(|row| row.height).collect::<Vec<_>>())
    }

    /// §3.10.6: lays out a cell as high as its rows are, and what is in it so far down.
    async fn finish(
        &self,
        cx: &Cx<'a>,
        (cell, natural): (&Cell<'a>, &Natural),
        height: Length,
        shift: Length,
        around: Length,
    ) -> Answer {
        let is_definite = self.has_height(cell);
        let edges = Self::cell_edges(cell, around);
        let mut room = self.room(cell, natural.width, around);
        room.ignores_height = false;
        room.decided_height = Some(height);
        room.is_open = !is_definite;
        room.around_height = is_definite.then(|| (height - edges.down()).or_zero());
        if let Some(cell) = &mut room.cell {
            cell.shift = shift;
        }
        engine::lay_out(cx, cell.id, room).await
    }

    /// Lays out the cells that begin in a row, and tells where the line is that they share,
    /// if one of them is only in this row.
    async fn finish_row(
        &self,
        cx: &Cx<'a>,
        cells: &[(&Cell<'a>, &Natural)],
        lines: &Lines,
        around: Length,
    ) -> (Vec<Answer>, Option<Length>) {
        let (mut line, mut row_line) = (None, None);
        let mut answers = Vec::with_capacity(cells.len());
        for &(cell, natural) in cells {
            let (top, bottom) = lines.area(&cell.rows);
            let height = bottom - top;
            let answer = self
                .finish(cx, (cell, natural), height, Length::ZERO, around)
                .await;
            // Percentages of the height can have moved it.
            let baseline = answer.fragment.baselines.map(|(first, _)| first);
            let end = answer.content - Self::cell_edges(cell, around).bottom();
            let baseline = baseline.unwrap_or(end);
            if natural.align == Align::Baseline {
                line = Some(baseline.max(line.unwrap_or_default()));
                if cell.rows.len() == 1 {
                    row_line = line;
                }
            }
            answers.push((answer, baseline, height));
        }
        let mut finished = Vec::with_capacity(cells.len());
        for (&(cell, natural), (answer, baseline, height)) in cells.iter().zip(answers) {
            let rest = (height - answer.content).or_zero();
            let shift = match natural.align {
                Align::Top => Length::ZERO,
                Align::Middle => rest.half(),
                Align::Bottom => rest,
                Align::Baseline => (line.unwrap_or_default() - baseline).or_zero(),
            };
            finished.push(if shift == Length::ZERO {
                answer
            } else {
                self.finish(cx, (cell, natural), height, shift, around)
                    .await
            });
        }
        (finished, row_line)
    }
}

/// Lays out a table.
pub(crate) async fn lay_out(cx: &Cx<'_>, id: BoxId, room: Room) -> Answer {
    let Some(source) = cx.boxes.get(id) else {
        return Answer::new(Fragment::new(id, Size::default()), None);
    };
    let style = Edges::new(source, room.around_width);
    let table = Table::new(cx, source).await;
    let edges = table.edges(&style);
    // §3.9.1: it is never narrower than its content.
    let least = engine::widths(cx, id, None).await.least + style.across();
    let mut width = sizes::width(cx, id, source, &room, &style).await.max(least);
    if table.border.is_some() && room.decided_width.is_none() {
        // The borders and the padding of its style are not what it has.
        let boxes = &source.style.boxes;
        if boxes.sizing == BoxSizing::Content && matches!(boxes.width, Wanted::Length(_)) {
            width = (width + edges.across() - style.across()).max(least);
        } else if table.count == 0 && boxes.width == Wanted::Auto && boxes.min_width == Wanted::Auto
        {
            width = least;
        }
    }
    let all = (width - edges.across() - table.gaps()).or_zero();
    let sizes = table.columns(cx).await;
    let sizes = if table.is_fixed() {
        share_fixed(&sizes, all.to_px())
    } else {
        share(&sizes, all.to_px())
    };
    let gone = |boxes: [Option<&LayoutBox>; 2]| boxes.into_iter().flatten().any(is_gone);
    let gone: Vec<bool> = table.boxes_of().into_iter().map(gone).collect();
    let columns = Lines::new(&in_steps(&sizes), table.gap.0, gone);
    if columns.gone.contains(&true) {
        width = columns.end + edges.across();
    }
    let inner_width = (width - edges.across()).or_zero();

    let mut fragment = Fragment::new(id, Size::default());
    let mut waiting = Vec::new();
    let mut end = Length::ZERO;
    let mut answers = Vec::with_capacity(table.captions.len());
    for &(id, caption) in &table.captions {
        let margin = margins(&caption.style.boxes, width);
        let room = Room {
            width: (width - margin.across()).or_zero(),
            around_width: width,
            ..Room::default()
        };
        answers.push((caption, margin, engine::lay_out(cx, id, room).await));
    }
    let is_below = |caption: &LayoutBox| caption.style.text.caption_side == CaptionSide::Bottom;
    let height_of = |below: bool| {
        let own = answers
            .iter()
            .filter(|(caption, ..)| is_below(caption) == below);
        own.map(|(_, margin, answer)| margin.down() + answer.fragment.size.height)
            .fold(Length::ZERO, |all, one| all + one)
    };
    let (above, below) = (height_of(false), height_of(true));

    // The height that is given is that of the part with the borders.
    let mut grid_room = room.clone();
    if let Some(decided) = &mut grid_room.decided_height {
        *decided = (*decided - above - below).or_zero();
    }
    let height = Height::new(&source.style.boxes, &grid_room, &edges, width);
    let is_decided = room.decided_height.is_some();
    let row_gaps = if table.rows.is_empty() {
        Length::ZERO
    } else {
        times(table.gap.1, table.rows.len().saturating_add(1))
    };
    let around = edges.down() + row_gaps;
    let known = height.definite.filter(|_| !room.is_open);
    // Without cells there is nothing that gaps could be between.
    let has_cells = !table.cells.is_empty();
    let row_gap = if has_cells { table.gap.1 } else { Length::ZERO };
    let across = if table.count == 0 {
        (Length::ZERO, inner_width)
    } else {
        columns.area(&(0..table.count))
    };
    let row_width = across.1 - across.0;
    let natural = table.natural(cx, &columns, row_width).await;
    let rows = table
        .rows(
            cx,
            &natural,
            known.map(|height| (height - edges.down() - times(row_gap, 2)).or_zero()),
            |content| {
                let gaps = if has_cells { around } else { edges.down() };
                (height.with(content + gaps, is_decided) - around).max(content)
            },
        )
        .await;
    let mut gone = Vec::with_capacity(table.rows.len());
    for group in &table.groups {
        let is_all = group.of.is_some_and(|(_, source)| is_gone(source));
        for row in table.rows.get(group.rows.clone()).unwrap_or_default() {
            gone.push(is_all || row.is_some_and(|(_, row)| is_gone(row)));
        }
    }
    let lines = Lines::new(&rows, row_gap, gone);
    let content = lines.end + edges.down();
    let grid_height = if has_cells {
        content
    } else {
        height.with(content, is_decided).max(content)
    };

    let is_rtl = source.is_rtl();
    let left_of = |(left, right): (Length, Length)| {
        edges.left() + if is_rtl { inner_width - right } else { left }
    };
    let top = above + edges.top();
    let place = |fragment: &mut Fragment, at: Point, one: Fragment| {
        fragment.children.push(Placed {
            at,
            margin: Sides::default(),
            fragment: one.into(),
        });
    };
    let grid_rows = 0..table.rows.len();
    let (rows_top, rows_bottom) = lines.area(&grid_rows);
    for (at, found) in table.boxes.iter().enumerate() {
        if found.group.is_some() {
            continue;
        }
        let area = columns.area(&found.columns);
        let size = |area: (Length, Length)| Size {
            width: area.1 - area.0,
            height: rows_bottom - rows_top,
        };
        let mut group = Fragment::new(found.of.0, size(area));
        for inside in table.boxes.iter().filter(|other| other.group == Some(at)) {
            let own = columns.area(&inside.columns);
            let x = left_of(own) - left_of(area);
            let one = Fragment::new(inside.of.0, size(own));
            place(&mut group, Point { x, y: Length::ZERO }, one);
        }
        cx.charge(table.boxes.len());
        cx.go_on().await;
        let at = Point {
            x: left_of(area),
            y: top + rows_top,
        };
        place(&mut fragment, at, group);
    }

    // Each row gets its cells, each group its rows, and the table all the groups.
    let mut cells = table.cells.iter().zip(&natural).peekable();
    let direction = source.style.direction.direction;
    let area = |height: Length| Inner {
        awaits_height: false,
        left: Length::ZERO,
        width: row_width,
        height: Some(height),
        keeps_margins: (true, true),
        direction,
    };
    let mut baselines: Option<(Length, Length)> = None;
    for group in &table.groups {
        let (group_top, group_bottom) = lines.area(&group.rows);
        let mut whole = group.of.map(|(id, source)| {
            let size = Size {
                width: row_width,
                height: group_bottom - group_top,
            };
            (Fragment::new(id, size), source, Vec::new())
        });
        for at in group.rows.clone() {
            let (Some(&Some((row_id, row_source))), Some(&(row_top, row_bottom))) =
                (table.rows.get(at), lines.all.get(at))
            else {
                continue;
            };
            let mut own = Vec::new();
            while let Some(cell) = cells.next_if(|(cell, _)| cell.rows.start == at) {
                own.push(cell);
            }
            let (answers, line) = table.finish_row(cx, &own, &lines, row_width).await;
            let size = Size {
                width: row_width,
                height: row_bottom - row_top,
            };
            let mut row = Fragment::new(row_id, size);
            let mut row_waiting = Vec::new();
            let mut lowest = Length::ZERO;
            for ((cell, _), answer) in own.into_iter().zip(&answers) {
                let (cell_top, cell_bottom) = lines.area(&cell.rows);
                let bottom = Table::cell_edges(cell, row_width).bottom();
                if cell.rows.len() == 1 {
                    lowest = lowest.max(cell_bottom - cell_top - bottom);
                }
                let moved = positioned::moved(cx, cell.source, &area(size.height));
                let place = Point {
                    x: left_of(columns.area(&cell.columns)) - left_of(across) + moved.x,
                    y: moved.y,
                };
                put(cx, &mut row, &mut row_waiting, (cell.source, place), answer);
            }
            let baseline = top + row_top + line.unwrap_or(lowest);
            baselines = Some((baselines.map_or(baseline, |(first, _)| first), baseline));
            let own = area(size.height);
            let row_waiting = complete(cx, row_source, &own, &mut row, row_waiting);
            let row_waiting = row_waiting.await;
            let moved = positioned::moved(cx, row_source, &area(group_bottom - group_top));
            let answer = Answer {
                waiting: row_waiting.into(),
                ..Answer::new(row, None)
            };
            if let Some((fragment, _, waiting)) = &mut whole {
                let place = Point {
                    x: moved.x,
                    y: row_top - group_top + moved.y,
                };
                put(cx, fragment, waiting, (row_source, place), &answer);
            } else {
                let place = Point {
                    x: left_of(across) + moved.x,
                    y: top + row_top + moved.y,
                };
                put(
                    cx,
                    &mut fragment,
                    &mut waiting,
                    (row_source, place),
                    &answer,
                );
            }
        }
        if let Some((mut whole, group_source, inside)) = whole {
            let own = area(group_bottom - group_top);
            let inside = complete(cx, group_source, &own, &mut whole, inside).await;
            let moved = positioned::moved(cx, group_source, &area(grid_height));
            let place = Point {
                x: left_of(across) + moved.x,
                y: top + group_top + moved.y,
            };
            let answer = Answer {
                waiting: inside.into(),
                ..Answer::new(whole, None)
            };
            put(
                cx,
                &mut fragment,
                &mut waiting,
                (group_source, place),
                &answer,
            );
        }
    }

    let mut next = [Length::ZERO, above + grid_height];
    for (caption, margin, answer) in &answers {
        let y = if is_below(caption) {
            &mut next[1]
        } else {
            &mut next[0]
        };
        let boxes = &caption.style.boxes;
        let rest = (width - margin.across() - answer.fragment.size.width).or_zero();
        let autos = (is_auto(&boxes.margin_left), is_auto(&boxes.margin_right));
        let more = match autos {
            (true, true) => rest.half(),
            (true, false) => rest,
            (false, false) if is_rtl => rest,
            _ => Length::ZERO,
        };
        let around = Inner {
            awaits_height: false,
            width,
            height: None,
            ..area(Length::ZERO)
        };
        let moved = positioned::moved(cx, caption, &around);
        let at = Point {
            x: margin.left + more + moved.x,
            y: *y + margin.top + moved.y,
        };
        *y += margin.down() + answer.fragment.size.height;
        end = end.max(*y);
        put(cx, &mut fragment, &mut waiting, (caption, at), answer);
    }

    fragment.size = Size {
        width,
        height: above + grid_height + below,
    };
    fragment.captions = (above, below);
    fragment.border = edges.border;
    fragment.padding = edges.padding;
    fragment.baselines = seen(source, baselines, fragment.size.height);
    let inner = Inner {
        awaits_height: false,
        left: edges.left(),
        width: inner_width,
        height: known.map(|height| (height - edges.down()).or_zero()),
        keeps_margins: (true, true),
        direction,
    };
    let follows = Sides {
        top,
        right: edges.left(),
        bottom: top,
        left: edges.left() + inner_width,
    };
    end = end.max(above + grid_height - edges.bottom());
    let waiting = positioned::complete(
        cx,
        source,
        (&edges, &inner),
        &mut fragment,
        waiting,
        (follows, end),
    )
    .await;
    let content = above + content + below;
    Answer {
        waiting: waiting.into(),
        content,
        ..Answer::new(fragment, Some(room.margins.length()))
    }
}

/// Puts a part of the table in the one around it.
fn put(
    cx: &Cx<'_>,
    fragment: &mut Fragment,
    waiting: &mut Vec<Waiting>,
    (source, at): (&LayoutBox, Point),
    answer: &Answer,
) {
    cx.charge(answer.waiting.len());
    let inside = answer.waiting.iter();
    waiting.extend(inside.map(|waiting| waiting.seen_from(at, source)));
    fragment.children.push(Placed {
        at,
        margin: Sides::default(),
        fragment: answer.fragment.clone(),
    });
}

/// Finishes a row or a group of rows.
async fn complete(
    cx: &Cx<'_>,
    source: &LayoutBox,
    inner: &Inner,
    fragment: &mut Fragment,
    waiting: Vec<Waiting>,
) -> Vec<Waiting> {
    let edges = Edges {
        border: Sides::default(),
        padding: Sides::default(),
    };
    let follows = (Sides::default(), Length::ZERO);
    positioned::complete(cx, source, (&edges, inner), fragment, waiting, follows).await
}

/// A border that several boxes want to have at the same place: §3.7.1.3.
#[derive(Clone, Copy, Default)]
struct Shared {
    width: f64,
    is_hidden: bool,
}

impl Shared {
    fn with(self, other: Self) -> Self {
        Self {
            width: self.width.max(other.width),
            is_hidden: self.is_hidden || other.is_hidden,
        }
    }

    /// The half that is in the box on either side.
    fn half(self) -> Length {
        if self.is_hidden {
            Length::ZERO
        } else {
            Length::from_px(self.width).half()
        }
    }

    /// Those of a box: top, right, bottom and left.
    fn of(style: &BorderBoxStyle) -> [Self; 4] {
        let new = |style: BorderStyle, width: f64| Self {
            width,
            is_hidden: style == BorderStyle::Hidden,
        };
        [
            new(style.top_style, style.top_width.0),
            new(style.right_style, style.right_width.0),
            new(style.bottom_style, style.bottom_width.0),
            new(style.left_style, style.left_width.0),
        ]
    }
}

impl Table<'_> {
    /// §3.7: finds the borders that cells share with others, with rows, columns and the
    /// table.
    async fn share_borders(&mut self, cx: &Cx<'_>) {
        // Those of the cells, on the left of a column and above a row.
        let mut beside: HashMap<(usize, usize), Shared> = HashMap::new();
        let mut above: HashMap<(usize, usize), Shared> = HashMap::new();
        for cell in &self.cells {
            cx.charge((cell.rows.len().saturating_add(cell.columns.len())).saturating_mul(4));
            cx.go_on().await;
            let [top, right, bottom, left] = Shared::of(&cell.source.style.border);
            let (left, right) = if self.source.is_rtl() {
                (right, left)
            } else {
                (left, right)
            };
            for row in cell.rows.clone() {
                for (column, own) in [(cell.columns.start, left), (cell.columns.end, right)] {
                    let found = beside.entry((row, column)).or_default();
                    *found = found.with(own);
                }
            }
            for column in cell.columns.clone() {
                for (row, own) in [(cell.rows.start, top), (cell.rows.end, bottom)] {
                    let found = above.entry((row, column)).or_default();
                    *found = found.with(own);
                }
            }
        }

        let none = [Shared::default(); 4];
        let both = |a: [Shared; 4], b: [Shared; 4]| {
            let [a1, a2, a3, a4] = a;
            let [b1, b2, b3, b4] = b;
            [a1.with(b1), a2.with(b2), a3.with(b3), a4.with(b4)]
        };
        // The rows with their groups, and the same for columns. In a group only the edges
        // of the first and the last one count.
        let mut rows = Vec::with_capacity(self.rows.len());
        for group in &self.groups {
            let [top, right, bottom, left] = group
                .of
                .map_or(none, |(_, source)| Shared::of(&source.style.border));
            for at in group.rows.clone() {
                let mut around = [Shared::default(), right, Shared::default(), left];
                if at == group.rows.start {
                    around[0] = top;
                }
                if at.saturating_add(1) == group.rows.end {
                    around[2] = bottom;
                }
                let own = self.rows.get(at).copied().flatten();
                let own = own.map_or(none, |(_, source)| Shared::of(&source.style.border));
                rows.push(both(own, around));
            }
        }
        let mut columns = vec![none; self.count];
        for found in &self.boxes {
            let [top, right, bottom, left] = Shared::of(&found.of.1.style.border);
            for at in found.columns.clone() {
                let mut around = [top, Shared::default(), bottom, Shared::default()];
                if at == found.columns.start {
                    around[3] = left;
                }
                if at.saturating_add(1) == found.columns.end {
                    around[1] = right;
                }
                if let Some(column) = columns.get_mut(at) {
                    *column = both(*column, around);
                }
            }
        }
        let table = Shared::of(&self.source.style.border);
        let (count, row_count) = (self.count, self.rows.len());
        let row_side = |at: Option<usize>, side: usize| {
            let row = at.and_then(|at| rows.get(at));
            row.and_then(|row| row.get(side))
                .copied()
                .unwrap_or_default()
        };
        let column_side = |at: Option<usize>, side: usize| {
            let column = at.and_then(|at| columns.get(at));
            let found = column.and_then(|column| column.get(side));
            found.copied().unwrap_or_default()
        };
        // Which side is on the left if text goes from right to left?
        let (start, finish) = if self.source.is_rtl() { (1, 3) } else { (3, 1) };
        let is_rtl = self.source.is_rtl();
        let side = |all: [Shared; 4], at: usize| all.get(at).copied().unwrap_or_default();
        let left_of = |row: usize, column: usize| {
            let mut found = beside.get(&(row, column)).copied().unwrap_or_default();
            found = found.with(column_side(Some(column), start));
            found = found.with(column_side(column.checked_sub(1), finish));
            if column == 0 {
                found = found
                    .with(row_side(Some(row), start))
                    .with(side(table, start));
            }
            if column == count {
                found = found.with(row_side(Some(row), finish));
                found = found.with(side(table, finish));
            }
            found.half()
        };
        let top_of = |row: usize, column: usize| {
            let mut found = above.get(&(row, column)).copied().unwrap_or_default();
            found = found.with(row_side(Some(row), 0));
            found = found.with(row_side(row.checked_sub(1), 2));
            if row == 0 {
                found = found.with(column_side(Some(column), 0)).with(table[0]);
            }
            if row == row_count {
                found = found.with(column_side(Some(column), 2)).with(table[2]);
            }
            found.half()
        };
        let most = |all: &mut dyn Iterator<Item = Length>| all.max().unwrap_or_default();
        let sides = |rows: &Range<usize>, columns: &Range<usize>| {
            let first = most(&mut rows.clone().map(|row| left_of(row, columns.start)));
            let last = most(&mut rows.clone().map(|row| left_of(row, columns.end)));
            let (left, right) = if is_rtl { (last, first) } else { (first, last) };
            Sides {
                top: most(&mut columns.clone().map(|column| top_of(rows.start, column))),
                right,
                bottom: most(&mut columns.clone().map(|column| top_of(rows.end, column))),
                left,
            }
        };
        for cell in &mut self.cells {
            cell.border = sides(&cell.rows, &cell.columns);
        }
        cx.charge(count.saturating_add(row_count).saturating_mul(4));
        self.border = Some(if self.cells.is_empty() {
            // There is nothing to be around.
            Sides::default()
        } else {
            sides(&(0..row_count), &(0..count))
        });
    }
}

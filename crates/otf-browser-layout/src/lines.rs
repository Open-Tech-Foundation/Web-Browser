//! Lines of text, with inline boxes, boxes that stand like letters, and floating boxes:
//! CSS 2 §9.4.2, §9.5 and §10.8.

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use otf_browser_style::values::{AlignmentBaseline, BaselineShift, Overflow, TextDirection};
use otf_browser_style::{BoxStyle, Computed};

use crate::block::{Flow, Inner};
use crate::boxes::{Content, Item, LayoutBox, Lines};
use crate::engine::{self, Answer, Cx, Held, Room, Widths};
use crate::floats::{Side, cleared};
use crate::positioned::{self, Waiting};
use crate::sizes::{Edges, margins, widths_outside};
use crate::text::{
    InlineBox, Line, LineBox, MAX_TEXT, Metrics, Paragraph, Piece, PieceKind, Prepared, Run,
    TextError,
};
use crate::{BoxId, Fragment, Length, Placed, Point, Sides, Size};

/// A box that stands in a line like a letter.
#[derive(Debug)]
struct Object {
    /// Laid out, if it already is.
    fragment: Option<Arc<Fragment>>,
    margin: Sides,
    /// With its margins.
    width: Length,
    height: Length,
    /// How far its margins reach above the baseline of the block.
    ascent: Length,
    /// Whether it is at the top or bottom of the line instead.
    edge: Option<Edge>,
    /// The inline box whose baseline its ascent is from, if not that of the block.
    apart: Option<usize>,
    /// The boxes in it that are laid out by one further out.
    waiting: Arc<[Waiting]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    Top,
    Bottom,
}

/// About how many bytes each byte of a text takes once it is shaped.
const TEXT_MEMORY: usize = 128;

/// A paragraph, and what its parts are for.
struct Text<'a> {
    prepared: Rc<dyn Prepared + 'a>,
    /// How far each line reaches at least above and below its baseline.
    strut: (Length, Length),
    pieces: Vec<Part>,
    objects: Vec<Option<Object>>,
    boxes: Vec<InlinePart<'a>>,
    /// Floating boxes, and where they are.
    floats: VecDeque<Apart>,
    /// The same for absolutely positioned ones.
    waiting: VecDeque<Apart>,
    /// Whether it ends with a line break, so that what follows is below its last line.
    ends_with_break: bool,
    /// How far the first line is moved in.
    indent: Length,
    /// What the prepared text takes.
    memory: Option<Held<'a>>,
}

/// A box that is in no line, but has a place in the text.
#[derive(Clone, Copy)]
struct Apart {
    id: BoxId,
    byte: usize,
    /// When it comes among the other things in the lines.
    order: usize,
}

/// A piece of the text.
struct Part {
    id: BoxId,
    start: usize,
    /// Like that of an inline box.
    apart: Option<usize>,
    metrics: Metrics,
}

/// An inline box, or a part of one that blocks have cut.
struct InlinePart<'a> {
    id: BoxId,
    style: &'a Computed,
    /// The one that it is directly in.
    inside: Option<usize>,
    range_start: usize,
    range_end: usize,
    /// When it begins and ends among the other things in the lines.
    opened: usize,
    closed: usize,
    start: [Length; 3],
    end: [Length; 3],
    border: Sides,
    padding: Sides,
    /// How far it is above the baseline of the block, or of the box that it is `apart` with.
    raise: Length,
    /// The inline box at the top or bottom of the line that it is in, or is itself.
    apart: Option<usize>,
    /// If it is that box, where that is.
    edge: Option<Edge>,
    metrics: Metrics,
}

/// What is at the top or bottom of a line, with all that is aligned with it: §10.8.1 calls
/// it an aligned subtree.
struct Aligned {
    /// The inline box.
    place: usize,
    edge: Edge,
    /// How far it reaches above and below its own baseline.
    above: Length,
    below: Length,
    /// Where that baseline is, from the top of the line.
    baseline: Length,
}

impl InlinePart<'_> {
    /// How far it reaches above and below the baseline that its `raise` is from.
    fn reach(&self) -> (Length, Length) {
        let (above, below) = self.metrics.in_line();
        (above + self.raise, below - self.raise)
    }

    /// What it is in a line, and how far that reaches above its baseline.
    fn fragment(&self, in_line: &LineBox) -> (Length, Fragment) {
        let width = in_line.right - in_line.left;
        let above = self.metrics.ascent + self.padding.top + self.border.top;
        let below = self.metrics.descent + self.padding.bottom + self.border.bottom;
        let height = above + below;
        let mut fragment = Fragment::new(self.id, Size { width, height });
        let (left, right) = match self.style.direction.direction {
            TextDirection::Ltr => (self.start, self.end),
            TextDirection::Rtl => (self.end, self.start),
        };
        let at_end = |ends: bool, edge: [Length; 3]| {
            let [_, border, padding] = if ends { edge } else { <_>::default() };
            (border, padding)
        };
        let (left, right) = (
            at_end(in_line.ends_left, left),
            at_end(in_line.ends_right, right),
        );
        fragment.border = Sides {
            left: left.0,
            right: right.0,
            ..self.border
        };
        fragment.padding = Sides {
            left: left.1,
            right: right.1,
            ..self.padding
        };
        (above, fragment)
    }
}

/// How a box in a line stands to the one around it.
struct Around {
    raise: Length,
    apart: Option<usize>,
    metrics: Metrics,
    size: f64,
}

/// How far something is above the baseline of what it is in, if it reaches so far above
/// and below its own. `Err` if it goes to an edge of the line.
fn raise_of(
    style: &Computed,
    own: Metrics,
    around: &Around,
    ascent: Length,
    descent: Length,
) -> Result<Length, Edge> {
    let BoxStyle {
        alignment_baseline,
        baseline_shift,
        ..
    } = &*style.boxes;
    let aligned = match alignment_baseline {
        AlignmentBaseline::Middle => around.metrics.x_height.half() - (ascent - descent).half(),
        AlignmentBaseline::TextTop => around.metrics.ascent - ascent,
        AlignmentBaseline::TextBottom => descent - around.metrics.descent,
        _ => Length::ZERO,
    };
    let shift = match baseline_shift {
        // CSS leaves these two to us. These are the numbers that Fonts and Chrome have.
        BaselineShift::Sub => -Length::from_px(around.size / 5.0 + 1.0),
        BaselineShift::Super => Length::from_px(around.size / 3.0 + 1.0),
        BaselineShift::Length(length) => {
            let (above, below) = own.in_line();
            Length::of(length, above + below)
        }
        BaselineShift::Top => return Err(Edge::Top),
        BaselineShift::Bottom => return Err(Edge::Bottom),
        BaselineShift::Center => Length::ZERO,
    };
    Ok(around.raise + aligned + shift)
}

impl<'a> Text<'a> {
    /// Collects what is in the lines. Percentages are of `width`. The boxes that stand
    /// like letters come from `objects`, in their order.
    fn new(
        cx: &Cx<'a>,
        source: &'a LayoutBox,
        lines: &'a Lines,
        width: Length,
        objects: Vec<Object>,
    ) -> Option<Self> {
        let mut objects = objects.into_iter();
        let around = |style: &Computed, raise, apart| Around {
            raise,
            apart,
            metrics: cx.text.metrics(style),
            size: style.font.size.0,
        };
        let mut open: Vec<(usize, Around)> = Vec::new();
        let root = around(&source.style, Length::ZERO, None);
        let mut text = Self {
            memory: None,
            prepared: Rc::new(Nothing),
            strut: root.metrics.in_line(),
            pieces: Vec::new(),
            objects: Vec::new(),
            boxes: Vec::new(),
            floats: VecDeque::new(),
            waiting: VecDeque::new(),
            ends_with_break: lines.text.ends_with('\n'),
            indent: Length::of(&source.style.text.indent.length, width),
        };
        let mut pieces: Vec<Piece<'a>> = Vec::new();
        let mut at = 0;
        for (order, item) in lines.items.iter().enumerate() {
            let id = item.id();
            let Some(inner) = cx.boxes.get(id) else {
                continue;
            };
            let outside = open.last().map_or(&root, |(_, around)| around);
            match item {
                Item::Open { is_first, .. } => {
                    let edges = Edges::new(inner, width);
                    let margin = margins(&inner.style.boxes, width);
                    let metrics = cx.text.metrics(&inner.style);
                    // §10.8.1: the box that is aligned is as high as its line height.
                    let (above, below) = metrics.in_line();
                    let raise = raise_of(&inner.style, metrics, outside, above, below);
                    let left = [margin.left, edges.border.left, edges.padding.left];
                    let right = [margin.right, edges.border.right, edges.padding.right];
                    let is_rtl = inner.is_rtl();
                    let start = if is_rtl { right } else { left };
                    let part = InlinePart {
                        id,
                        style: &inner.style,
                        inside: open.last().map(|(place, _)| *place),
                        range_start: at,
                        range_end: at,
                        opened: order,
                        closed: usize::MAX,
                        start: if *is_first { start } else { <_>::default() },
                        end: if is_rtl { left } else { right },
                        border: edges.border,
                        padding: edges.padding,
                        raise: raise.unwrap_or(Length::ZERO),
                        apart: match raise {
                            Ok(_) => outside.apart,
                            Err(_) => Some(text.boxes.len()),
                        },
                        edge: raise.err(),
                        metrics,
                    };
                    let inside = around(&inner.style, part.raise, part.apart);
                    open.push((text.boxes.len(), inside));
                    text.boxes.push(part);
                }
                Item::Close { is_last, .. } => {
                    let part = open.pop().and_then(|(place, _)| text.boxes.get_mut(place));
                    if let Some(part) = part {
                        part.range_end = at;
                        part.closed = order;
                        if !is_last {
                            part.end = <_>::default();
                        }
                    }
                }
                Item::Text { range, .. }
                | Item::Break { range, .. }
                | Item::Controls { range, .. } => {
                    at = range.end;
                    let raise = outside.raise;
                    pieces.push(Piece {
                        range: range.clone(),
                        kind: PieceKind::Text {
                            style: &inner.style,
                            raise,
                            is_inserted: matches!(item, Item::Controls { .. }),
                        },
                    });
                    text.pieces.push(Part {
                        id,
                        start: range.start,
                        apart: outside.apart,
                        metrics: cx.text.metrics(&inner.style),
                    });
                    text.objects.push(None);
                }
                Item::Atom { range, .. } => {
                    at = range.end;
                    let mut object = objects.next();
                    let kind = object.as_mut().map(|object| {
                        let descent = object.height - object.ascent;
                        let own = cx.text.metrics(&inner.style);
                        let raise = raise_of(&inner.style, own, outside, object.ascent, descent);
                        // Unless it says otherwise, it makes no line higher, which can end
                        // above the baseline.
                        let (mut ascent, mut below) = text.strut;
                        match raise {
                            Ok(raise) => {
                                object.ascent += raise;
                                object.apart = outside.apart;
                                if object.apart.is_none() {
                                    (ascent, below) = (object.ascent, descent - raise);
                                }
                            }
                            Err(edge) => object.edge = Some(edge),
                        }
                        PieceKind::Object {
                            width: object.width,
                            ascent,
                            descent: below,
                        }
                    });
                    pieces.push(Piece {
                        range: range.clone(),
                        kind: kind.unwrap_or(PieceKind::Object {
                            width: Length::ZERO,
                            ascent: Length::ZERO,
                            descent: Length::ZERO,
                        }),
                    });
                    text.pieces.push(Part {
                        id,
                        start: range.start,
                        apart: outside.apart,
                        metrics: Metrics::default(),
                    });
                    text.objects.push(object);
                }
                Item::Apart(_) => {
                    let list = if inner.is_positioned() {
                        &mut text.waiting
                    } else {
                        &mut text.floats
                    };
                    list.push_back(Apart {
                        id,
                        byte: at,
                        order,
                    });
                }
            }
        }

        let boxes = text.boxes.iter().map(|part| InlineBox {
            style: part.style,
            inside: part.inside,
            range: part.range_start..part.range_end,
            start: part.start,
            end: part.end,
        });
        let paragraph = Paragraph {
            text: &lines.text,
            style: &source.style,
            indent: text.indent,
            boxes: boxes.collect(),
            pieces,
        };
        // Too much text is too much work, whatever the budget.
        cx.charge(if lines.text.len() > MAX_TEXT {
            usize::MAX
        } else {
            // To shape a letter is a quarter of a question, and a box in a line is two.
            let items = lines.items.len().saturating_mul(32);
            lines.text.len().saturating_mul(4).saturating_add(items)
        });
        text.memory = Some(Held::new(cx, lines.text.len().saturating_mul(TEXT_MEMORY)));
        if cx.is_over() {
            return None;
        }
        text.prepared = cx.text_answer(cx.text.prepare(&paragraph))?.into();
        Some(text)
    }

    /// Where something is in a line that has text of both directions, or of the other one
    /// than its block, and whether it grows to the left from there: at the end of what is
    /// before it, in the direction of that. `None` if nothing is before or after it, also
    /// in the next line.
    fn between(
        &self,
        cx: &Cx<'_>,
        line: &Line,
        byte: usize,
        order: usize,
        is_rtl: bool,
    ) -> Option<(Length, bool)> {
        if line.runs.iter().all(|run| run.is_rtl == is_rtl) {
            return None;
        }
        // The first byte of what is before it, where that ends, and its direction.
        let mut before: Option<(usize, Length, bool)> = None;
        let mut nearest = None;
        let mut goes_on = false;
        for run in &line.runs {
            for glyph in &run.glyphs {
                if glyph.byte >= byte {
                    goes_on = true;
                    continue;
                }
                let end = if run.is_rtl {
                    glyph.x
                } else {
                    glyph.x + glyph.advance
                };
                let is_later = before.is_none_or(|(at, x, _)| {
                    let is_further = if run.is_rtl { end < x } else { end > x };
                    glyph.byte > at || glyph.byte == at && is_further
                });
                if is_later {
                    before = Some((glyph.byte, end, run.is_rtl));
                    nearest = Some(run.is_rtl);
                }
            }
        }
        for (piece, x) in &line.objects {
            let (Some(part), Some(Some(object))) =
                (self.pieces.get(*piece), self.objects.get(*piece))
            else {
                continue;
            };
            if part.start >= byte {
                goes_on = true;
            } else if before.is_none_or(|(at, ..)| part.start > at) {
                let to_left = nearest.unwrap_or(is_rtl);
                let end = if to_left { *x } else { *x + object.width };
                before = Some((part.start, end, to_left));
            }
        }
        let (at, mut x, to_left) = before?;
        if !goes_on {
            // What is there in the next line, and has it the same direction?
            let next = self.prepared.line(line.next, Length::ZERO, Length::ZERO);
            let next = cx.text_answer(next)??;
            cx.charge(next.next.saturating_sub(line.next).saturating_add(64));
            let glyphs = |run: &Run| run.glyphs.iter().map(|glyph| glyph.byte).min();
            let first = next.runs.iter().min_by_key(|run| glyphs(run));
            if next.next <= line.next || first.is_some_and(|run| run.is_rtl != to_left) {
                return None;
            }
        }
        // The edges of inline boxes between the two.
        for LineBox { index, .. } in &line.boxes {
            let Some(part) = self.boxes.get(*index) else {
                continue;
            };
            let mut edges = Length::ZERO;
            if part.range_start > at && part.opened < order {
                edges += sum(part.start);
            }
            if part.range_end > at && part.closed < order {
                edges += sum(part.end);
            }
            x += if to_left { -edges } else { edges };
        }
        Some((x, to_left))
    }

    /// How much of a line, which begins at a byte of the text, is before something else
    /// in it.
    fn width_before(&self, line: &Line, at: usize, byte: usize, order: usize) -> Length {
        let mut width = Length::ZERO;
        for glyph in line.runs.iter().flat_map(|run| &run.glyphs) {
            if glyph.byte < byte {
                width += glyph.advance;
            }
        }
        for (piece, _) in &line.objects {
            if let Some(Some(object)) = self.objects.get(*piece)
                && self.pieces.get(*piece).is_some_and(|p| p.start < byte)
            {
                width += object.width;
            }
        }
        for LineBox { index, .. } in &line.boxes {
            let Some(part) = self.boxes.get(*index) else {
                continue;
            };
            if part.range_start >= at && part.opened < order {
                width += sum(part.start);
            }
            if part.closed < order {
                width += sum(part.end);
            }
        }
        width
    }
}

/// How far spaces at the end of a line stick out of it on its left and right.
fn hanging(text: &str, line: &Line) -> (Length, Length) {
    let covered = text.get(..line.next).unwrap_or_default();
    let end = covered.trim_end_matches([' ', '\t']).len();
    let (mut left, mut right) = (Length::ZERO, Length::ZERO);
    for glyph in line.runs.iter().flat_map(|run| &run.glyphs) {
        if glyph.byte >= end {
            left = left.max(line.x - glyph.x);
            right = right.max(glyph.x + glyph.advance - line.x - line.width);
        }
    }
    (left, right)
}

/// The baseline of what is aligned with an inline box, or else that of the line.
fn baseline_of(aligned: &[Aligned], apart: Option<usize>, line: Length) -> Length {
    let found = apart.and_then(|place| aligned.binary_search_by_key(&place, |a| a.place).ok());
    found
        .and_then(|found| aligned.get(found))
        .map_or(line, |one| one.baseline)
}

fn sum(lengths: [Length; 3]) -> Length {
    lengths.into_iter().fold(Length::ZERO, |all, one| all + one)
}

/// A paragraph without lines.
struct Nothing;

impl Prepared for Nothing {
    fn least_width(&self) -> Result<Length, TextError> {
        Ok(Length::ZERO)
    }

    fn line(&self, _: usize, _: Length, _: Length) -> Result<Option<Line>, TextError> {
        Ok(None)
    }
}

/// Lays out the boxes that stand like letters.
async fn objects(cx: &Cx<'_>, lines: &Lines, inner: &Inner) -> Vec<Object> {
    let mut objects = Vec::new();
    for item in &lines.items {
        let Item::Atom { id, .. } = item else {
            continue;
        };
        let Some(child) = cx.boxes.get(*id) else {
            continue;
        };
        let margin = margins(&child.style.boxes, inner.width);
        let room = Room {
            width: inner.width - margin.across(),
            around_width: inner.width,
            around_height: inner.height,
            awaits_height: inner.awaits_height,
            fits: true,
            ..Room::default()
        };
        let Answer {
            fragment, waiting, ..
        } = engine::lay_out(cx, *id, room).await;
        let height = fragment.size.height + margin.down();
        // §10.8.1: one that clips what is in it stands on its lower edge, as images do.
        let clips = !matches!(
            child.style.boxes.overflow_y,
            Overflow::Visible | Overflow::Clip
        );
        // A flexbox or grid stands on its first line, and does so also if it clips.
        let has_items = child.is_flexbox() || child.is_grid() || child.is_table();
        let has_lines = !clips && !fragment.has_only_tables;
        let baseline = fragment.baselines.filter(|_| has_items || has_lines);
        let baseline = baseline.map(|(first, last)| if has_items { first } else { last });
        objects.push(Object {
            margin,
            width: fragment.size.width + margin.across(),
            height,
            ascent: baseline.map_or(height, |line| margin.top + line),
            edge: None,
            apart: None,
            fragment: Some(fragment),
            waiting,
        });
    }
    objects
}

/// Puts the lines of a box into it.
pub(crate) async fn add<'a>(
    cx: &Cx<'a>,
    source: &'a LayoutBox,
    lines: &'a Lines,
    inner: &Inner,
    flow: &mut Flow,
) {
    flow.begin();
    let objects = objects(cx, lines, inner).await;
    let Some(mut text) = Text::new(cx, source, lines, inner.width, objects) else {
        cx.go_on().await;
        for item in &lines.items {
            if let Item::Apart(id) = item {
                add_apart(cx, *id, source, inner, flow).await;
            }
        }
        return;
    };
    let length = lines.text.len();
    let mut at = 0;
    // Floating boxes that had no room in their line go below it.
    let mut later: Vec<BoxId> = Vec::new();
    'lines: while text.may_go_on(at, length) {
        for id in later.drain(..) {
            flow.add_float(cx, id, inner).await;
        }
        // Those at the start of the line do not depend on what is in it.
        while let Some(&Apart { id, byte, order }) = text.floats.front()
            && byte <= at
            && !text.has_edge_before(cx, at, order)
        {
            text.floats.pop_front();
            flow.add_float(cx, id, inner).await;
        }
        let mut y = flow.here();
        let mut gap = flow.gap(y, y, inner);
        let (line, aligned) = 'again: loop {
            cx.charge(64);
            let x = gap.left - flow.x;
            let line = text.prepared.line(at, x, gap.width().or_zero());
            let Some(line) = cx.text_answer(line).flatten() else {
                // Nothing can be set here, which leaves the boxes.
                break 'lines;
            };
            // A long line that is tried again and again is a lot of work. Each part of an
            // inline box counts like a question, as it becomes a fragment.
            cx.charge(line.next.saturating_sub(at));
            cx.charge(line.boxes.len().saturating_mul(16));
            cx.go_on().await;
            let (line, aligned) = text.with_edges(line);
            let indent = if at == 0 { text.indent } else { Length::ZERO };
            if let Some(next) = gap.next
                && line.width + indent > gap.width()
                && gap.width() < inner.width
            {
                y = next;
                gap = flow.gap(y, y, inner);
                continue;
            }
            let over_all = flow.gap(y, y + line.height, inner);
            if over_all.width() < gap.width() {
                gap = over_all;
                continue;
            }
            // One right where the line ends is still in it, if that is not at a break.
            let last = line.next.checked_sub(1);
            let breaks = last.and_then(|last| lines.text.as_bytes().get(last)) == Some(&b'\n');
            while let Some(&Apart { id, byte, order }) = text.floats.front()
                && (byte < line.next || byte == line.next && !breaks)
                && !text.is_in_later_box(cx, &line, byte, order)
            {
                text.floats.pop_front();
                if later.is_empty()
                    && let Some(float) = flow.ask_float(cx, id, inner).await
                {
                    // Spaces at the end of a line take no room.
                    let before = text.width_before(&line, at, byte, order).min(line.width);
                    // §9.5.1 rule 6: it is not above what is before it, which may have to
                    // leave a line that has less room.
                    let left = (gap.width() - float.width()).or_zero();
                    cx.charge(line.next.saturating_sub(at));
                    let stays = || {
                        let line = cx.text_answer(text.prepared.line(at, x, left)).flatten();
                        line.is_some_and(|line| line.next >= byte && line.width + indent <= left)
                    };
                    if before + indent + float.width() <= gap.width() && stays() {
                        flow.place_float(cx, float, y, inner);
                        // The line has less room now.
                        gap = flow.gap(y, y, inner);
                        continue 'again;
                    }
                }
                later.push(id);
            }
            break (line, aligned);
        };
        let top = y - flow.base();
        let hangs = hanging(&lines.text, &line);
        cx.charge(line.next.saturating_sub(at));
        text.put(cx, &line, &aligned, (top, hangs), inner, flow);
        flow.end = top + line.height;
        text.leave_waiting(cx, lines, &line, (at, top, gap.width()), inner, flow);
        if line.next <= at {
            break;
        }
        at = line.next;
    }
    for id in later
        .into_iter()
        .chain(text.floats.into_iter().map(|f| f.id))
        .chain(text.waiting.into_iter().map(|f| f.id))
    {
        add_apart(cx, id, source, inner, flow).await;
    }
}

/// Adds a box that is in no line, where the last one ended.
async fn add_apart(cx: &Cx<'_>, id: BoxId, source: &LayoutBox, inner: &Inner, flow: &mut Flow) {
    match cx.boxes.get(id) {
        Some(child) if child.is_positioned() => flow.wait(cx, id, child, source, inner),
        _ => flow.add_float(cx, id, inner).await,
    }
}

impl Text<'_> {
    /// Whether there can be a line at a byte of the text. An inline box with an edge, but
    /// nothing in it, has one also where there is no text.
    fn may_go_on(&self, at: usize, length: usize) -> bool {
        at < length || at == length && (length == 0 || self.ends_with_break)
    }

    /// Whether an inline box with an edge begins at a byte of the text, before something
    /// else that is there. A line with that is not empty.
    fn has_edge_before(&self, cx: &Cx<'_>, at: usize, order: usize) -> bool {
        let first = self.boxes.partition_point(|part| part.range_start < at);
        let boxes = self.boxes.iter().skip(first);
        let mut before = boxes.take_while(|part| part.opened < order);
        before.any(|part| {
            cx.charge(1);
            let has = |edge: [Length; 3]| edge.iter().any(|length| *length != Length::ZERO);
            has(part.start) || part.closed < order && has(part.end)
        })
    }

    /// Whether something right where a line ends is in an inline box that begins in the next
    /// one. Then it is not above that: §9.5.1 rule 6.
    fn is_in_later_box(&self, cx: &Cx<'_>, line: &Line, byte: usize, order: usize) -> bool {
        if byte != line.next {
            return false;
        }
        let first = self.boxes.partition_point(|part| part.range_start < byte);
        let boxes = self.boxes.iter().enumerate().skip(first);
        let mut before = boxes.take_while(|(_, part)| part.opened < order);
        before.any(|(place, part)| {
            cx.charge(1);
            part.closed > order
                && part.range_end > byte
                && !line.boxes.iter().any(|in_line| in_line.index == place)
        })
    }

    /// Makes room in a line for its inline boxes, which count also without text of their
    /// own, and for what is at its top and bottom.
    fn with_edges(&self, mut line: Line) -> (Line, Vec<Aligned>) {
        let inline = || {
            let places = line.boxes.iter().map(|in_line| in_line.index);
            places.filter_map(|place| Some((place, self.boxes.get(place)?)))
        };
        let mut aligned: Vec<Aligned> = inline()
            .filter_map(|(place, part)| {
                Some(Aligned {
                    place,
                    edge: part.edge?,
                    above: -Length::MAX,
                    below: -Length::MAX,
                    baseline: Length::ZERO,
                })
            })
            .collect();
        aligned.sort_by_key(|aligned| aligned.place);
        let (mut above, mut below) = if aligned.is_empty() {
            (line.baseline, line.height - line.baseline)
        } else {
            // What Fonts says has these in it, as if they were on the baseline.
            self.strut
        };
        let mut reach = |apart: Option<usize>, up: Length, down: Length| {
            let found =
                apart.and_then(|place| aligned.binary_search_by_key(&place, |a| a.place).ok());
            if let Some(aligned) = found.and_then(|found| aligned.get_mut(found)) {
                aligned.above = aligned.above.max(up);
                aligned.below = aligned.below.max(down);
            } else {
                above = above.max(up);
                below = below.max(down);
            }
        };
        for (_, part) in inline() {
            let (up, down) = part.reach();
            reach(part.apart, up, down);
        }
        for (piece, _) in &line.objects {
            if let Some(Some(object)) = self.objects.get(*piece)
                && object.edge.is_none()
            {
                reach(object.apart, object.ascent, object.height - object.ascent);
            }
        }
        for wanted in [Edge::Top, Edge::Bottom] {
            for one in aligned.iter().filter(|one| one.edge == wanted) {
                let height = one.above + one.below;
                match wanted {
                    Edge::Top => below = below.max(height - above),
                    Edge::Bottom => above = above.max(height - below),
                }
            }
            for (piece, _) in &line.objects {
                if let Some(Some(object)) = self.objects.get(*piece)
                    && object.edge == Some(wanted)
                {
                    match wanted {
                        Edge::Top => below = below.max(object.height - above),
                        Edge::Bottom => above = above.max(object.height - below),
                    }
                }
            }
        }
        let down = above - line.baseline;
        line.height = above + below;
        line.baseline = above;
        for one in &mut aligned {
            one.baseline = match one.edge {
                Edge::Top => one.above,
                Edge::Bottom => line.height - one.below,
            };
        }
        for run in &mut line.runs {
            let apart = self.pieces.get(run.piece).and_then(|piece| piece.apart);
            let down = down + baseline_of(&aligned, apart, above) - above;
            run.baseline += down;
            for glyph in &mut run.glyphs {
                glyph.y += down;
            }
        }
        (line, aligned)
    }

    /// Notes the absolutely positioned boxes in a line that was just put.
    /// The line begins `at` a byte, and has its top and that much room.
    fn leave_waiting(
        &mut self,
        cx: &Cx<'_>,
        lines: &Lines,
        line: &Line,
        (at, top, room): (usize, Length, Length),
        inner: &Inner,
        flow: &mut Flow,
    ) {
        let last = line.next.checked_sub(1);
        let breaks = last.and_then(|last| lines.text.as_bytes().get(last)) == Some(&b'\n');
        while let Some(&Apart { id, byte, order }) = self.waiting.front()
            && (byte < line.next || byte == line.next && !breaks)
            && !self.is_in_later_box(cx, line, byte, order)
            && !cx.is_over()
        {
            let Some(child) = cx.boxes.get(id) else {
                self.waiting.pop_front();
                continue;
            };
            let is_rtl = inner.is_rtl();
            let mut to_left = is_rtl;
            let place = if child.style.was_inline {
                cx.charge(line.next.saturating_sub(at));
                cx.charge(line.boxes.len());
                let between = self.between(cx, line, byte, order, is_rtl);
                let before = self.width_before(line, at, byte, order);
                // A space at the end needs room for what comes after it, but is not counted.
                let has_space = last.and_then(|at| lines.text.as_bytes().get(at)) == Some(&b' ');
                let is_full = byte == line.next
                    && (before > room || has_space && at < byte && before == room);
                if is_full && byte < lines.text.len() {
                    // It is at the start of the next line.
                    break;
                }
                let before = before.min(line.width);
                let x = if let Some((x, grows_to_left)) = between {
                    to_left = grows_to_left;
                    x
                } else if is_rtl {
                    line.x + line.width - before
                } else {
                    line.x + before
                };
                if is_full {
                    // There would be another line for it.
                    let start = if is_rtl { inner.width } else { Length::ZERO };
                    to_left = is_rtl;
                    ((start, start), top + line.height)
                } else {
                    ((x, x), top)
                }
            } else {
                // A block would go below what is before it in the line.
                let y = if byte > at { top + line.height } else { top };
                ((Length::ZERO, inner.width), y)
            };
            self.waiting.pop_front();
            flow.wait_at(cx, id, child, place, to_left, inner);
        }
    }

    /// Puts a line `top` below that of the box.
    fn put(
        &mut self,
        cx: &Cx<'_>,
        line: &Line,
        aligned: &[Aligned],
        (top, hangs): (Length, (Length, Length)),
        inner: &Inner,
        flow: &mut Flow,
    ) {
        // The part of something in the line that is no further out than its spaces.
        let hangs_of = |left: Length, right: Length| {
            let end = line.x + line.width;
            let part = |out: Length, most: Length| out.or_zero().min(most).min(right - left);
            (part(line.x - left, hangs.0), part(right - end, hangs.1))
        };
        let baseline = top + line.baseline;
        let first = flow.baselines.map_or(baseline, |(first, _)| first);
        flow.baselines = Some((first, baseline));
        flow.has_only_tables = false;
        flow.follows.left = flow.follows.left.min(inner.left + line.x);
        flow.follows.right = flow.follows.right.max(inner.left + line.x + line.width);
        flow.follows.bottom = flow.follows.bottom.max(top + line.height);
        let mut put = |x: Length, y: Length, margin: Sides, fragment: Arc<Fragment>| {
            // Text right in a block already moves with that block.
            let is_moved = |child: &&LayoutBox| {
                fragment.text.is_none() || matches!(child.content, Content::Inline)
            };
            let child = cx.boxes.get(fragment.source).filter(is_moved);
            let moved = child.map(|child| positioned::moved(cx, child, inner));
            let moved = moved.unwrap_or_default();
            let at = Point {
                x: inner.left + x + moved.x,
                y: y + moved.y,
            };
            flow.children.push(Placed {
                at,
                margin,
                fragment,
            });
            at
        };

        for in_line in &line.boxes {
            let Some(part) = self.boxes.get(in_line.index) else {
                continue;
            };
            let (left, right) = (in_line.left, in_line.right);
            let (above, mut fragment) = part.fragment(in_line);
            fragment.hangs = hangs_of(left, right);
            let y = top + baseline_of(aligned, part.apart, line.baseline) - part.raise - above;
            put(left, y, Sides::default(), Arc::new(fragment));
        }
        for run in &line.runs {
            let Some(piece) = self.pieces.get(run.piece) else {
                continue;
            };
            let metrics = piece.metrics;
            let y = top + run.baseline - metrics.ascent;
            let size = Size {
                width: run.width,
                height: metrics.ascent + metrics.descent,
            };
            let mut text = run.clone();
            // From its own corner, so that it can be moved.
            text.x = Length::ZERO;
            text.baseline = metrics.ascent;
            for glyph in &mut text.glyphs {
                glyph.x -= run.x;
                glyph.y = glyph.y - run.baseline + metrics.ascent;
            }
            let mut fragment = Fragment::new(piece.id, size);
            fragment.text = Some(text);
            fragment.hangs = hangs_of(run.x, run.x + run.width);
            put(run.x, y, Sides::default(), Arc::new(fragment));
        }
        for &(piece, x) in &line.objects {
            let Some(Some(object)) = self.objects.get(piece) else {
                continue;
            };
            let Some(fragment) = &object.fragment else {
                continue;
            };
            let margin = object.margin;
            let y = match object.edge {
                None => top + baseline_of(aligned, object.apart, line.baseline) - object.ascent,
                Some(Edge::Top) => top,
                Some(Edge::Bottom) => top + line.height - object.height,
            };
            let at = put(
                x + margin.left,
                y + margin.top,
                margin,
                Arc::clone(fragment),
            );
            if let Some(child) = cx.boxes.get(fragment.source) {
                cx.charge(object.waiting.len());
                let waiting = object.waiting.iter();
                flow.waiting
                    .extend(waiting.map(|waiting| waiting.seen_from(at, child)));
            }
        }
    }
}

/// How wide the lines in a box are. Percentages are of nothing yet, but for those of the
/// height, if that is known.
pub(crate) async fn widths<'a>(
    cx: &Cx<'a>,
    source: &'a LayoutBox,
    lines: &'a Lines,
    height: Option<Length>,
) -> Widths {
    let direction = source.style.direction.direction;
    let mut objects: [Vec<Object>; 2] = <_>::default();
    let mut floats: Vec<(Widths, &LayoutBox)> = Vec::new();
    for item in &lines.items {
        let id = item.id();
        let Some(child) = cx.boxes.get(id) else {
            continue;
        };
        match item {
            Item::Atom { .. } => {
                let widths = widths_outside(cx, id, child, height).await;
                for (list, width) in objects.iter_mut().zip([widths.least, widths.most]) {
                    list.push(Object {
                        fragment: None,
                        waiting: Arc::default(),
                        margin: Sides::default(),
                        width,
                        height: Length::ZERO,
                        ascent: Length::ZERO,
                        edge: None,
                        apart: None,
                    });
                }
            }
            Item::Apart(_) if !child.is_positioned() => {
                floats.push((widths_outside(cx, id, child, height).await, child));
            }
            _ => {}
        }
    }
    let least_of = |all: Length, (one, _): &(Widths, _)| all.max(one.least);
    let mut all = Widths {
        least: floats.iter().fold(Length::ZERO, least_of),
        most: Length::ZERO,
    };
    let [least, wide] = objects;
    let has_objects = !least.is_empty();
    let mut text = Text::new(cx, source, lines, Length::ZERO, least);
    if let Some(text) = &text {
        let least = cx.text_answer(text.prepared.least_width());
        all.least = all.least.max(least.unwrap_or_default());
    }
    if has_objects {
        text = Text::new(cx, source, lines, Length::ZERO, wide);
    }

    // Each line that ends with a break, or with the text, has the floating boxes in it
    // beside it.
    let mut floats = floats.into_iter();
    let (mut at, length) = (0, lines.text.len());
    if let Some(text) = &mut text {
        while text.may_go_on(at, length)
            && let line = text.prepared.line(at, Length::ZERO, Length::MAX)
            && let Some(line) = cx.text_answer(line).flatten()
        {
            cx.charge(64);
            cx.go_on().await;
            let is_last = line.next >= length && !text.ends_with_break;
            let here = text.floats.iter();
            let here = here.take_while(|float| float.byte < line.next || is_last);
            let count = here.count();
            text.floats.drain(..count);
            let beside = beside_each_other(floats.by_ref().take(count), direction);
            let indent = if at == 0 { text.indent } else { Length::ZERO };
            all.most = all.most.max(line.width + indent + beside);
            if line.next <= at {
                break;
            }
            at = line.next;
        }
    }
    let rest = beside_each_other(floats, direction);
    all.most = all.most.max(rest).max(all.least);
    all
}

/// How much floating boxes take that can stand beside each other.
fn beside_each_other<'a>(
    floats: impl Iterator<Item = (Widths, &'a LayoutBox)>,
    direction: TextDirection,
) -> Length {
    let (mut left, mut right, mut most) = (Length::ZERO, Length::ZERO, Length::ZERO);
    for (widths, float) in floats {
        let (clears_left, clears_right) = cleared(float.style.boxes.clear, direction);
        if clears_left {
            left = Length::ZERO;
        }
        if clears_right {
            right = Length::ZERO;
        }
        match Side::new(float.style.boxes.float, direction) {
            Some(Side::Left) => left += widths.most.or_zero(),
            _ => right += widths.most.or_zero(),
        }
        most = most.max(left + right);
    }
    most
}

/// Whether a box has lines, and which.
pub(crate) fn of(source: &LayoutBox) -> Option<&Lines> {
    match &source.content {
        Content::Lines(lines) => Some(lines),
        _ => None,
    }
}

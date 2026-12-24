//! Lines of text, with inline boxes, boxes that stand like letters, and floating boxes:
//! CSS 2 §9.4.2, §9.5 and §10.8.

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use otf_browser_style::values::{
    AlignmentBaseline, BaselineShift, LineHeight, Overflow, TextDirection,
};
use otf_browser_style::{BoxStyle, Computed};

use crate::block::{Flow, Inner};
use crate::boxes::{Content, Item, LayoutBox, Lines};
use crate::engine::{self, Answer, Cx, Room, Widths};
use crate::floats::{Side, cleared};
use crate::positioned::{self, Waiting};
use crate::sizes::{Edges, margins, widths_outside};
use crate::text::{InlineBox, Line, MAX_TEXT, Metrics, Paragraph, Piece, PieceKind, Prepared};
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
    /// The boxes in it that are laid out by one further out.
    waiting: Arc<[Waiting]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    Top,
    Bottom,
}

/// A paragraph, and what its parts are for.
struct Text<'a> {
    prepared: Rc<dyn Prepared + 'a>,
    pieces: Vec<Part>,
    objects: Vec<Option<Object>>,
    boxes: Vec<InlinePart>,
    /// Inline boxes with nothing in them.
    empty: VecDeque<InlinePart>,
    /// Floating boxes, and where they are.
    floats: VecDeque<Apart>,
    /// The same for absolutely positioned ones.
    waiting: VecDeque<Apart>,
    /// How long the text is.
    length: usize,
    /// Whether it ends with a line break, so that what follows is below its last line.
    ends_with_break: bool,
    /// How far the first line is moved in.
    indent: Length,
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
    metrics: Metrics,
}

/// An inline box, or a part of one that blocks have cut.
#[derive(Clone)]
struct InlinePart {
    id: BoxId,
    range_start: usize,
    range_end: usize,
    /// When it begins and ends among the other things in the lines.
    opened: usize,
    closed: usize,
    start: [Length; 3],
    end: [Length; 3],
    border: Sides,
    padding: Sides,
    raise: Length,
    metrics: Metrics,
    /// The height that it has in a line.
    line: Length,
}

impl InlinePart {
    /// What it is in a line, and how far that reaches above its baseline.
    fn fragment(&self, width: Length) -> (Length, Fragment) {
        let above = self.metrics.ascent + self.padding.top + self.border.top;
        let below = self.metrics.descent + self.padding.bottom + self.border.bottom;
        let height = above + below;
        let mut fragment = Fragment::new(self.id, Size { width, height });
        fragment.border = self.border;
        fragment.padding = self.padding;
        (above, fragment)
    }
}

/// How a box in a line stands to the one around it.
struct Around {
    raise: Length,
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
        BaselineShift::Length(length) => Length::of(length, line_height(style, own)),
        BaselineShift::Top => return Err(Edge::Top),
        BaselineShift::Bottom => return Err(Edge::Bottom),
        BaselineShift::Center => Length::ZERO,
    };
    Ok(around.raise + aligned + shift)
}

fn line_height(style: &Computed, own: Metrics) -> Length {
    match style.font.line_height {
        LineHeight::Normal => own.line,
        LineHeight::Number(number) => Length::from_px(number * style.font.size.0),
        LineHeight::Length(length) => Length::from_px(length),
    }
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
        let around = |style: &Computed, raise| Around {
            raise,
            metrics: cx.text.metrics(style),
            size: style.font.size.0,
        };
        let is_rtl = source.style.direction.direction == TextDirection::Rtl;
        let mut open: Vec<(usize, Around)> = Vec::new();
        let root = around(&source.style, Length::ZERO);
        let mut text = Self {
            prepared: Rc::new(Nothing),
            pieces: Vec::new(),
            objects: Vec::new(),
            boxes: Vec::new(),
            empty: VecDeque::new(),
            floats: VecDeque::new(),
            waiting: VecDeque::new(),
            length: lines.text.len(),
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
                    let line = line_height(&inner.style, metrics);
                    // §10.8.1: the box that is aligned is as high as its line height.
                    let half = (line - metrics.ascent - metrics.descent).half();
                    let ascent = metrics.ascent + half;
                    let raise = raise_of(&inner.style, metrics, outside, ascent, line - ascent);
                    let left = [margin.left, edges.border.left, edges.padding.left];
                    let right = [margin.right, edges.border.right, edges.padding.right];
                    let start = if is_rtl { right } else { left };
                    let part = InlinePart {
                        id,
                        range_start: at,
                        range_end: at,
                        opened: order,
                        closed: usize::MAX,
                        start: if *is_first { start } else { <_>::default() },
                        end: if is_rtl { left } else { right },
                        border: edges.border,
                        padding: edges.padding,
                        raise: raise.unwrap_or(outside.raise),
                        line,
                        metrics,
                    };
                    open.push((text.boxes.len(), around(&inner.style, part.raise)));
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
                Item::Text { range, .. } | Item::Break { range, .. } => {
                    at = range.end;
                    let raise = outside.raise;
                    pieces.push(Piece {
                        range: range.clone(),
                        kind: PieceKind::Text {
                            style: &inner.style,
                            raise,
                        },
                    });
                    text.pieces.push(Part {
                        id,
                        start: range.start,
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
                        let (mut ascent, mut below) = (Length::ZERO, Length::ZERO);
                        match raise {
                            Ok(raise) => {
                                object.ascent += raise;
                                (ascent, below) = (object.ascent, descent - raise);
                            }
                            Err(edge) => object.edge = Some(edge),
                        }
                        PieceKind::Object {
                            width: object.width.or_zero(),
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

        // Boxes with nothing in them are of no interest to the text.
        let is_empty = |part: &InlinePart| part.range_start == part.range_end;
        text.empty = (text.boxes.iter().filter(|part| is_empty(part)))
            .cloned()
            .collect();
        text.boxes.retain(|part| !is_empty(part));
        let boxes = text.boxes.iter().map(|part| InlineBox {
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
            lines.text.len().saturating_add(lines.items.len())
        });
        if cx.is_over() {
            return None;
        }
        text.prepared = cx.text.prepare(&paragraph)?.into();
        Some(text)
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
        for (place, ..) in &line.boxes {
            let Some(part) = self.boxes.get(*place) else {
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

fn sum(lengths: [Length; 3]) -> Length {
    lengths.into_iter().fold(Length::ZERO, |all, one| all + one)
}

/// A paragraph without lines.
struct Nothing;

impl Prepared for Nothing {
    fn least_width(&self) -> Length {
        Length::ZERO
    }

    fn line(&self, _: usize, _: Length, _: Length) -> Option<Line> {
        None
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
        // A flexbox stands on its first line, and does so also if it clips.
        let is_flexbox = child.is_flexbox();
        let baseline = fragment.baselines.filter(|_| is_flexbox || !clips);
        let baseline = baseline.map(|(first, last)| if is_flexbox { first } else { last });
        objects.push(Object {
            margin,
            width: fragment.size.width + margin.across(),
            height,
            ascent: baseline.map_or(height, |line| margin.top + line),
            edge: None,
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
    'lines: while at < length {
        for id in later.drain(..) {
            flow.add_float(cx, id, inner).await;
        }
        // Those at the start of the line do not depend on what is in it.
        while let Some(&Apart { id, byte, .. }) = text.floats.front()
            && byte <= at
        {
            text.floats.pop_front();
            flow.add_float(cx, id, inner).await;
        }
        let mut y = flow.here();
        let mut gap = flow.gap(y, y, inner);
        let line = 'again: loop {
            cx.charge(64);
            let x = gap.left - flow.x;
            let Some(line) = text.prepared.line(at, x, gap.width().or_zero()) else {
                // Nothing can be set here, which leaves the boxes.
                break 'lines;
            };
            // A long line that is tried again and again is a lot of work. Each part of an
            // inline box counts like a question, as it becomes a fragment.
            cx.charge(line.next.saturating_sub(at));
            cx.charge(line.boxes.len().saturating_mul(16));
            cx.go_on().await;
            let line = text.with_edges(line, at);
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
            {
                text.floats.pop_front();
                if later.is_empty()
                    && let Some(float) = flow.ask_float(cx, id, inner).await
                {
                    // Spaces at the end of a line take no room.
                    let before = text.width_before(&line, at, byte, order).min(line.width);
                    if before + indent + float.width() <= gap.width() {
                        flow.place_float(cx, float, y, inner);
                        // The line has less room now.
                        gap = flow.gap(y, y, inner);
                        continue 'again;
                    }
                }
                later.push(id);
            }
            break line;
        };
        let top = y - flow.base();
        text.put(cx, &line, at, top, inner, flow);
        flow.end = top + line.height;
        text.leave_waiting(cx, lines, &line, at, top, inner, flow);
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
    /// Whether something at a byte of the text is in the line that begins at another.
    fn is_in(&self, byte: usize, line: &Line, at: usize) -> bool {
        byte <= at || byte < line.next || line.next >= self.length
    }

    /// Makes room in a line for its inline boxes, which count also without text of their
    /// own, and for the boxes at its top and bottom.
    fn with_edges(&self, mut line: Line, at: usize) -> Line {
        let (mut above, mut below) = (line.baseline, line.height - line.baseline);
        let inline = line
            .boxes
            .iter()
            .filter_map(|(place, ..)| self.boxes.get(*place));
        let empty = self.empty.iter();
        let empty = empty.take_while(|part| self.is_in(part.range_start, &line, at));
        for part in inline.chain(empty) {
            let Metrics {
                ascent, descent, ..
            } = part.metrics;
            let half = (part.line - ascent - descent).half();
            above = above.max(part.raise + ascent + half);
            below = below.max(part.line - half - ascent - part.raise);
        }
        for wanted in [Edge::Top, Edge::Bottom] {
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
        for run in &mut line.runs {
            run.baseline += down;
            for glyph in &mut run.glyphs {
                glyph.y += down;
            }
        }
        line
    }

    /// Notes the absolutely positioned boxes in a line that was just put.
    #[allow(clippy::too_many_arguments, reason = "they all say where the line is")]
    fn leave_waiting(
        &mut self,
        cx: &Cx<'_>,
        lines: &Lines,
        line: &Line,
        at: usize,
        top: Length,
        inner: &Inner,
        flow: &mut Flow,
    ) {
        let last = line.next.checked_sub(1);
        let breaks = last.and_then(|last| lines.text.as_bytes().get(last)) == Some(&b'\n');
        while let Some(&Apart { id, byte, order }) = self.waiting.front()
            && (byte < line.next || byte == line.next && !breaks)
            && !cx.is_over()
        {
            self.waiting.pop_front();
            let Some(child) = cx.boxes.get(id) else {
                continue;
            };
            let is_rtl = inner.is_rtl();
            let place = if child.style.was_inline {
                cx.charge(line.next.saturating_sub(at));
                cx.charge(line.boxes.len());
                let before = self.width_before(line, at, byte, order).min(line.width);
                let x = if is_rtl {
                    line.x + line.width - before
                } else {
                    line.x + before
                };
                (x, top)
            } else {
                // A block would go below what is before it in the line.
                let y = if byte > at { top + line.height } else { top };
                (if is_rtl { inner.width } else { Length::ZERO }, y)
            };
            flow.wait_at(cx, id, child, place, inner);
        }
    }

    /// Puts a line, which begins at a byte of the text, `top` below that of the box.
    fn put(
        &mut self,
        cx: &Cx<'_>,
        line: &Line,
        at: usize,
        top: Length,
        inner: &Inner,
        flow: &mut Flow,
    ) {
        let baseline = top + line.baseline;
        let first = flow.baselines.map_or(baseline, |(first, _)| first);
        flow.baselines = Some((first, baseline));
        flow.follows.left = flow.follows.left.min(inner.left + line.x);
        flow.follows.right = flow.follows.right.max(inner.left + line.x + line.width);
        flow.follows.bottom = flow.follows.bottom.max(top + line.height);
        let mut put = |x: Length, y: Length, margin: Sides, fragment: Arc<Fragment>| {
            let child = cx.boxes.get(fragment.source);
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

        for &(place, left, right) in &line.boxes {
            let Some(part) = self.boxes.get(place) else {
                continue;
            };
            let (above, fragment) = part.fragment(right - left);
            let y = baseline - part.raise - above;
            put(left, y, Sides::default(), Arc::new(fragment));
        }
        while let Some(part) = self.empty.front()
            && self.is_in(part.range_start, line, at)
            && !cx.is_over()
        {
            // Fonts takes no empty boxes yet, so its margins, borders and padding take no
            // room across.
            let (above, fragment) = part.fragment(Length::ZERO);
            let y = baseline - part.raise - above;
            cx.charge(line.next.saturating_sub(at));
            cx.charge(line.boxes.len());
            let before = self.width_before(line, at, part.range_start, part.opened);
            self.empty.pop_front();
            let x = if inner.is_rtl() {
                line.x + line.width - before
            } else {
                line.x + before
            };
            put(x, y, Sides::default(), Arc::new(fragment));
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
                None => baseline - object.ascent,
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

/// How wide the lines in a box are. Percentages are of nothing yet.
pub(crate) async fn widths<'a>(cx: &Cx<'a>, source: &'a LayoutBox, lines: &'a Lines) -> Widths {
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
                let widths = widths_outside(cx, id, child).await;
                for (list, width) in objects.iter_mut().zip([widths.least, widths.most]) {
                    list.push(Object {
                        fragment: None,
                        waiting: Arc::default(),
                        margin: Sides::default(),
                        width,
                        height: Length::ZERO,
                        ascent: Length::ZERO,
                        edge: None,
                    });
                }
            }
            Item::Apart(_) if !child.is_positioned() => {
                floats.push((widths_outside(cx, id, child).await, child));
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
        all.least = all.least.max(text.prepared.least_width());
    }
    if has_objects {
        text = Text::new(cx, source, lines, Length::ZERO, wide);
    }

    // Each line that ends with a break, or with the text, has the floating boxes in it
    // beside it.
    let mut floats = floats.into_iter();
    let (mut at, length) = (0, lines.text.len());
    if let Some(text) = &mut text {
        while at < length
            && let Some(line) = text.prepared.line(at, Length::ZERO, Length::MAX)
            && line.next > at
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

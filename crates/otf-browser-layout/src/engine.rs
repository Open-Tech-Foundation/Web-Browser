//! Asks boxes what they come to, one at a time, and keeps the answers.
//!
//! Each answer is worked out by an `async` function, and asking for another one is an
//! `.await`. [`Engine::run`] holds those that wait in a list. So a page can have many
//! boxes inside each other without the stack growing.

use std::cell::{Cell, RefCell};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use crate::boxes::{BoxTree, Content, LayoutBox};
use crate::floats::{FloatBox, Floats};
use crate::positioned::{Justify, Waiting};
use crate::text::{TextError, TextMeasure};
use crate::{
    BoxId, Change, Fragment, Length, LimitReached, Sides, Size, Source, block, flex, grid,
    replaced, sizes, table,
};

/// How many questions may wait for each other.
const MAX_DEPTH: usize = 16_384;
/// How many answers are kept for each box.
const MAX_KEPT: usize = 4;
/// How much memory the boxes and all answers may take, in bytes, as far as it is counted.
/// That is not measured, so that a page ends in the same way everywhere.
const MAX_MEMORY: usize = 1 << 30;
/// Work is counted in parts of a question.
const QUESTION: u64 = 16;

/// All that a box may know of what is around it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Room {
    /// How wide the box can be, without its margins.
    pub width: Length,
    /// The width of what is around it, which percentages are of.
    pub around_width: Length,
    /// The same for the height, if that is known before the box is laid out.
    pub around_height: Option<Length>,
    /// Whether that height will only be known once this is laid out: it is that of a cell
    /// of a table, which gets as high as it needs first.
    pub awaits_height: bool,
    /// The height with borders that `stretch` stands for, if that is not all of the one
    /// around it but for the margins.
    pub fill_height: Option<Length>,
    /// Its size, borders included, if that is already decided.
    pub decided_width: Option<Length>,
    pub decided_height: Option<Length>,
    /// Whether the decided height is not known to what is in the box, so that percentages
    /// cannot be of it.
    pub is_open: bool,
    /// Whether the height is that of what is in it, whatever its style says.
    pub ignores_height: bool,
    /// Whether an automatic width is that of what is in it, as far as there is room.
    pub fits: bool,
    /// Where it goes across in its room, if its style says so.
    pub justify: Option<Justify>,
    /// What only counts for a cell of a table.
    pub cell: Option<CellRoom>,
    /// Whether text around it runs from right to left, so that it begins on the right.
    pub is_rtl: bool,
    /// The margins above it that can still collapse with some in it, its own included.
    pub margins: Margins,
    /// How far below the beginning of the room its top edge is, if that is decided.
    pub place: Option<Length>,
    /// On which sides there are floating boxes that move with its top edge, because only
    /// margins are between them.
    pub adjoins: (bool, bool),
    /// The floating boxes that can reach in, seen from the top left of the room, before
    /// all margins.
    pub floats: Floats,
}

/// What a table tells one of its cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CellRoom {
    /// Its borders, which it can share with others.
    pub border: Sides,
    /// Whether percentages in it are of its height, once that is known.
    pub has_height: bool,
    /// How far what is in it is moved down.
    pub shift: Length,
}

impl Room {
    /// Whether the answer to the one is also that to the other.
    fn is_same(&self, other: &Self, looked_from: Option<Length>) -> bool {
        let key = |room: &Self| {
            (
                (room.width, room.around_width),
                (room.around_height, room.fill_height, room.awaits_height),
                (room.decided_width, room.decided_height, room.fits),
                (room.is_open, room.ignores_height, room.cell, room.justify),
                (room.is_rtl, room.margins, room.place, room.adjoins),
            )
        };
        key(self) == key(other)
            && looked_from.is_none_or(|from| self.floats.is_same(&other.floats, from))
    }
}

/// Margins that collapse with each other: the largest and the most negative one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Margins {
    most: Length,
    least: Length,
}

impl Margins {
    pub fn add(&mut self, margin: Length) {
        self.most = self.most.max(margin);
        self.least = self.least.min(margin);
    }

    /// How far they push.
    pub fn length(self) -> Length {
        self.most + self.least
    }
}

/// What a box comes to.
#[derive(Clone, Debug)]
pub(crate) struct Answer {
    pub fragment: Arc<Fragment>,
    /// How far its top edge is below where the room began. There is none if nothing in
    /// it keeps the margins above and below it apart.
    pub top: Option<Length>,
    /// The margins at its end that can still collapse with those that follow. If there is
    /// no `top`, those above are in it.
    pub margins: Margins,
    /// The floating boxes in it that others have to make room for, seen like those that
    /// reach in.
    pub floats: Arc<[FloatBox]>,
    /// The `top` that was used to place things in it, if any was. If the real one is
    /// another, it has to be asked again.
    pub place: Option<Length>,
    /// The same as in the room, for what follows. It only counts if there is no `top`.
    pub adjoins: (bool, bool),
    /// The highest place from which it matters what floating boxes there are.
    pub looked_from: Option<Length>,
    /// The boxes in it that are laid out by one further out.
    pub waiting: Arc<[Waiting]>,
    /// How high it would be with borders if only what is in it counted.
    pub content: Length,
}

impl Answer {
    /// One that has nothing to do with floating boxes or the margins below.
    pub fn new(fragment: Fragment, top: Option<Length>) -> Self {
        Self {
            content: fragment.size.height,
            fragment: Arc::new(fragment),
            top,
            margins: Margins::default(),
            floats: Arc::default(),
            place: None,
            adjoins: (false, false),
            looked_from: None,
            waiting: Arc::default(),
        }
    }
}

/// How wide what is in a box is, without the padding and borders of the box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Widths {
    /// The least that it fits in.
    pub least: Length,
    /// What it takes if there is room for all of it.
    pub most: Length,
}

/// An answer, and what it was asked for.
#[derive(Debug)]
struct KeptAnswer {
    room: Room,
    answer: Answer,
    /// About how much memory it takes.
    memory: usize,
}

impl KeptAnswer {
    fn new(room: Room, answer: Answer) -> Self {
        let mut memory = size_of::<Self>()
            .saturating_add(size_of_val(&*answer.floats))
            .saturating_add(size_of_val(&*answer.waiting));
        // The fragments that nothing else has, such as those of lines.
        let mut rest = vec![&answer.fragment];
        while let Some(fragment) = rest.pop() {
            let glyphs = fragment
                .text
                .as_ref()
                .map_or(0, |run| size_of_val(&*run.glyphs));
            memory = memory
                .saturating_add(size_of::<Fragment>())
                .saturating_add(size_of_val(&*fragment.children))
                .saturating_add(glyphs);
            let children = fragment.children.iter().map(|child| &child.fragment);
            rest.extend(children.filter(|child| Arc::strong_count(child) == 1));
        }
        Self {
            room,
            answer,
            memory,
        }
    }
}

/// The answers of a box.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    /// For what is known of the box.
    widths: Vec<(Known, Widths)>,
    /// The last one is the newest.
    answers: Vec<KeptAnswer>,
    /// The last batch of changes in which they were thrown away.
    forgotten: u64,
}

/// The boxes of a page, and where they are.
#[derive(Debug)]
pub struct Layout {
    boxes: BoxTree,
    kept: Vec<Kept>,
    /// Counts how often boxes were made.
    built: u64,
    /// Counts the batches of changes.
    batch: u64,
}

impl Layout {
    /// Makes the boxes of a page.
    ///
    /// # Errors
    ///
    /// [`LimitReached::Boxes`].
    pub fn new(source: &Source<'_>) -> Result<Self, LimitReached> {
        Ok(Self {
            boxes: BoxTree::new(source)?,
            kept: Vec::new(),
            built: 1,
            batch: 0,
        })
    }

    /// The boxes, which the fragments name.
    #[must_use]
    pub fn boxes(&self) -> &BoxTree {
        &self.boxes
    }

    /// Follows changes of the document and the styles.
    ///
    /// # Errors
    ///
    /// [`LimitReached::Boxes`]. After that the layout is of no use.
    pub fn change(&mut self, source: &Source<'_>, changes: &[Change]) -> Result<(), LimitReached> {
        self.batch = self.batch.saturating_add(1);
        let outdated = self.boxes.change(source, changes, &mut self.built)?;
        for id in &outdated.made {
            if let Some(kept) = kept_mut(&mut self.kept, *id) {
                *kept = Kept::default();
            }
        }
        for id in outdated.boxes {
            let mut next = Some(id);
            while let Some(id) = next {
                if let Some(kept) = kept_mut(&mut self.kept, id) {
                    if kept.forgotten == self.batch {
                        break;
                    }
                    *kept = Kept {
                        forgotten: self.batch,
                        ..Kept::default()
                    };
                }
                next = self.boxes.get(id).and_then(|b| b.parent);
            }
        }
        Ok(())
    }

    /// Lays the page out in a window. `work` is how much may be done, a question being 1.
    ///
    /// The fragment is that of the window. The same page, window and styles always give
    /// the same one, whatever was laid out before, and take the same memory at most.
    ///
    /// # Errors
    ///
    /// [`LimitReached`].
    pub fn run(
        &mut self,
        window: Size,
        text: &dyn TextMeasure,
        work: u64,
    ) -> Result<Arc<Fragment>, LimitReached> {
        self.kept.resize_with(self.boxes.boxes.len(), Kept::default);
        let had_answers = self.kept.iter().any(|kept| !kept.answers.is_empty());
        let result = self.run_once(window, text, work);
        if had_answers && result == Err(LimitReached::Memory) {
            // Those from before may be of no more use.
            self.kept.fill_with(Kept::default);
            return self.run_once(window, text, work);
        }
        result
    }

    fn run_once(
        &mut self,
        window: Size,
        text: &dyn TextMeasure,
        work: u64,
    ) -> Result<Arc<Fragment>, LimitReached> {
        let answers = self.kept.iter().flat_map(|kept| &kept.answers);
        let held = answers.fold(size_of_val(&*self.boxes.boxes), |sum, kept| {
            sum.saturating_add(kept.memory)
        });
        let room = Room {
            width: window.width,
            around_width: window.width,
            around_height: Some(window.height),
            decided_width: Some(window.width),
            decided_height: Some(window.height),
            ..Room::default()
        };
        let engine = Rc::new(Engine {
            boxes: &self.boxes,
            text,
            kept: RefCell::new(&mut self.kept),
            next: RefCell::new(None),
            answer: RefCell::new(None),
            widths: Cell::new(None),
            work: Cell::new(work.saturating_mul(QUESTION)),
            held: Cell::new(0),
            limit: Cell::new(None),
        });
        engine.hold(held);
        engine.run(self.boxes.root, room)
    }
}

fn kept_mut(kept: &mut [Kept], id: BoxId) -> Option<&mut Kept> {
    kept.get_mut(usize::try_from(id.0).ok()?)
}

/// Works out one answer, and leaves it in the engine.
type Task<'a> = Pin<Box<dyn Future<Output = ()> + 'a>>;

/// What the functions of a layout share.
pub(crate) struct Engine<'a> {
    pub boxes: &'a BoxTree,
    pub text: &'a dyn TextMeasure,
    kept: RefCell<&'a mut Vec<Kept>>,
    /// The question that was just asked.
    next: RefCell<Option<Task<'a>>>,
    /// The answer to the last question, if it was for a layout.
    answer: RefCell<Option<Answer>>,
    /// The same, if it was for widths.
    widths: Cell<Option<Widths>>,
    /// How much may still be done, in parts of a question.
    work: Cell<u64>,
    /// How much memory is counted, in bytes.
    held: Cell<usize>,
    /// The first limit that was reached.
    limit: Cell<Option<LimitReached>>,
}

/// How the functions hold it.
pub(crate) type Cx<'a> = Rc<Engine<'a>>;

impl<'a> Engine<'a> {
    fn run(self: Rc<Self>, id: BoxId, room: Room) -> Result<Arc<Fragment>, LimitReached> {
        let mut context = Context::from_waker(Waker::noop());
        let mut waiting: Vec<Task<'a>> = vec![Box::pin(answer(Rc::clone(&self), id, room))];
        while let Some(last) = waiting.last_mut() {
            if last.as_mut().poll(&mut context).is_ready() {
                waiting.pop();
            } else if let Some(next) = self.next.take() {
                if waiting.len() >= MAX_DEPTH {
                    return Err(LimitReached::Depth);
                }
                waiting.push(next);
            } else {
                // It waits, and asked nothing: a limit was reached.
                return Err(self.limit.get().unwrap_or(LimitReached::Work));
            }
        }
        // What reached a limit at the very end may have left something out.
        if let Some(limit) = self.limit.get() {
            return Err(limit);
        }
        let answer = self.answer.take().ok_or(LimitReached::Work)?;
        Ok(answer.fragment)
    }

    /// Counts a question. False if there may be no more.
    fn count(&self) -> bool {
        self.spend(QUESTION);
        !self.is_over()
    }

    fn spend(&self, steps: u64) {
        let left = self.work.get().checked_sub(steps);
        self.work.set(left.unwrap_or(0));
        if left.is_none() {
            self.stop(LimitReached::Work);
        }
    }

    /// What the text engine has answered. Too much work for it is too much for the page.
    pub fn text_answer<T>(&self, answer: Result<T, TextError>) -> Option<T> {
        if answer.as_ref().err() == Some(&TextError::TooMuchWork) {
            self.stop(LimitReached::Work);
        }
        answer.ok()
    }

    fn stop(&self, limit: LimitReached) {
        self.limit.set(self.limit.get().or(Some(limit)));
    }

    /// Counts work that is not a question. 16 steps are as much as one.
    pub fn charge(&self, steps: usize) {
        self.spend(u64::try_from(steps).unwrap_or(u64::MAX));
    }

    /// Counts memory that is kept.
    pub fn hold(&self, bytes: usize) {
        let held = self.held.get().saturating_add(bytes);
        self.held.set(held);
        if held > MAX_MEMORY {
            self.stop(LimitReached::Memory);
        }
    }

    /// Counts that memory was given back.
    pub fn release(&self, bytes: usize) {
        self.held.set(self.held.get().saturating_sub(bytes));
    }

    /// Whether a limit was reached.
    pub fn is_over(&self) -> bool {
        self.limit.get().is_some()
    }

    /// Goes on only if there may be more work. Otherwise it waits for nothing, which ends
    /// the layout. Whatever counts its work in a loop has to wait for this in it.
    pub async fn go_on(&self) {
        std::future::poll_fn(|_| {
            if self.is_over() {
                Poll::Pending
            } else {
                Poll::Ready(())
            }
        })
        .await;
    }

    fn kept<T>(&self, id: BoxId, read: impl FnOnce(&mut Kept) -> T) -> Option<T> {
        kept_mut(&mut self.kept.borrow_mut(), id).map(read)
    }
}

/// Memory that is counted as long as this exists.
pub(crate) struct Held<'a> {
    cx: Cx<'a>,
    bytes: usize,
}

impl<'a> Held<'a> {
    pub fn new(cx: &Cx<'a>, bytes: usize) -> Self {
        cx.hold(bytes);
        Self {
            cx: Rc::clone(cx),
            bytes,
        }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.cx.release(self.bytes);
    }
}

/// Lays a box out in a room.
pub(crate) fn lay_out<'c, 'a>(cx: &'c Cx<'a>, id: BoxId, mut room: Room) -> LayOut<'c, 'a> {
    // Questions that only differ in what does not matter have the same answer.
    if !cx.boxes.get(id).is_some_and(LayoutBox::uses_height_around) {
        room.around_height = None;
        room.fill_height = None;
        room.awaits_height = false;
    }
    LayOut {
        cx,
        id,
        room,
        is_asked: false,
    }
}

/// See [`lay_out`].
pub(crate) struct LayOut<'c, 'a> {
    cx: &'c Cx<'a>,
    id: BoxId,
    room: Room,
    is_asked: bool,
}

impl Future for LayOut<'_, '_> {
    type Output = Answer;

    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Answer> {
        let (cx, id) = (self.cx, self.id);
        if self.is_asked {
            return cx.answer.take().map_or(Poll::Pending, Poll::Ready);
        }
        if !cx.count() {
            return Poll::Pending;
        }
        let kept = cx.kept(id, |kept| {
            let is_same =
                |kept: &&KeptAnswer| kept.room.is_same(&self.room, kept.answer.looked_from);
            let at = kept.answers.iter().position(|kept| is_same(&kept))?;
            // The one that was not asked for the longest goes first.
            kept.answers.get_mut(at..)?.rotate_left(1);
            kept.answers.last().map(|kept| kept.answer.clone())
        });
        if let Some(answer) = kept.flatten() {
            return Poll::Ready(answer);
        }
        self.is_asked = true;
        let room = std::mem::take(&mut self.room);
        *cx.next.borrow_mut() = Some(Box::pin(answer(Rc::clone(cx), id, room)));
        Poll::Pending
    }
}

/// Asks how wide what is in a box is. `height` is that of its content, if that is known
/// before: percentages of it can count.
pub(crate) fn widths<'c, 'a>(
    cx: &'c Cx<'a>,
    id: BoxId,
    height: Option<Length>,
) -> AskWidths<'c, 'a> {
    AskWidths {
        cx,
        id,
        known: (height, None),
        is_asked: false,
    }
}

/// The same, if the width of what is around it is known, which percentages are of. Few
/// boxes need that to tell how wide their content is, and for others it is left out, so
/// that more questions are the same.
pub(crate) fn widths_within<'c, 'a>(
    cx: &'c Cx<'a>,
    id: BoxId,
    height: Option<Length>,
    around: Length,
) -> AskWidths<'c, 'a> {
    let uses = (cx.boxes.get(id)).is_some_and(LayoutBox::uses_width_around);
    AskWidths {
        cx,
        id,
        known: (height, uses.then_some(around)),
        is_asked: false,
    }
}

/// The height of the content of a box, and the width of what is around it, if known.
type Known = (Option<Length>, Option<Length>);

/// See [`widths`].
pub(crate) struct AskWidths<'c, 'a> {
    cx: &'c Cx<'a>,
    id: BoxId,
    known: Known,
    is_asked: bool,
}

impl Future for AskWidths<'_, '_> {
    type Output = Widths;

    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Widths> {
        let (cx, id, known) = (self.cx, self.id, self.known);
        if self.is_asked {
            return cx.widths.take().map_or(Poll::Pending, Poll::Ready);
        }
        if !cx.count() {
            return Poll::Pending;
        }
        let kept = cx.kept(id, |kept| {
            let mut all = kept.widths.iter();
            all.find(|(of, _)| *of == known).map(|(_, widths)| *widths)
        });
        if let Some(widths) = kept.flatten() {
            return Poll::Ready(widths);
        }
        self.is_asked = true;
        *cx.next.borrow_mut() = Some(Box::pin(work_out_widths(Rc::clone(cx), id, known)));
        Poll::Pending
    }
}

/// Works out what [`lay_out`] asks: this is where the kinds of layout are told apart.
async fn answer(cx: Cx<'_>, id: BoxId, room: Room) {
    let is_replaced = (cx.boxes.get(id)).is_some_and(|b| matches!(b.content, Content::Replaced(_)));
    let answer = if is_replaced {
        replaced::lay_out(&cx, id, room.clone()).await
    } else if cx.boxes.get(id).is_some_and(LayoutBox::is_flexbox) {
        flex::lay_out(&cx, id, room.clone()).await
    } else if cx.boxes.get(id).is_some_and(LayoutBox::is_table) {
        table::lay_out(&cx, id, room.clone()).await
    } else if cx.boxes.get(id).is_some_and(LayoutBox::is_grid) {
        grid::lay_out(&cx, id, room.clone()).await
    } else {
        block::lay_out(&cx, id, room.clone()).await
    };
    let new = KeptAnswer::new(room, answer.clone());
    cx.hold(new.memory);
    cx.kept(id, |kept| {
        if kept.answers.len() >= MAX_KEPT {
            cx.release(kept.answers.remove(0).memory);
        }
        // Most boxes have only one.
        kept.answers.reserve_exact(1);
        kept.answers.push(new);
    });
    *cx.answer.borrow_mut() = Some(answer);
}

/// Works out what [`widths`] asks.
async fn work_out_widths(cx: Cx<'_>, id: BoxId, known: Known) {
    let height = known.0;
    let widths = if cx.boxes.get(id).is_some_and(LayoutBox::is_flexbox) {
        flex::widths_inside(&cx, id, height).await
    } else if cx.boxes.get(id).is_some_and(LayoutBox::is_table) {
        table::widths_inside(&cx, id).await
    } else if cx.boxes.get(id).is_some_and(LayoutBox::is_grid) {
        grid::widths_inside(&cx, id, known).await
    } else {
        sizes::widths_inside(&cx, id, height).await
    };
    cx.kept(id, |kept| {
        if kept.widths.len() >= MAX_KEPT {
            kept.widths.remove(0);
        }
        kept.widths.reserve_exact(1);
        kept.widths.push((known, widths));
    });
    cx.widths.set(Some(widths));
}

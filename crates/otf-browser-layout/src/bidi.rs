//! `unicode-bidi`: the characters that stand for it in the text of the lines.
//!
//! [CSS Writing Modes 4](https://drafts.csswg.org/css-writing-modes-4/#bidi-algo) says
//! which they are, and that they end before a line break and begin again after it.

use otf_browser_style::Computed;
use otf_browser_style::values::{TextDirection, UnicodeBidi};

use crate::BoxId;
use crate::boxes::{Item, Lines};
use crate::text::MAX_TEXT;

/// The Unicode Bidirectional Algorithm knows no more levels than this.
const MAX_LEVELS: usize = 125;

/// The characters around what is in a box.
#[derive(Clone, Copy, Debug)]
struct Codes {
    start: &'static str,
    end: &'static str,
}

impl Codes {
    fn new(style: &Computed, is_block: bool) -> Option<Self> {
        let is_rtl = style.direction.direction == TextDirection::Rtl;
        let codes = |start, end| Some(Self { start, end });
        match (style.boxes.unicode_bidi, is_rtl) {
            (UnicodeBidi::Override | UnicodeBidi::IsolateOverride, false) if is_block => {
                codes("\u{202d}", "\u{202c}")
            }
            (UnicodeBidi::Override | UnicodeBidi::IsolateOverride, true) if is_block => {
                codes("\u{202e}", "\u{202c}")
            }
            // The text of a block is by itself in any case.
            _ if is_block => None,
            (UnicodeBidi::Normal, _) => None,
            (UnicodeBidi::Embed, false) => codes("\u{202a}", "\u{202c}"),
            (UnicodeBidi::Embed, true) => codes("\u{202b}", "\u{202c}"),
            (UnicodeBidi::Isolate, false) => codes("\u{2066}", "\u{2069}"),
            (UnicodeBidi::Isolate, true) => codes("\u{2067}", "\u{2069}"),
            (UnicodeBidi::Override, false) => codes("\u{202d}", "\u{202c}"),
            (UnicodeBidi::Override, true) => codes("\u{202e}", "\u{202c}"),
            (UnicodeBidi::IsolateOverride, false) => codes("\u{2068}\u{202d}", "\u{202c}\u{2069}"),
            (UnicodeBidi::IsolateOverride, true) => codes("\u{2068}\u{202e}", "\u{202c}\u{2069}"),
            (UnicodeBidi::Plaintext, _) => codes("\u{2068}", "\u{2069}"),
        }
    }
}

/// A box that is open and has such characters.
#[derive(Debug)]
struct Around {
    id: BoxId,
    /// The box around it.
    outside: BoxId,
    codes: Codes,
    /// Where it begins among the items, if that is in these lines and not in earlier ones.
    order: Option<usize>,
}

/// The boxes that are open and have such characters. These are only written once there is
/// something in a box, so that empty ones make no line.
#[derive(Debug, Default)]
pub(crate) struct Bidi {
    around: Vec<Around>,
    /// How many of them have begun in the text since the last break.
    begun: usize,
}

impl Bidi {
    /// For what is right in a block.
    pub fn of_block(id: BoxId, style: &Computed) -> Self {
        let mut new = Self::default();
        new.add(id, id, style, true, Some(0));
        new
    }

    fn add(
        &mut self,
        id: BoxId,
        outside: BoxId,
        style: &Computed,
        is_block: bool,
        order: Option<usize>,
    ) {
        if let Some(codes) = Codes::new(style, is_block)
            && self.around.len() < MAX_LEVELS
        {
            self.around.push(Around {
                id,
                outside,
                codes,
                order,
            });
        }
    }

    /// An inline box begins with the next item.
    pub fn open(&mut self, id: BoxId, outside: BoxId, style: &Computed, lines: &Lines) {
        self.add(id, outside, style, false, Some(lines.items.len()));
    }

    /// The innermost inline box has ended.
    pub fn close(&mut self, id: BoxId, lines: &mut Lines) {
        if let Some(around) = self.around.pop_if(|around| around.id == id)
            && self.begun > self.around.len()
        {
            self.begun = self.around.len();
            let start = lines.text.len();
            lines.text.push_str(around.codes.end);
            let range = start..lines.text.len();
            let id = around.outside;
            lines.items.push(Item::Controls { id, range });
        }
    }

    /// The lines end here, or the paragraph, and the boxes go on after that.
    pub fn end(&mut self) {
        self.begun = 0;
        for around in &mut self.around {
            around.order = None;
        }
    }

    /// Something comes: writes what is before it.
    pub fn begin(&mut self, lines: &mut Lines) {
        // So much text is not laid out in any case.
        if self.begun == self.around.len() || lines.text.len() > MAX_TEXT {
            return;
        }
        let mut added = 0_usize;
        for around in self.around.get(self.begun..).unwrap_or_default() {
            let start = lines.text.len();
            lines.text.push_str(around.codes.start);
            let range = start..lines.text.len();
            let id = around.outside;
            // Before the box: what is in it alone tells where its edges are.
            if let Some(order) = around.order {
                let at = order.saturating_add(added).min(lines.items.len());
                lines.items.insert(at, Item::Controls { id, range });
                added = added.saturating_add(1);
            } else if let Some(Item::Controls { range: last, .. }) = lines.items.last_mut()
                && last.end == range.start
                && start > 0
                && added > 0
            {
                last.end = range.end;
            } else {
                lines.items.push(Item::Controls { id, range });
                added = added.saturating_add(1);
            }
        }
        self.begun = self.around.len();
    }

    /// Adds text that has been collapsed.
    pub fn add_text(&mut self, text: &str, id: BoxId, lines: &mut Lines) {
        for part in text.split_inclusive('\n') {
            if part != "\n" {
                self.begin(lines);
            }
            let start = lines.text.len();
            lines.text.push_str(part);
            let range = start..lines.text.len();
            match lines.items.last_mut() {
                Some(Item::Text { id: last, range: r }) if *last == id && r.end == start => {
                    r.end = range.end;
                }
                _ => lines.items.push(Item::Text { id, range }),
            }
            if part.ends_with('\n') {
                self.end();
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.around.is_empty()
    }
}

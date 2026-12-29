use std::hash::{DefaultHasher, Hash, Hasher};

use crate::foreign::{
    adjust_foreign_attributes, adjust_mathml_attributes, adjust_svg_attributes, adjust_svg_name,
};
use crate::parser::{Context, Options};
use crate::shape::{
    BUTTON_SCOPE, HTML_POINT, IMPLIED_END, IMPLIED_END_THOROUGH, LIST_SCOPE, SCOPE, SPECIAL, Shape,
    TABLE_SCOPE, TEXT_POINT,
};
use crate::sink::{LimitReached, Namespace, TreeSink};
use crate::token::{Doctype, Tag, Token};
use crate::tokenizer::Mode;

/// How many elements may be open. Searches look through all of them, so without a
/// limit the time for a page could grow with the square of its size.
const MAX_OPEN: usize = 1024;

/// How long the list of formatting elements may be. Its markers can outlive their
/// elements, so it needs a limit of its own.
const MAX_FORMATTING: usize = 16 * MAX_OPEN;

/// How many bytes of attributes may be copied, all together. Each paragraph can
/// ask for another copy of a formatting element, however large it is, so a small
/// page could fill the memory.
const MAX_COPIED: usize = 64 << 20;

const HEADINGS: &[&str] = &["h1", "h2", "h3", "h4", "h5", "h6"];
const TABLE_PARTS: &[&str] = &["table", "tbody", "tfoot", "thead", "tr"];

/// The standard's insertion modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Insertion {
    Initial,
    BeforeHtml,
    BeforeHead,
    InHead,
    InHeadNoscript,
    AfterHead,
    InBody,
    Text,
    InTable,
    InTableText,
    InCaption,
    InColumnGroup,
    InTableBody,
    InRow,
    InCell,
    InTemplate,
    AfterBody,
    InFrameset,
    AfterFrameset,
    AfterAfterBody,
    AfterAfterFrameset,
}

/// A token, with text split by how the modes treat it.
#[derive(Debug)]
enum Item<'a> {
    /// U+0000.
    Null,
    /// Only white space.
    Space(&'a str),
    /// Text that starts with something else, though it can have white space later.
    Characters(&'a str),
    Comment(String),
    Instruction(String, String),
    Doctype(Doctype),
    Start(Tag),
    End(String),
    EndOfFile,
}

/// What is left to do: nothing, or an item to be processed again, in the insertion
/// mode there is now.
type Step<'a> = Result<Option<Item<'a>>, LimitReached>;

const DONE: Step<'static> = Ok(None);

#[derive(Clone, Debug)]
struct Open<Node> {
    node: Node,
    shape: Shape,
}

/// An entry in the list of active formatting elements.
#[derive(Debug)]
enum Formatting<Node> {
    Marker,
    /// An element, the tag to make another one like it, and the tag's
    /// [`fingerprint`].
    Element(Node, Tag, u64),
}

/// A place for a node: in a parent, before a child of it or at the end.
#[derive(Clone, Copy, Debug)]
struct Place<Node> {
    parent: Node,
    before: Option<Node>,
}

/// The tree construction stage of the standard.
#[derive(Debug)]
pub(crate) struct TreeBuilder<S: TreeSink> {
    sink: S,
    scripting: bool,
    context: Option<Shape>,
    mode: Insertion,
    original_mode: Insertion,
    template_modes: Vec<Insertion>,
    /// The stack of open elements. The first is `<html>`.
    open: Vec<Open<S::Node>>,
    formatting: Vec<Formatting<S::Node>>,
    head: Option<Open<S::Node>>,
    form: Option<S::Node>,
    table_text: String,
    frameset_ok: bool,
    foster_parenting: bool,
    /// Drop a line feed if it comes next.
    skip_line_feed: bool,
    /// How many bytes of attributes have been copied.
    copied: usize,
    tokenizer_mode: Option<Mode>,
    done: bool,
}

impl<S: TreeSink> TreeBuilder<S> {
    pub(crate) fn new(sink: S, options: Options) -> Self {
        Self {
            sink,
            scripting: options.scripting,
            context: None,
            mode: Insertion::Initial,
            original_mode: Insertion::Initial,
            template_modes: Vec::new(),
            open: Vec::new(),
            formatting: Vec::new(),
            head: None,
            form: None,
            table_text: String::new(),
            frameset_ok: true,
            foster_parenting: false,
            skip_line_feed: false,
            copied: 0,
            tokenizer_mode: None,
            done: false,
        }
    }

    pub(crate) fn fragment(
        sink: S,
        context: &Context<S::Node>,
        options: Options,
    ) -> Result<(Self, S::Node), LimitReached> {
        let mut this = Self::new(sink, options);
        let shape = Shape::new(context.namespace, &context.name, &context.attributes);
        if shape.namespace == Namespace::Html {
            this.tokenizer_mode = match shape.name.as_str() {
                "title" | "textarea" => Some(Mode::Rcdata),
                "style" | "xmp" | "iframe" | "noembed" | "noframes" => Some(Mode::Rawtext),
                "noscript" if this.scripting => Some(Mode::Rawtext),
                "script" => Some(Mode::ScriptData),
                "plaintext" => Some(Mode::Plaintext),
                _ => None,
            };
        }
        if shape.is(&["template"]) {
            this.template_modes.push(Insertion::InTemplate);
        }
        this.context = Some(shape);
        this.form = context.form;
        let root = this.create(Namespace::Html, tag("html"))?;
        let node = root.node;
        this.push(root)?;
        this.reset_mode();
        Ok((this, node))
    }

    pub(crate) fn sink(&self) -> &S {
        &self.sink
    }

    pub(crate) fn into_sink(self) -> S {
        self.sink
    }

    pub(crate) fn is_done(&self) -> bool {
        self.done
    }

    /// How the tokeniser is to read on, if that changes.
    pub(crate) fn take_mode(&mut self) -> Option<Mode> {
        self.tokenizer_mode.take()
    }

    /// Whether the current node is SVG or MathML.
    pub(crate) fn is_in_foreign_content(&self) -> bool {
        self.adjusted_current()
            .is_some_and(|shape| shape.namespace != Namespace::Html)
    }

    pub(crate) fn process(&mut self, token: Token) -> Result<(), LimitReached> {
        let skip_line_feed = std::mem::take(&mut self.skip_line_feed);
        let item = match token {
            Token::Text(text) => {
                let text = match text.strip_prefix('\n') {
                    Some(rest) if skip_line_feed => rest,
                    _ => &text,
                };
                return self.process_text(text);
            }
            Token::Doctype(doctype) => Item::Doctype(doctype),
            Token::StartTag(tag) => Item::Start(tag),
            Token::EndTag(name) => Item::End(name),
            Token::Comment(text) => Item::Comment(text),
            Token::ProcessingInstruction { target, data } => Item::Instruction(target, data),
            Token::EndOfFile => Item::EndOfFile,
        };
        self.dispatch(item)
    }

    fn process_text(&mut self, text: &str) -> Result<(), LimitReached> {
        for (index, part) in text.split('\0').enumerate() {
            if index > 0 {
                self.dispatch(Item::Null)?;
            }
            let rest = part.trim_start_matches(is_space);
            let space = part.strip_suffix(rest).unwrap_or_default();
            if !space.is_empty() {
                self.dispatch(Item::Space(space))?;
            }
            if !rest.is_empty() {
                self.dispatch(Item::Characters(rest))?;
            }
        }
        Ok(())
    }

    /// The tree construction dispatcher.
    fn dispatch(&mut self, item: Item<'_>) -> Result<(), LimitReached> {
        let mut next = if self.is_foreign(&item) {
            self.foreign(item)?
        } else {
            Some(item)
        };
        while let Some(item) = next {
            next = self.html(self.mode, item)?;
        }
        Ok(())
    }

    fn is_foreign(&self, item: &Item<'_>) -> bool {
        let Some(shape) = self.adjusted_current() else {
            return false;
        };
        if shape.namespace == Namespace::Html {
            return false;
        }
        match item {
            Item::Start(tag) => {
                let name = tag.name.as_str();
                !(shape.has(TEXT_POINT) && !matches!(name, "mglyph" | "malignmark")
                    || shape.has(HTML_POINT)
                    || name == "svg"
                        && shape.namespace == Namespace::MathMl
                        && shape.name == "annotation-xml")
            }
            Item::Null | Item::Space(_) | Item::Characters(_) => {
                !shape.has(TEXT_POINT | HTML_POINT)
            }
            Item::EndOfFile => false,
            _ => true,
        }
    }

    /// The rules of an insertion mode.
    fn html<'a>(&mut self, mode: Insertion, item: Item<'a>) -> Step<'a> {
        match mode {
            Insertion::Initial => self.initial(item),
            Insertion::BeforeHtml => self.before_html(item),
            Insertion::BeforeHead => self.before_head(item),
            Insertion::InHead => self.in_head(item),
            Insertion::InHeadNoscript => self.in_head_noscript(item),
            Insertion::AfterHead => self.after_head(item),
            Insertion::InBody => self.in_body(item),
            Insertion::Text => self.text(item),
            Insertion::InTable => self.in_table(item),
            Insertion::InTableText => self.in_table_text(item),
            Insertion::InCaption => self.in_caption(item),
            Insertion::InColumnGroup => self.in_column_group(item),
            Insertion::InTableBody => self.in_table_body(item),
            Insertion::InRow => self.in_row(item),
            Insertion::InCell => self.in_cell(item),
            Insertion::InTemplate => self.in_template(item),
            Insertion::AfterBody => self.after_body(item),
            Insertion::InFrameset => self.in_frameset(item),
            Insertion::AfterFrameset => self.after_frameset(item),
            Insertion::AfterAfterBody => self.after_after_body(item),
            Insertion::AfterAfterFrameset => self.after_after_frameset(item),
        }
    }

    // The stack of open elements.

    fn current(&self) -> Option<&Shape> {
        self.open.last().map(|open| &open.shape)
    }

    fn current_is(&self, names: &[&str]) -> bool {
        self.current().is_some_and(|shape| shape.is(names))
    }

    fn adjusted_current(&self) -> Option<&Shape> {
        match &self.context {
            Some(context) if self.open.len() == 1 => Some(context),
            _ => self.current(),
        }
    }

    fn push(&mut self, open: Open<S::Node>) -> Result<(), LimitReached> {
        if self.open.len() >= MAX_OPEN {
            return Err(LimitReached::Depth);
        }
        self.open.push(open);
        Ok(())
    }

    fn position(&self, node: S::Node) -> Option<usize> {
        self.open.iter().rposition(|open| open.node == node)
    }

    fn last_open(&self, names: &[&str]) -> Option<usize> {
        self.open.iter().rposition(|open| open.shape.is(names))
    }

    /// Whether one of these is open, with none in between that has the mark.
    fn in_scope(&self, names: &[&str], scope: u16) -> bool {
        self.open
            .iter()
            .rev()
            .find(|open| open.shape.is(names) || open.shape.has(scope))
            .is_some_and(|open| open.shape.is(names))
    }

    /// Closes elements up to and including the last of these.
    fn pop_until(&mut self, names: &[&str]) {
        if let Some(index) = self.last_open(names) {
            self.open.truncate(index);
        }
    }

    /// Closes elements until the current one is one of these, or `<html>`.
    fn clear_to(&mut self, names: &[&str]) {
        while self
            .current()
            .is_some_and(|shape| !shape.is(names) && !shape.is(&["html"]))
        {
            self.open.pop();
        }
    }

    fn close_implied(&mut self, except: &[&str]) {
        while self
            .current()
            .is_some_and(|shape| shape.has(IMPLIED_END) && !shape.is(except))
        {
            self.open.pop();
        }
    }

    /// Closes the last of these, if one is in scope. Says whether it was.
    fn close_in_scope(&mut self, names: &[&str], scope: u16) -> bool {
        let found = self.in_scope(names, scope);
        if found {
            self.close_implied(names);
            self.pop_until(names);
        }
        found
    }

    fn close_p(&mut self) {
        self.close_in_scope(&["p"], BUTTON_SCOPE);
    }

    fn has_template(&self) -> bool {
        self.last_open(&["template"]).is_some()
    }

    fn is_parsing_template(&self) -> bool {
        self.has_template() || self.context.as_ref().is_some_and(|c| c.is(&["template"]))
    }

    /// "Reset the insertion mode appropriately".
    fn reset_mode(&mut self) {
        for (index, open) in self.open.iter().enumerate().rev() {
            let last = index == 0;
            let shape = match &self.context {
                Some(context) if last => context,
                _ => &open.shape,
            };
            if shape.namespace != Namespace::Html {
                continue;
            }
            self.mode = match shape.name.as_str() {
                "td" | "th" if !last => Insertion::InCell,
                "tr" => Insertion::InRow,
                "tbody" | "thead" | "tfoot" => Insertion::InTableBody,
                "caption" => Insertion::InCaption,
                "colgroup" => Insertion::InColumnGroup,
                "table" => Insertion::InTable,
                "template" => self
                    .template_modes
                    .last()
                    .copied()
                    .unwrap_or(Insertion::InBody),
                "head" if !last => Insertion::InHead,
                "body" => Insertion::InBody,
                "frameset" => Insertion::InFrameset,
                "html" if self.head.is_none() => Insertion::BeforeHead,
                "html" => Insertion::AfterHead,
                _ => continue,
            };
            return;
        }
        self.mode = Insertion::InBody;
    }

    // Making and placing nodes.

    fn create(&mut self, namespace: Namespace, tag: Tag) -> Result<Open<S::Node>, LimitReached> {
        let shape = Shape::new(namespace, &tag.name, &tag.attributes);
        let node = self
            .sink
            .create_element(namespace, tag.name, tag.attributes)?;
        Ok(Open { node, shape })
    }

    /// "The appropriate place for inserting a node", in the current node or in
    /// another open one.
    fn place(&mut self, target: Option<usize>) -> Result<Place<S::Node>, LimitReached> {
        let index = target.unwrap_or(self.open.len().saturating_sub(1));
        let Some(mut target) = self.open.get(index) else {
            return Ok(Place {
                parent: self.sink.document(),
                before: None,
            });
        };
        if self.foster_parenting && target.shape.is(TABLE_PARTS) {
            // What may not be in a table goes before it.
            let table = self.last_open(&["table", "template"]).unwrap_or(0);
            let Some(open) = self.open.get(table) else {
                return Ok(Place {
                    parent: target.node,
                    before: None,
                });
            };
            target = open;
            if open.shape.is(&["table"]) {
                if let Some(parent) = self.sink.parent(open.node) {
                    return Ok(Place {
                        parent,
                        before: Some(open.node),
                    });
                }
                target = self.open.get(table.saturating_sub(1)).unwrap_or(open);
            }
        }
        let parent = if target.shape.is(&["template"]) {
            self.sink.template_contents(target.node)?
        } else {
            target.node
        };
        Ok(Place {
            parent,
            before: None,
        })
    }

    /// Makes an element, puts it in its place and opens it.
    fn insert_element(&mut self, namespace: Namespace, tag: Tag) -> Result<S::Node, LimitReached> {
        let open = self.create(namespace, tag)?;
        let node = open.node;
        let place = self.place(None)?;
        self.sink.insert(node, place.parent, place.before);
        self.push(open)?;
        Ok(node)
    }

    fn insert(&mut self, tag: Tag) -> Result<S::Node, LimitReached> {
        self.insert_element(Namespace::Html, tag)
    }

    /// Inserts an element that has no contents.
    fn insert_void(&mut self, tag: Tag) -> Result<(), LimitReached> {
        self.insert(tag)?;
        self.open.pop();
        Ok(())
    }

    fn insert_text(&mut self, text: &str) -> Result<(), LimitReached> {
        let place = self.place(None)?;
        self.sink.insert_text(text, place.parent, place.before)
    }

    fn insert_comment(&mut self, text: String) -> Result<(), LimitReached> {
        // Never foster parented: that is only for what "in body" inserts, and it
        // sees no comments then.
        let place = self.place(None)?;
        self.sink.append_comment(text, place.parent)
    }

    fn insert_instruction(&mut self, target: String, data: String) -> Result<(), LimitReached> {
        let place = self.place(None)?;
        self.sink.append_instruction(target, data, place.parent)
    }

    /// Inserts an element that holds only text, and has the tokeniser read it so.
    fn insert_text_element(&mut self, tag: Tag, mode: Mode) -> Step<'static> {
        self.insert(tag)?;
        self.tokenizer_mode = Some(mode);
        self.original_mode = self.mode;
        self.mode = Insertion::Text;
        DONE
    }

    // The list of active formatting elements.

    fn formatting_position(&self, node: S::Node) -> Option<usize> {
        self.formatting
            .iter()
            .rposition(|entry| matches!(entry, Formatting::Element(other, ..) if *other == node))
    }

    /// Where the last formatting element of this name is, if there is one since the
    /// last marker.
    fn last_formatting(&self, name: &str) -> Option<(usize, S::Node)> {
        for (index, entry) in self.formatting.iter().enumerate().rev() {
            match entry {
                Formatting::Marker => return None,
                Formatting::Element(node, tag, _) if tag.name == name => {
                    return Some((index, *node));
                }
                Formatting::Element(..) => {}
            }
        }
        None
    }

    fn push_formatting(&mut self, entry: Formatting<S::Node>) -> Result<(), LimitReached> {
        if self.formatting.len() >= MAX_FORMATTING {
            return Err(LimitReached::Depth);
        }
        self.formatting.push(entry);
        Ok(())
    }

    /// Inserts a formatting element, and remembers it for when it is closed out of
    /// order.
    fn insert_formatting(&mut self, tag: Tag) -> Step<'static> {
        // Of four that are the same, the first is forgotten.
        let fingerprint = fingerprint(&tag);
        let mut same = 0_usize;
        let mut first = None;
        for (index, entry) in self.formatting.iter().enumerate().rev() {
            match entry {
                Formatting::Marker => break,
                Formatting::Element(_, other, print)
                    if *print == fingerprint && is_same(other, &tag) =>
                {
                    same = same.saturating_add(1);
                    first = Some(index);
                }
                Formatting::Element(..) => {}
            }
        }
        let node = self.insert(tag.clone())?;
        if let Some(first) = first.filter(|_| same >= 3) {
            self.formatting.remove(first);
        }
        self.push_formatting(Formatting::Element(node, tag, fingerprint))?;
        DONE
    }

    fn clear_formatting(&mut self) {
        while let Some(Formatting::Element(..)) = self.formatting.pop() {}
    }

    /// Opens again the formatting elements that were closed out of order.
    fn reconstruct_formatting(&mut self) -> Result<(), LimitReached> {
        let closed = self
            .formatting
            .iter()
            .rev()
            .take_while(|entry| match entry {
                Formatting::Marker => false,
                Formatting::Element(node, ..) => self.position(*node).is_none(),
            })
            .count();
        for index in self.formatting.len().saturating_sub(closed)..self.formatting.len() {
            if let Some(Formatting::Element(_, tag, _)) = self.formatting.get(index) {
                count_copy(&mut self.copied, tag)?;
                let new = self.insert(tag.clone())?;
                if let Some(Formatting::Element(node, ..)) = self.formatting.get_mut(index) {
                    *node = new;
                }
            }
        }
        Ok(())
    }

    /// The adoption agency algorithm, for a formatting element closed while others
    /// inside it are open: `<b>1<p>2</b>3</p>`.
    fn adopt(&mut self, name: &str) -> Result<(), LimitReached> {
        if let Some(current) = self.open.last()
            && current.shape.is(&[name])
            && self.formatting_position(current.node).is_none()
        {
            self.open.pop();
            return Ok(());
        }
        for _ in 0..8 {
            let Some((mut entry, element)) = self.last_formatting(name) else {
                self.end_other(name);
                return Ok(());
            };
            let Some(index) = self.position(element) else {
                self.formatting.remove(entry);
                return Ok(());
            };
            let mut above = self.open.iter().skip(index.saturating_add(1));
            if above.any(|open| open.shape.has(SCOPE)) {
                return Ok(());
            }
            let block = self
                .open
                .iter()
                .enumerate()
                .skip(index.saturating_add(1))
                .find(|(_, open)| open.shape.has(SPECIAL))
                .map(|(index, open)| (index, open.node));
            let Some((block_index, block)) = block else {
                self.open.truncate(index);
                self.formatting.remove(entry);
                return Ok(());
            };

            // Those between the two are made anew, one inside the other, with the
            // block in the innermost.
            let mut bookmark = entry;
            let mut moved = false;
            let mut last = block;
            let between = index.saturating_add(1)..block_index;
            for (count, node_index) in between.rev().enumerate() {
                let Some(node) = self.open.get(node_index).map(|open| open.node) else {
                    continue;
                };
                let mut position = self.formatting_position(node);
                if count >= 3
                    && let Some(place) = position.take()
                {
                    self.formatting.remove(place);
                    if place < bookmark {
                        bookmark = bookmark.saturating_sub(1);
                    }
                    if place < entry {
                        entry = entry.saturating_sub(1);
                    }
                }
                let tag = match position.and_then(|place| self.formatting.get(place)) {
                    Some(Formatting::Element(_, tag, _)) => {
                        count_copy(&mut self.copied, tag)?;
                        tag.clone()
                    }
                    _ => {
                        self.open.remove(node_index);
                        continue;
                    }
                };
                let new = self.create(Namespace::Html, tag)?;
                let node = new.node;
                if let Some(place) = position {
                    if let Some(Formatting::Element(old, ..)) = self.formatting.get_mut(place) {
                        *old = node;
                    }
                    if !moved {
                        bookmark = place.saturating_add(1);
                        moved = true;
                    }
                }
                if let Some(open) = self.open.get_mut(node_index) {
                    *open = new;
                }
                self.sink.insert(last, node, None);
                last = node;
            }
            let place = self.place(Some(index.saturating_sub(1)))?;
            self.sink.insert(last, place.parent, place.before);

            // The formatting element goes on inside the block.
            let Some(Formatting::Element(_, tag, fingerprint)) = self.formatting.get(entry) else {
                return Ok(());
            };
            count_copy(&mut self.copied, tag)?;
            let (tag, fingerprint) = (tag.clone(), *fingerprint);
            let new = self.create(Namespace::Html, tag.clone())?;
            self.sink.move_children(block, new.node);
            self.sink.insert(new.node, block, None);
            self.formatting.remove(entry);
            if entry < bookmark {
                bookmark = bookmark.saturating_sub(1);
            }
            let bookmark = bookmark.min(self.formatting.len());
            self.formatting
                .insert(bookmark, Formatting::Element(new.node, tag, fingerprint));
            self.open.remove(index);
            let block_index = self.position(block).unwrap_or(index);
            self.open.insert(block_index.saturating_add(1), new);
        }
        Ok(())
    }

    // The insertion modes, in the order of the standard.

    fn initial<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        let document = self.sink.document();
        match item {
            Item::Space(_) => {}
            Item::Comment(text) => self.sink.append_comment(text, document)?,
            Item::Instruction(target, data) => {
                self.sink.append_instruction(target, data, document)?;
            }
            Item::Doctype(doctype) => {
                self.sink.append_doctype(
                    doctype.name.unwrap_or_default(),
                    doctype.public_id.unwrap_or_default(),
                    doctype.system_id.unwrap_or_default(),
                )?;
                self.mode = Insertion::BeforeHtml;
            }
            item => {
                self.mode = Insertion::BeforeHtml;
                return Ok(Some(item));
            }
        }
        DONE
    }

    fn before_html<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        let document = self.sink.document();
        let (tag, again) = match item {
            Item::Doctype(_) | Item::Space(_) => return DONE,
            Item::Comment(text) => {
                self.sink.append_comment(text, document)?;
                return DONE;
            }
            Item::Instruction(target, data) => {
                self.sink.append_instruction(target, data, document)?;
                return DONE;
            }
            Item::Start(tag) if tag.name == "html" => (tag, None),
            Item::End(name) if !matches!(name.as_str(), "head" | "body" | "html" | "br") => {
                return DONE;
            }
            item => (tag("html"), Some(item)),
        };
        let html = self.create(Namespace::Html, tag)?;
        self.sink.insert(html.node, document, None);
        self.push(html)?;
        self.mode = Insertion::BeforeHead;
        Ok(again)
    }

    fn before_head<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        let (tag, again) = match item {
            Item::Doctype(_) | Item::Space(_) => return DONE,
            Item::Comment(text) => {
                self.insert_comment(text)?;
                return DONE;
            }
            Item::Instruction(target, data) => {
                self.insert_instruction(target, data)?;
                return DONE;
            }
            Item::Start(tag) if tag.name == "html" => return self.in_body(Item::Start(tag)),
            Item::Start(tag) if tag.name == "head" => (tag, None),
            Item::End(name) if !matches!(name.as_str(), "head" | "body" | "html" | "br") => {
                return DONE;
            }
            item => (tag("head"), Some(item)),
        };
        self.insert(tag)?;
        self.head = self.open.last().cloned();
        self.mode = Insertion::InHead;
        Ok(again)
    }

    fn in_head<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        match item {
            Item::Space(text) => self.insert_text(text)?,
            Item::Comment(text) => self.insert_comment(text)?,
            Item::Instruction(target, data) => self.insert_instruction(target, data)?,
            Item::Doctype(_) => {}
            Item::Start(tag) => match tag.name.as_str() {
                "html" => return self.in_body(Item::Start(tag)),
                "base" | "basefont" | "bgsound" | "link" | "meta" => self.insert_void(tag)?,
                "title" => return self.insert_text_element(tag, Mode::Rcdata),
                "noframes" | "style" => return self.insert_text_element(tag, Mode::Rawtext),
                "noscript" if self.scripting => {
                    return self.insert_text_element(tag, Mode::Rawtext);
                }
                "noscript" => {
                    self.insert(tag)?;
                    self.mode = Insertion::InHeadNoscript;
                }
                "script" => return self.insert_text_element(tag, Mode::ScriptData),
                "template" => {
                    self.push_formatting(Formatting::Marker)?;
                    self.frameset_ok = false;
                    self.mode = Insertion::InTemplate;
                    self.template_modes.push(Insertion::InTemplate);
                    self.insert(tag)?;
                }
                "head" => {}
                _ => return self.leave_head(Item::Start(tag)),
            },
            Item::End(name) => match name.as_str() {
                "head" => {
                    self.open.pop();
                    self.mode = Insertion::AfterHead;
                }
                "template" => self.end_template(),
                "body" | "html" | "br" => return self.leave_head(Item::End(name)),
                _ => {}
            },
            item => return self.leave_head(item),
        }
        DONE
    }

    fn leave_head<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        self.open.pop();
        self.mode = Insertion::AfterHead;
        Ok(Some(item))
    }

    /// Closes the last template, if there is one.
    fn end_template(&mut self) {
        if !self.has_template() {
            return;
        }
        while self
            .current()
            .is_some_and(|shape| shape.has(IMPLIED_END_THOROUGH))
        {
            self.open.pop();
        }
        self.pop_until(&["template"]);
        self.clear_formatting();
        self.template_modes.pop();
        self.reset_mode();
    }

    fn in_head_noscript<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        match &item {
            Item::Doctype(_) => return DONE,
            Item::Space(_) | Item::Comment(_) | Item::Instruction(..) => return self.in_head(item),
            Item::Start(tag) => match tag.name.as_str() {
                "html" => return self.in_body(item),
                "basefont" | "bgsound" | "link" | "meta" | "noframes" | "style" => {
                    return self.in_head(item);
                }
                "head" | "noscript" => return DONE,
                _ => {}
            },
            Item::End(name) if name == "noscript" => {
                self.open.pop();
                self.mode = Insertion::InHead;
                return DONE;
            }
            Item::End(name) if name != "br" => return DONE,
            _ => {}
        }
        self.open.pop();
        self.mode = Insertion::InHead;
        Ok(Some(item))
    }

    fn after_head<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        match item {
            Item::Space(text) => self.insert_text(text)?,
            Item::Comment(text) => self.insert_comment(text)?,
            Item::Instruction(target, data) => self.insert_instruction(target, data)?,
            Item::Doctype(_) => {}
            Item::Start(tag) => match tag.name.as_str() {
                "html" => return self.in_body(Item::Start(tag)),
                "body" => {
                    self.insert(tag)?;
                    self.frameset_ok = false;
                    self.mode = Insertion::InBody;
                }
                "frameset" => {
                    self.insert(tag)?;
                    self.mode = Insertion::InFrameset;
                }
                "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script"
                | "style" | "template" | "title" => {
                    // These belong in the head, even if it is closed.
                    let Some(head) = self.head.clone() else {
                        return DONE;
                    };
                    let node = head.node;
                    self.push(head)?;
                    let step = self.in_head(Item::Start(tag))?;
                    if let Some(index) = self.position(node) {
                        self.open.remove(index);
                    }
                    return Ok(step);
                }
                "head" => {}
                _ => return self.start_body(Item::Start(tag)),
            },
            Item::End(name) => match name.as_str() {
                "template" => self.end_template(),
                "body" | "html" | "br" => return self.start_body(Item::End(name)),
                _ => {}
            },
            item => return self.start_body(item),
        }
        DONE
    }

    fn start_body<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        self.insert(tag("body"))?;
        self.frameset_ok = true;
        self.mode = Insertion::InBody;
        Ok(Some(item))
    }

    fn in_body<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        match item {
            Item::Null | Item::Doctype(_) => {}
            Item::Space(text) => {
                self.reconstruct_formatting()?;
                self.insert_text(text)?;
            }
            Item::Characters(text) => {
                self.reconstruct_formatting()?;
                self.insert_text(text)?;
                self.frameset_ok = false;
            }
            Item::Comment(text) => self.insert_comment(text)?,
            Item::Instruction(target, data) => self.insert_instruction(target, data)?,
            Item::Start(tag) => return self.start_in_body(tag),
            Item::End(name) => return self.end_in_body(name),
            Item::EndOfFile if !self.template_modes.is_empty() => return self.in_template(item),
            Item::EndOfFile => self.done = true,
        }
        DONE
    }

    fn start_in_body(&mut self, mut tag: Tag) -> Step<'static> {
        if tag.name == "image" {
            // "Don't ask", says the standard.
            "img".clone_into(&mut tag.name);
        }
        match tag.name.as_str() {
            "html" => {
                if !self.has_template()
                    && let Some(html) = self.open.first()
                {
                    self.sink.add_attributes(html.node, tag.attributes)?;
                }
            }
            "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script" | "style"
            | "template" | "title" => {
                self.in_head(Item::Start(tag))?;
            }
            "body" => {
                if !self.has_template()
                    && let Some(body) = self.open.get(1).filter(|open| open.shape.is(&["body"]))
                {
                    self.frameset_ok = false;
                    self.sink.add_attributes(body.node, tag.attributes)?;
                }
            }
            "frameset" => {
                if self.frameset_ok
                    && let Some(body) = self.open.get(1).filter(|open| open.shape.is(&["body"]))
                {
                    self.sink.detach(body.node);
                    self.open.truncate(1);
                    self.insert(tag)?;
                    self.mode = Insertion::InFrameset;
                }
            }
            "address" | "article" | "aside" | "blockquote" | "center" | "details" | "dialog"
            | "dir" | "div" | "dl" | "fieldset" | "figcaption" | "figure" | "footer" | "header"
            | "hgroup" | "main" | "menu" | "nav" | "ol" | "p" | "search" | "section"
            | "summary" | "ul" => {
                self.close_p();
                self.insert(tag)?;
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.close_p();
                if self.current_is(HEADINGS) {
                    self.open.pop();
                }
                self.insert(tag)?;
            }
            "pre" | "listing" => {
                self.close_p();
                self.insert(tag)?;
                self.skip_line_feed = true;
                self.frameset_ok = false;
            }
            "form" => {
                let template = self.is_parsing_template();
                if self.form.is_none() || template {
                    self.close_p();
                    let form = self.insert(tag)?;
                    if !template {
                        self.form = Some(form);
                    }
                }
            }
            "li" => {
                self.close_item(&["li"]);
                self.insert(tag)?;
            }
            "dd" | "dt" => {
                self.close_item(&["dd", "dt"]);
                self.insert(tag)?;
            }
            "plaintext" => {
                self.close_p();
                self.insert(tag)?;
                self.tokenizer_mode = Some(Mode::Plaintext);
            }
            "button" => {
                if self.in_scope(&["button"], SCOPE) {
                    self.close_implied(&[]);
                    self.pop_until(&["button"]);
                }
                self.reconstruct_formatting()?;
                self.insert(tag)?;
                self.frameset_ok = false;
            }
            "a" => {
                if let Some((_, old)) = self.last_formatting("a") {
                    self.adopt("a")?;
                    if let Some(index) = self.formatting_position(old) {
                        self.formatting.remove(index);
                    }
                    if let Some(index) = self.position(old) {
                        self.open.remove(index);
                    }
                }
                self.reconstruct_formatting()?;
                return self.insert_formatting(tag);
            }
            "b" | "big" | "code" | "em" | "font" | "i" | "s" | "small" | "strike" | "strong"
            | "tt" | "u" => {
                self.reconstruct_formatting()?;
                return self.insert_formatting(tag);
            }
            "nobr" => {
                self.reconstruct_formatting()?;
                if self.in_scope(&["nobr"], SCOPE) {
                    self.adopt("nobr")?;
                    self.reconstruct_formatting()?;
                }
                return self.insert_formatting(tag);
            }
            "applet" | "marquee" | "object" => {
                self.reconstruct_formatting()?;
                self.insert(tag)?;
                self.push_formatting(Formatting::Marker)?;
                self.frameset_ok = false;
            }
            "table" => {
                // Not in quirks mode, which we do not have.
                self.close_p();
                self.insert(tag)?;
                self.frameset_ok = false;
                self.mode = Insertion::InTable;
            }
            "area" | "br" | "embed" | "img" | "keygen" | "wbr" => {
                self.reconstruct_formatting()?;
                self.insert_void(tag)?;
                self.frameset_ok = false;
            }
            "input" => {
                if self.is_select_fragment() {
                    return DONE;
                }
                if self.in_scope(&["select"], SCOPE) {
                    self.pop_until(&["select"]);
                }
                self.reconstruct_formatting()?;
                if !is_hidden(&tag) {
                    self.frameset_ok = false;
                }
                self.insert_void(tag)?;
            }
            "param" | "source" | "track" => self.insert_void(tag)?,
            "hr" => {
                self.close_p();
                if self.in_scope(&["select"], SCOPE) {
                    self.close_implied(&[]);
                }
                self.insert_void(tag)?;
                self.frameset_ok = false;
            }
            "textarea" => {
                self.skip_line_feed = true;
                self.frameset_ok = false;
                return self.insert_text_element(tag, Mode::Rcdata);
            }
            "xmp" => {
                self.close_p();
                self.reconstruct_formatting()?;
                self.frameset_ok = false;
                return self.insert_text_element(tag, Mode::Rawtext);
            }
            "iframe" => {
                self.frameset_ok = false;
                return self.insert_text_element(tag, Mode::Rawtext);
            }
            "noembed" => return self.insert_text_element(tag, Mode::Rawtext),
            "noscript" if self.scripting => return self.insert_text_element(tag, Mode::Rawtext),
            "select" => {
                if self.is_select_fragment() {
                    return DONE;
                }
                if self.in_scope(&["select"], SCOPE) {
                    self.pop_until(&["select"]);
                } else {
                    self.reconstruct_formatting()?;
                    self.insert(tag)?;
                    self.frameset_ok = false;
                }
            }
            "option" | "optgroup" => {
                if self.in_scope(&["select"], SCOPE) {
                    let inside: &[&str] = if tag.name == "option" {
                        &["optgroup"]
                    } else {
                        &[]
                    };
                    self.close_implied(inside);
                } else if self.current_is(&["option"]) {
                    self.open.pop();
                }
                self.reconstruct_formatting()?;
                self.insert(tag)?;
            }
            "rb" | "rtc" | "rp" | "rt" => {
                if self.in_scope(&["ruby"], SCOPE) {
                    let inside: &[&str] = if matches!(tag.name.as_str(), "rp" | "rt") {
                        &["rtc"]
                    } else {
                        &[]
                    };
                    self.close_implied(inside);
                }
                self.insert(tag)?;
            }
            "math" => {
                self.reconstruct_formatting()?;
                self.insert_foreign(Namespace::MathMl, tag)?;
            }
            "svg" => {
                self.reconstruct_formatting()?;
                self.insert_foreign(Namespace::Svg, tag)?;
            }
            "caption" | "col" | "colgroup" | "frame" | "head" | "tbody" | "td" | "tfoot" | "th"
            | "thead" | "tr" => {}
            _ => {
                self.reconstruct_formatting()?;
                self.insert(tag)?;
            }
        }
        DONE
    }

    fn is_select_fragment(&self) -> bool {
        self.context
            .as_ref()
            .is_some_and(|context| context.is(&["select"]))
    }

    /// Before a new list item: closes the one that is open in the same list, and a
    /// paragraph.
    fn close_item(&mut self, names: &[&str]) {
        self.frameset_ok = false;
        let mut found = None;
        for open in self.open.iter().rev() {
            found = names.iter().copied().find(|name| open.shape.is(&[name]));
            if found.is_some()
                || open.shape.has(SPECIAL) && !open.shape.is(&["address", "div", "p"])
            {
                break;
            }
        }
        if let Some(name) = found {
            self.close_implied(&[name]);
            self.pop_until(&[name]);
        }
        self.close_p();
    }

    fn end_in_body<'a>(&mut self, name: String) -> Step<'a> {
        let same = &[name.as_str()][..];
        match name.as_str() {
            "template" => self.end_template(),
            "body" | "html" => {
                if self.in_scope(&["body"], SCOPE) {
                    self.mode = Insertion::AfterBody;
                    if name == "html" {
                        return Ok(Some(Item::End(name)));
                    }
                }
            }
            "address" | "article" | "aside" | "blockquote" | "button" | "center" | "details"
            | "dialog" | "dir" | "div" | "dl" | "fieldset" | "figcaption" | "figure" | "footer"
            | "header" | "hgroup" | "listing" | "main" | "menu" | "nav" | "ol" | "pre"
            | "search" | "section" | "select" | "summary" | "ul" => {
                if self.in_scope(same, SCOPE) {
                    self.close_implied(&[]);
                    self.pop_until(same);
                }
            }
            "form" if self.is_parsing_template() => {
                if self.in_scope(same, SCOPE) {
                    self.close_implied(&[]);
                    self.pop_until(same);
                }
            }
            "form" => {
                // Only the form itself is closed, not what is still open in it.
                if let Some(form) = self.form.take()
                    && self.is_node_in_scope(form)
                {
                    self.close_implied(&[]);
                    if let Some(index) = self.position(form) {
                        self.open.remove(index);
                    }
                }
            }
            "p" => {
                if !self.in_scope(same, BUTTON_SCOPE) {
                    self.insert(tag("p"))?;
                }
                self.close_p();
            }
            "li" => {
                self.close_in_scope(same, LIST_SCOPE);
            }
            "dd" | "dt" => {
                self.close_in_scope(same, SCOPE);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if self.in_scope(HEADINGS, SCOPE) {
                    self.close_implied(&[]);
                    self.pop_until(HEADINGS);
                }
            }
            "a" | "b" | "big" | "code" | "em" | "font" | "i" | "nobr" | "s" | "small"
            | "strike" | "strong" | "tt" | "u" => self.adopt(&name)?,
            "applet" | "marquee" | "object" => {
                if self.in_scope(same, SCOPE) {
                    self.close_implied(&[]);
                    self.pop_until(same);
                    self.clear_formatting();
                }
            }
            "br" => return self.start_in_body(tag("br")),
            _ => self.end_other(&name),
        }
        DONE
    }

    fn is_node_in_scope(&self, node: S::Node) -> bool {
        self.open
            .iter()
            .rev()
            .find(|open| open.node == node || open.shape.has(SCOPE))
            .is_some_and(|open| open.node == node)
    }

    /// "Any other end tag" in the body.
    fn end_other(&mut self, name: &str) {
        for (index, open) in self.open.iter().enumerate().rev() {
            if open.shape.is(&[name]) {
                // Implied end tags would only close what this closes anyway.
                self.open.truncate(index);
                return;
            }
            if open.shape.has(SPECIAL) {
                return;
            }
        }
    }

    fn text<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        match item {
            Item::Space(text) | Item::Characters(text) => self.insert_text(text)?,
            Item::EndOfFile => {
                self.open.pop();
                self.mode = self.original_mode;
                return Ok(Some(item));
            }
            Item::End(_) => {
                self.open.pop();
                self.mode = self.original_mode;
            }
            // The tokeniser gives nothing else here.
            _ => {}
        }
        DONE
    }

    fn in_table<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        match item {
            Item::Null | Item::Space(_) | Item::Characters(_)
                if self.current_is(TABLE_PARTS) || self.current_is(&["template"]) =>
            {
                self.table_text.clear();
                self.original_mode = self.mode;
                self.mode = Insertion::InTableText;
                Ok(Some(item))
            }
            Item::Comment(text) => {
                self.insert_comment(text)?;
                DONE
            }
            Item::Instruction(target, data) => {
                self.insert_instruction(target, data)?;
                DONE
            }
            Item::Doctype(_) => DONE,
            Item::Start(tag) => self.start_in_table(tag),
            Item::End(name) => match name.as_str() {
                "table" => {
                    if self.in_scope(&["table"], TABLE_SCOPE) {
                        self.pop_until(&["table"]);
                        self.reset_mode();
                    }
                    DONE
                }
                "body" | "caption" | "col" | "colgroup" | "html" | "tbody" | "td" | "tfoot"
                | "th" | "thead" | "tr" => DONE,
                "template" => {
                    self.end_template();
                    DONE
                }
                _ => self.foster(Item::End(name)),
            },
            Item::EndOfFile => self.in_body(item),
            item => self.foster(item),
        }
    }

    fn start_in_table<'a>(&mut self, start: Tag) -> Step<'a> {
        match start.name.as_str() {
            "caption" => {
                self.clear_to(&["table", "template"]);
                self.push_formatting(Formatting::Marker)?;
                self.insert(start)?;
                self.mode = Insertion::InCaption;
            }
            "colgroup" => {
                self.clear_to(&["table", "template"]);
                self.insert(start)?;
                self.mode = Insertion::InColumnGroup;
            }
            "col" => {
                self.clear_to(&["table", "template"]);
                self.insert(tag("colgroup"))?;
                self.mode = Insertion::InColumnGroup;
                return Ok(Some(Item::Start(start)));
            }
            "tbody" | "tfoot" | "thead" => {
                self.clear_to(&["table", "template"]);
                self.insert(start)?;
                self.mode = Insertion::InTableBody;
            }
            "td" | "th" | "tr" => {
                self.clear_to(&["table", "template"]);
                self.insert(tag("tbody"))?;
                self.mode = Insertion::InTableBody;
                return Ok(Some(Item::Start(start)));
            }
            "table" => {
                if self.in_scope(&["table"], TABLE_SCOPE) {
                    self.pop_until(&["table"]);
                    self.reset_mode();
                    return Ok(Some(Item::Start(start)));
                }
            }
            "style" | "script" | "template" => return self.in_head(Item::Start(start)),
            "input" if is_hidden(&start) => self.insert_void(start)?,
            "form" => {
                let template = self.is_parsing_template();
                if self.form.is_none() || template {
                    let form = self.insert(start)?;
                    self.open.pop();
                    if !template {
                        self.form = Some(form);
                    }
                }
            }
            _ => return self.foster(Item::Start(start)),
        }
        DONE
    }

    /// Processes what may not be in a table, as if it came before the table.
    fn foster<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        self.foster_parenting = true;
        let step = self.in_body(item);
        self.foster_parenting = false;
        step
    }

    fn in_table_text<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        match item {
            Item::Null => DONE,
            Item::Space(text) | Item::Characters(text) => {
                self.table_text.push_str(text);
                DONE
            }
            item => {
                let text = std::mem::take(&mut self.table_text);
                if text.chars().all(is_space) {
                    if !text.is_empty() {
                        self.insert_text(&text)?;
                    }
                } else {
                    self.foster(Item::Characters(&text))?;
                }
                self.mode = self.original_mode;
                Ok(Some(item))
            }
        }
    }

    fn in_caption<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        let again = match &item {
            Item::Start(tag) => match tag.name.as_str() {
                "caption" | "col" | "colgroup" | "tbody" | "td" | "tfoot" | "th" | "thead"
                | "tr" => true,
                _ => return self.in_body(item),
            },
            Item::End(name) => match name.as_str() {
                "caption" => false,
                "table" => true,
                "body" | "col" | "colgroup" | "html" | "tbody" | "td" | "tfoot" | "th"
                | "thead" | "tr" => return DONE,
                _ => return self.in_body(item),
            },
            _ => return self.in_body(item),
        };
        if !self.in_scope(&["caption"], TABLE_SCOPE) {
            return DONE;
        }
        self.close_implied(&[]);
        self.pop_until(&["caption"]);
        self.clear_formatting();
        self.mode = Insertion::InTable;
        Ok(again.then_some(item))
    }

    fn in_column_group<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        let again = match item {
            Item::Space(text) => {
                self.insert_text(text)?;
                return DONE;
            }
            Item::Comment(text) => {
                self.insert_comment(text)?;
                return DONE;
            }
            Item::Instruction(target, data) => {
                self.insert_instruction(target, data)?;
                return DONE;
            }
            Item::Doctype(_) => return DONE,
            Item::EndOfFile => return self.in_body(item),
            Item::Start(tag) => match tag.name.as_str() {
                "html" => return self.in_body(Item::Start(tag)),
                "col" => {
                    self.insert_void(tag)?;
                    return DONE;
                }
                "template" => return self.in_head(Item::Start(tag)),
                _ => Some(Item::Start(tag)),
            },
            Item::End(name) => match name.as_str() {
                "colgroup" => None,
                "col" => return DONE,
                "template" => {
                    self.end_template();
                    return DONE;
                }
                _ => Some(Item::End(name)),
            },
            item => Some(item),
        };
        if !self.current_is(&["colgroup"]) {
            // Only what is not white space is ignored.
            if let Some(Item::Characters(text)) = again {
                self.insert_space(text)?;
            }
            return DONE;
        }
        self.open.pop();
        self.mode = Insertion::InTable;
        Ok(again)
    }

    fn in_table_body<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        const BODIES: &[&str] = &["tbody", "tfoot", "thead"];
        const CONTEXT: &[&str] = &["tbody", "tfoot", "thead", "template"];
        match item {
            Item::Start(start) => match start.name.as_str() {
                "tr" => {
                    self.clear_to(CONTEXT);
                    self.insert(start)?;
                    self.mode = Insertion::InRow;
                    DONE
                }
                "th" | "td" => {
                    self.clear_to(CONTEXT);
                    self.insert(tag("tr"))?;
                    self.mode = Insertion::InRow;
                    Ok(Some(Item::Start(start)))
                }
                "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead" => {
                    self.end_table_body(BODIES, Some(Item::Start(start)))
                }
                _ => self.in_table(Item::Start(start)),
            },
            Item::End(name) => match name.as_str() {
                "tbody" | "tfoot" | "thead" => self.end_table_body(&[&name], None),
                "table" => self.end_table_body(BODIES, Some(Item::End(name))),
                "body" | "caption" | "col" | "colgroup" | "html" | "td" | "th" | "tr" => DONE,
                _ => self.in_table(Item::End(name)),
            },
            item => self.in_table(item),
        }
    }

    /// Closes a part of a table, if one of these is open, and goes on with an item.
    fn end_table_body<'a>(&mut self, names: &[&str], again: Option<Item<'a>>) -> Step<'a> {
        if !self.in_scope(names, TABLE_SCOPE) {
            return DONE;
        }
        self.clear_to(&["tbody", "tfoot", "thead", "template"]);
        self.open.pop();
        self.mode = Insertion::InTable;
        Ok(again)
    }

    fn in_row<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        let again = match item {
            Item::Start(tag) => match tag.name.as_str() {
                "th" | "td" => {
                    self.clear_to(&["tr", "template"]);
                    self.insert(tag)?;
                    self.mode = Insertion::InCell;
                    self.push_formatting(Formatting::Marker)?;
                    return DONE;
                }
                "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead" | "tr" => {
                    Some(Item::Start(tag))
                }
                _ => return self.in_table(Item::Start(tag)),
            },
            Item::End(name) => match name.as_str() {
                "tr" => None,
                "table" => Some(Item::End(name)),
                "tbody" | "tfoot" | "thead" => {
                    if !self.in_scope(&[&name], TABLE_SCOPE) {
                        return DONE;
                    }
                    Some(Item::End(name))
                }
                "body" | "caption" | "col" | "colgroup" | "html" | "td" | "th" => return DONE,
                _ => return self.in_table(Item::End(name)),
            },
            item => return self.in_table(item),
        };
        if !self.in_scope(&["tr"], TABLE_SCOPE) {
            return DONE;
        }
        self.clear_to(&["tr", "template"]);
        self.open.pop();
        self.mode = Insertion::InTableBody;
        Ok(again)
    }

    fn in_cell<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        const CELLS: &[&str] = &["td", "th"];
        match &item {
            Item::Start(tag) => match tag.name.as_str() {
                "caption" | "col" | "colgroup" | "tbody" | "td" | "tfoot" | "th" | "thead"
                | "tr" => {
                    // In a fragment there may be no cell to close.
                    if !self.in_scope(CELLS, TABLE_SCOPE) {
                        return DONE;
                    }
                    self.close_cell(CELLS);
                    Ok(Some(item))
                }
                _ => self.in_body(item),
            },
            Item::End(name) => match name.as_str() {
                "td" | "th" => {
                    if self.in_scope(&[name], TABLE_SCOPE) {
                        self.close_cell(&[name]);
                    }
                    DONE
                }
                "body" | "caption" | "col" | "colgroup" | "html" => DONE,
                "table" | "tbody" | "tfoot" | "thead" | "tr" => {
                    if !self.in_scope(&[name], TABLE_SCOPE) {
                        return DONE;
                    }
                    self.close_cell(CELLS);
                    Ok(Some(item))
                }
                _ => self.in_body(item),
            },
            _ => self.in_body(item),
        }
    }

    fn close_cell(&mut self, names: &[&str]) {
        self.close_implied(&[]);
        self.pop_until(names);
        self.clear_formatting();
        self.mode = Insertion::InRow;
    }

    fn in_template<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        let mode = match &item {
            Item::Start(tag) => match tag.name.as_str() {
                "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script"
                | "style" | "template" | "title" => return self.in_head(item),
                "caption" | "colgroup" | "tbody" | "tfoot" | "thead" => Insertion::InTable,
                "col" => Insertion::InColumnGroup,
                "tr" => Insertion::InTableBody,
                "td" | "th" => Insertion::InRow,
                _ => Insertion::InBody,
            },
            Item::End(name) => {
                if name == "template" {
                    self.end_template();
                }
                return DONE;
            }
            Item::EndOfFile => {
                if !self.has_template() {
                    self.done = true;
                    return DONE;
                }
                self.pop_until(&["template"]);
                self.clear_formatting();
                self.template_modes.pop();
                self.reset_mode();
                return Ok(Some(item));
            }
            _ => return self.in_body(item),
        };
        self.template_modes.pop();
        self.template_modes.push(mode);
        self.mode = mode;
        Ok(Some(item))
    }

    fn after_body<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        let html = self
            .open
            .first()
            .map_or_else(|| self.sink.document(), |open| open.node);
        match item {
            Item::Space(_) => return self.in_body(item),
            Item::Comment(text) => self.sink.append_comment(text, html)?,
            Item::Instruction(target, data) => self.sink.append_instruction(target, data, html)?,
            Item::Doctype(_) => {}
            Item::Start(tag) if tag.name == "html" => return self.in_body(Item::Start(tag)),
            Item::End(name) if name == "html" => {
                if self.context.is_none() {
                    self.mode = Insertion::AfterAfterBody;
                }
            }
            Item::EndOfFile => self.done = true,
            item => {
                self.mode = Insertion::InBody;
                return Ok(Some(item));
            }
        }
        DONE
    }

    /// The white space in a text. Where there are frames, the rest is dropped.
    fn insert_space(&mut self, text: &str) -> Result<(), LimitReached> {
        let space: String = text.chars().filter(|c| is_space(*c)).collect();
        if space.is_empty() {
            Ok(())
        } else {
            self.insert_text(&space)
        }
    }

    fn in_frameset<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        match item {
            Item::Space(text) | Item::Characters(text) => self.insert_space(text)?,
            Item::Comment(text) => self.insert_comment(text)?,
            Item::Instruction(target, data) => self.insert_instruction(target, data)?,
            Item::Start(tag) => match tag.name.as_str() {
                "html" => return self.in_body(Item::Start(tag)),
                "frameset" => {
                    self.insert(tag)?;
                }
                "frame" => self.insert_void(tag)?,
                "noframes" => return self.in_head(Item::Start(tag)),
                _ => {}
            },
            Item::End(name) if name == "frameset" => {
                if self.open.len() > 1 {
                    self.open.pop();
                    if self.context.is_none() && !self.current_is(&["frameset"]) {
                        self.mode = Insertion::AfterFrameset;
                    }
                }
            }
            Item::EndOfFile => self.done = true,
            _ => {}
        }
        DONE
    }

    fn after_frameset<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        match item {
            Item::Space(text) | Item::Characters(text) => self.insert_space(text)?,
            Item::Comment(text) => self.insert_comment(text)?,
            Item::Instruction(target, data) => self.insert_instruction(target, data)?,
            Item::Start(tag) => match tag.name.as_str() {
                "html" => return self.in_body(Item::Start(tag)),
                "noframes" => return self.in_head(Item::Start(tag)),
                _ => {}
            },
            Item::End(name) if name == "html" => self.mode = Insertion::AfterAfterFrameset,
            Item::EndOfFile => self.done = true,
            _ => {}
        }
        DONE
    }

    fn after_after_body<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        let document = self.sink.document();
        match item {
            Item::Comment(text) => self.sink.append_comment(text, document)?,
            Item::Instruction(target, data) => {
                self.sink.append_instruction(target, data, document)?;
            }
            Item::Doctype(_) => {}
            Item::Space(_) => return self.in_body(item),
            Item::Start(tag) if tag.name == "html" => return self.in_body(Item::Start(tag)),
            Item::EndOfFile => self.done = true,
            item => {
                self.mode = Insertion::InBody;
                return Ok(Some(item));
            }
        }
        DONE
    }

    fn after_after_frameset<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        let document = self.sink.document();
        match item {
            Item::Comment(text) => self.sink.append_comment(text, document)?,
            Item::Instruction(target, data) => {
                self.sink.append_instruction(target, data, document)?;
            }
            Item::Space(text) | Item::Characters(text) => {
                let space: String = text.chars().filter(|c| is_space(*c)).collect();
                if !space.is_empty() {
                    self.reconstruct_formatting()?;
                    self.insert_text(&space)?;
                }
            }
            Item::Start(tag) => match tag.name.as_str() {
                "html" => return self.in_body(Item::Start(tag)),
                "noframes" => return self.in_head(Item::Start(tag)),
                _ => {}
            },
            Item::EndOfFile => self.done = true,
            _ => {}
        }
        DONE
    }

    // SVG and MathML.

    /// Inserts an SVG or MathML element.
    fn insert_foreign(&mut self, namespace: Namespace, mut tag: Tag) -> Result<(), LimitReached> {
        if namespace == Namespace::MathMl {
            adjust_mathml_attributes(&mut tag);
        } else {
            adjust_svg_name(&mut tag);
            adjust_svg_attributes(&mut tag);
        }
        adjust_foreign_attributes(&mut tag);
        let closed = tag.self_closing;
        self.insert_element(namespace, tag)?;
        if closed {
            self.open.pop();
        }
        Ok(())
    }

    /// The rules for foreign content. What they give back follows the rules of
    /// HTML.
    fn foreign<'a>(&mut self, item: Item<'a>) -> Step<'a> {
        match item {
            Item::Null => self.insert_text("\u{FFFD}")?,
            Item::Space(text) => self.insert_text(text)?,
            Item::Characters(text) => {
                self.insert_text(text)?;
                self.frameset_ok = false;
            }
            Item::Comment(text) => self.insert_comment(text)?,
            Item::Instruction(target, data) => self.insert_instruction(target, data)?,
            Item::Doctype(_) => {}
            Item::Start(tag) if is_never_foreign(&tag) => {
                return Ok(Some(self.leave_foreign(Item::Start(tag))));
            }
            Item::Start(tag) => {
                let namespace = self.adjusted_current().map(|shape| shape.namespace);
                self.insert_foreign(namespace.unwrap_or_default(), tag)?;
            }
            Item::End(name) if matches!(name.as_str(), "br" | "p") => {
                return Ok(Some(self.leave_foreign(Item::End(name))));
            }
            Item::End(name) => {
                for (index, open) in self.open.iter().enumerate().rev() {
                    let shape = &open.shape;
                    // The current node may be HTML's only as the root of a fragment.
                    if index == 0 {
                        return DONE;
                    }
                    if shape.namespace == Namespace::Html {
                        return Ok(Some(Item::End(name)));
                    }
                    if shape.name.eq_ignore_ascii_case(&name) {
                        self.open.truncate(index);
                        return DONE;
                    }
                }
            }
            Item::EndOfFile => return Ok(Some(item)),
        }
        DONE
    }

    /// Closes SVG and MathML elements, up to where HTML can be.
    fn leave_foreign<'a>(&mut self, item: Item<'a>) -> Item<'a> {
        while self.current().is_some_and(|shape| {
            shape.namespace != Namespace::Html && !shape.has(TEXT_POINT | HTML_POINT)
        }) {
            self.open.pop();
        }
        item
    }
}

/// A start tag without attributes.
fn tag(name: &str) -> Tag {
    Tag {
        name: name.to_owned(),
        ..Tag::default()
    }
}

fn is_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0C' | '\r' | ' ')
}

fn is_hidden(tag: &Tag) -> bool {
    tag.attributes
        .iter()
        .any(|a| a.name == "type" && a.value.eq_ignore_ascii_case("hidden"))
}

/// Counts another copy of a tag's attributes.
fn count_copy(copied: &mut usize, tag: &Tag) -> Result<(), LimitReached> {
    for attribute in &tag.attributes {
        *copied = copied
            .saturating_add(size_of_val(attribute))
            .saturating_add(attribute.name.len())
            .saturating_add(attribute.value.len());
    }
    if *copied > MAX_COPIED {
        Err(LimitReached::Attributes)
    } else {
        Ok(())
    }
}

/// The same number for tags that [are the same](is_same), and nearly always
/// another one for others.
fn fingerprint(tag: &Tag) -> u64 {
    fn hash(value: &impl Hash) -> u64 {
        let mut hasher = DefaultHasher::new();
        value.hash(&mut hasher);
        hasher.finish()
    }
    tag.attributes
        .iter()
        .map(hash)
        .fold(hash(&tag.name), u64::wrapping_add)
}

/// Whether two tags have the same name and attributes, in any order.
fn is_same(a: &Tag, b: &Tag) -> bool {
    if a.name != b.name || a.attributes.len() != b.attributes.len() {
        return false;
    }
    let sorted = |tag: &Tag| {
        let mut attributes = tag.attributes.clone();
        attributes.sort_unstable();
        attributes
    };
    a.attributes == b.attributes || sorted(a) == sorted(b)
}

/// HTML elements that end the SVG or MathML they are found in: nobody means them
/// to be part of it.
fn is_never_foreign(tag: &Tag) -> bool {
    match tag.name.as_str() {
        "b" | "big" | "blockquote" | "body" | "br" | "center" | "code" | "dd" | "div" | "dl"
        | "dt" | "em" | "embed" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "head" | "hr" | "i"
        | "img" | "li" | "listing" | "menu" | "meta" | "nobr" | "ol" | "p" | "pre" | "ruby"
        | "s" | "small" | "span" | "strong" | "strike" | "sub" | "sup" | "table" | "tt" | "u"
        | "ul" | "var" => true,
        "font" => tag
            .attributes
            .iter()
            .any(|a| matches!(a.name.as_str(), "color" | "face" | "size")),
        _ => false,
    }
}

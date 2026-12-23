use crate::sink::{LimitReached, Namespace, TreeSink};
use crate::token::Attribute;
use crate::tokenizer::Tokenizer;
use crate::tree_builder::TreeBuilder;

/// How to parse.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Whether scripts will run. If so, what is in `<noscript>` is only text.
    pub scripting: bool,
}

/// The element that a fragment is parsed for, as for `innerHTML`.
#[derive(Clone, Debug)]
pub struct Context<Node> {
    /// The language it belongs to.
    pub namespace: Namespace,
    /// Its name.
    pub name: String,
    /// Its attributes.
    pub attributes: Vec<Attribute>,
    /// The nearest `<form>`, itself or around it.
    pub form: Option<Node>,
}

/// How far a [`Parser`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// It can go on at once.
    Working,
    /// It has read all input so far, and there may be more.
    Waiting,
    /// It has read everything.
    Done,
}

/// Parses HTML into a tree, by the HTML Standard, with one difference: a document
/// is never in quirks mode, whatever its DOCTYPE. The standard allows for that
/// itself, in the documents of `srcdoc`.
///
/// [Push](Self::push) text as it arrives, and [run](Self::run).
#[derive(Debug)]
pub struct Parser<S: TreeSink> {
    tokenizer: Tokenizer,
    builder: TreeBuilder<S>,
    stopped: Option<LimitReached>,
}

impl<S: TreeSink> Parser<S> {
    /// A parser for a document.
    pub fn new(sink: S, options: Options) -> Self {
        let builder = TreeBuilder::new(sink, options);
        Self {
            tokenizer: Tokenizer::new(),
            builder,
            stopped: None,
        }
    }

    /// A parser for a fragment. What it reads becomes the children of the returned
    /// node, an `<html>` element that only holds them.
    ///
    /// # Errors
    ///
    /// [`LimitReached::Nodes`].
    pub fn fragment(
        sink: S,
        context: &Context<S::Node>,
        options: Options,
    ) -> Result<(Self, S::Node), LimitReached> {
        let (builder, root) = TreeBuilder::fragment(sink, context, options)?;
        let mut parser = Self {
            tokenizer: Tokenizer::new(),
            builder,
            stopped: None,
        };
        parser.update_mode();
        Ok((parser, root))
    }

    /// Adds text to the end of the input.
    pub fn push(&mut self, text: &str) {
        self.tokenizer.push(text);
    }

    /// Says that no more input will come.
    pub fn finish(&mut self) {
        self.tokenizer.finish();
    }

    /// Reads on, for at most this many tokens, so that others get their turn.
    ///
    /// # Errors
    ///
    /// [`LimitReached`], and then always the same one: what is there is all that
    /// there will be.
    pub fn run(&mut self, tokens: usize) -> Result<Progress, LimitReached> {
        if let Some(limit) = self.stopped {
            return Err(limit);
        }
        for _ in 0..tokens {
            if self.builder.is_done() {
                return Ok(Progress::Done);
            }
            self.tokenizer
                .allow_cdata(self.builder.is_in_foreign_content());
            let Some(token) = self.tokenizer.next_token() else {
                return Ok(Progress::Waiting);
            };
            self.builder
                .process(token)
                .inspect_err(|limit| self.stopped = Some(*limit))?;
            self.update_mode();
        }
        Ok(Progress::Working)
    }

    /// The tree so far.
    pub fn sink(&self) -> &S {
        self.builder.sink()
    }

    /// Ends the parser and gives the tree.
    pub fn into_sink(self) -> S {
        self.builder.into_sink()
    }

    fn update_mode(&mut self) {
        if let Some(mode) = self.builder.take_mode() {
            self.tokenizer.set_mode(mode);
        }
    }
}

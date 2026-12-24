use crate::token::{Bracket, Token, TokenKind};
use crate::tokenizer::{preprocess, tokenize};

/// A piece of CSS and its tokens.
#[derive(Clone, Debug)]
pub struct Source {
    pub(crate) text: String,
    pub(crate) tokens: Vec<Token>,
}

impl Source {
    /// Reads CSS. There is always a result: CSS has no text that is not allowed,
    /// only parts that mean nothing.
    #[must_use]
    pub fn new(css: &str) -> Self {
        Self::read(css, false)
    }

    /// The same for the value of `unicode-range` in `@font-face`, where `U+26` is
    /// one token.
    #[must_use]
    pub fn with_unicode_ranges(css: &str) -> Self {
        Self::read(css, true)
    }

    fn read(css: &str, unicode_ranges: bool) -> Self {
        let text = preprocess(css).into_owned();
        let tokens = tokenize(&text, unicode_ranges);
        Self { text, tokens }
    }

    /// The text, with line ends made the same and no U+0000.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// All that is in it.
    #[must_use]
    pub fn values(&self) -> Values<'_> {
        Values {
            text: &self.text,
            tokens: &self.tokens,
        }
    }
}

/// Some values in a row, such as the prelude of a rule or what is in a pair of
/// brackets. The standard calls them component values.
#[derive(Clone, Debug)]
pub struct Values<'a> {
    pub(crate) text: &'a str,
    pub(crate) tokens: &'a [Token],
}

/// One value.
#[derive(Clone, Debug)]
pub enum Value<'a> {
    /// A token that opens nothing. It can be a closing bracket without an opening
    /// one.
    Token(&'a TokenKind),
    /// A function, by its name, and what it is given.
    Function(&'a str, Values<'a>),
    /// A pair of brackets, and what is in it.
    Block(Bracket, Values<'a>),
}

impl<'a> Values<'a> {
    /// The text they were written as, comments between them included.
    #[must_use]
    pub fn text(&self) -> &'a str {
        match (self.tokens.first(), self.tokens.last()) {
            (Some(first), Some(last)) => self.text.get(first.start..last.end).unwrap_or_default(),
            _ => "",
        }
    }

    /// Whether there are none, not even white space.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    /// The next one, without taking it.
    #[must_use]
    pub fn peek(&self) -> Option<Value<'a>> {
        self.clone().next()
    }

    /// Takes the next token if it is just this one. Not for one that opens
    /// something.
    pub fn eat(&mut self, kind: &TokenKind) -> bool {
        let is = matches!(self.peek(), Some(Value::Token(next)) if next == kind);
        if is {
            self.next();
        }
        is
    }

    /// Whether this token is anywhere in them, in brackets or not.
    #[must_use]
    pub fn contains(&self, kind: &TokenKind) -> bool {
        self.tokens.iter().any(|token| token.kind == *kind)
    }

    /// How many tokens they are.
    #[must_use]
    pub fn count_tokens(&self) -> usize {
        self.tokens.len()
    }

    /// Whether they are what the standard calls any value: without closing brackets
    /// that close nothing, and without strings and addresses that are broken.
    #[must_use]
    pub fn is_any_value(&self) -> bool {
        let mut closed = 0_usize;
        let mut closing = 0_usize;
        for token in self.tokens {
            match token.kind {
                TokenKind::BadString | TokenKind::BadUrl => return false,
                TokenKind::Close(_) => closing = closing.saturating_add(1),
                _ => closed = closed.saturating_add(usize::from(token.closed)),
            }
        }
        closed == closing
    }

    /// The same for a declaration, where `!` and `;` may be only in brackets.
    #[must_use]
    pub fn is_declaration_value(&self) -> bool {
        let refused =
            |kind: &TokenKind| matches!(kind, TokenKind::Semicolon | TokenKind::Delim('!'));
        self.is_any_value() && self.position_of(refused) == self.tokens.len()
    }

    /// Skips white space.
    pub fn skip_whitespace(&mut self) {
        while self.eat(&TokenKind::Whitespace) {}
    }

    /// The parts between commas. As the standard has it, nothing is no part, and
    /// nothing after a last comma is none either.
    pub fn split_commas(&self) -> impl Iterator<Item = Values<'a>> + use<'a> {
        let mut rest = self.clone();
        std::iter::from_fn(move || {
            if rest.is_empty() {
                return None;
            }
            let (part, next) = rest.split_at(rest.position_of(|kind| *kind == TokenKind::Comma));
            rest = next;
            rest.next();
            Some(part)
        })
    }

    /// The parts between commas, where nothing is one empty part, and so is nothing
    /// after a last comma.
    pub(crate) fn split_all(&self) -> impl Iterator<Item = Self> + use<'a> {
        let mut rest = Some(self.clone());
        std::iter::from_fn(move || {
            let values = rest.take()?;
            let (part, mut after) =
                values.split_at(values.position_of(|kind| *kind == TokenKind::Comma));
            if after.next().is_some() {
                rest = Some(after);
            }
            Some(part)
        })
    }

    /// Takes the next value, after any white space, as values of which it is the only
    /// one.
    pub fn take_one(&mut self) -> Option<Self> {
        self.skip_whitespace();
        let (one, rest) = self.split_at(self.tokens.first()?.length);
        *self = rest;
        Some(one)
    }

    /// The first so many values, not counting white space, and what comes after them.
    #[must_use]
    pub fn split_items(&self, count: usize) -> (Self, Self) {
        let mut rest = self.clone();
        for _ in 0..count {
            rest.take_one();
        }
        let taken = self.tokens.len().saturating_sub(rest.tokens.len());
        self.split_at(taken)
    }

    /// The one word that this is, if it is one.
    #[must_use]
    pub fn as_word(&self) -> Option<&'a str> {
        match self.clone().only()? {
            Value::Token(TokenKind::Ident(word)) => Some(word),
            _ => None,
        }
    }

    /// The one value there is, without white space around it.
    #[must_use]
    pub fn only(mut self) -> Option<Value<'a>> {
        self.skip_whitespace();
        let value = self.next()?;
        self.skip_whitespace();
        self.is_empty().then_some(value)
    }

    /// Where the first token is that is in no brackets and is wanted, or the end.
    pub(crate) fn position_of(&self, wanted: impl Fn(&TokenKind) -> bool) -> usize {
        let mut index = 0_usize;
        while let Some(token) = self.tokens.get(index) {
            if wanted(&token.kind) {
                break;
            }
            index = index.saturating_add(token.length);
        }
        index
    }

    pub(crate) fn split_at(&self, index: usize) -> (Self, Self) {
        let (a, b) = self
            .tokens
            .split_at_checked(index)
            .unwrap_or((self.tokens, &[]));
        (
            Self {
                text: self.text,
                tokens: a,
            },
            Self {
                text: self.text,
                tokens: b,
            },
        )
    }
}

impl<'a> Iterator for Values<'a> {
    type Item = Value<'a>;

    fn next(&mut self) -> Option<Value<'a>> {
        let first = self.tokens.first()?;
        let (this, rest) = self.split_at(first.length);
        *self = rest;
        let inside = || {
            let end = this.tokens.len().saturating_sub(usize::from(first.closed));
            Self {
                text: this.text,
                tokens: this.tokens.get(1..end).unwrap_or_default(),
            }
        };
        Some(match &first.kind {
            TokenKind::Function(name) => Value::Function(name, inside()),
            TokenKind::Open(bracket) => Value::Block(*bracket, inside()),
            kind => Value::Token(kind),
        })
    }
}

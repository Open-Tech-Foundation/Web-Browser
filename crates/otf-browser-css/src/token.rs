/// The smallest part of CSS, with its place in the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    /// What it is.
    pub kind: TokenKind,
    /// Where it begins, in bytes of the [text](crate::Source::text).
    pub start: usize,
    /// Where it ends.
    pub end: usize,
    /// How many tokens there are from here to where it closes, both included, if
    /// it opens something. Otherwise 1.
    pub(crate) length: usize,
    /// Whether it opens something that is closed.
    pub(crate) closed: bool,
}

/// What a token is. Names and strings are without their escapes.
#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    /// A name.
    Ident(Box<str>),
    /// A name and `(`.
    Function(Box<str>),
    /// `@` and a name.
    AtKeyword(Box<str>),
    /// `#` and a name.
    Hash {
        /// The name.
        name: Box<str>,
        /// Whether it can be that of an element.
        is_id: bool,
    },
    /// Text in quotes.
    String(Box<str>),
    /// Text in quotes that a line ended.
    BadString,
    /// `url()` with an address without quotes.
    Url(Box<str>),
    /// The same, with what may not be in one.
    BadUrl,
    /// A number.
    Number(Number),
    /// A number and `%`.
    Percentage(Number),
    /// A number and a unit.
    Dimension(Number, Box<str>),
    /// `U+` and a range of characters, only where
    /// [asked for](crate::Source::with_unicode_ranges).
    UnicodeRange {
        /// The first. It can be too large.
        start: u32,
        /// The last. It can be before the first.
        end: u32,
    },
    /// White space.
    Whitespace,
    /// `<!--`.
    Cdo,
    /// `-->`.
    Cdc,
    /// `:`.
    Colon,
    /// `;`.
    Semicolon,
    /// `,`.
    Comma,
    /// `(`, `[` or `{`.
    Open(Bracket),
    /// `)`, `]` or `}`.
    Close(Bracket),
    /// Any other character.
    Delim(char),
}

/// The three pairs of brackets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bracket {
    /// `()`.
    Round,
    /// `[]`.
    Square,
    /// `{}`.
    Curly,
}

/// A number, as it was written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Number {
    /// Its value. Never infinite.
    pub value: f64,
    /// Its value if it was written as an integer, or the nearest there is.
    pub integer: Option<i32>,
    /// Whether it began with `+` or `-`.
    pub signed: bool,
}

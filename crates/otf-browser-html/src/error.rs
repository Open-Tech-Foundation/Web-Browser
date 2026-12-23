use crate::input::Input;

/// The most errors kept at a time. A page can be nothing but errors.
const MAX_ERRORS: usize = 1000;

/// A place where the input breaks the rules of HTML. It never stops the parser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// Which rule.
    pub code: ErrorCode,
    /// The line, from 1.
    pub line: u32,
    /// The place in the line, from 1, in UTF-16 units: how scripts and developer
    /// tools count.
    pub column: u32,
}

macro_rules! codes {
    ($($name:ident = $code:literal,)*) => {
        /// The rules, by their names in the standard.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[non_exhaustive]
        pub enum ErrorCode {
            $(#[doc = concat!("`", $code, "`")] $name,)*
        }

        impl ErrorCode {
            /// Its name in the standard.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$name => $code,)*
                }
            }
        }
    };
}

codes! {
    AbruptClosingOfEmptyComment = "abrupt-closing-of-empty-comment",
    AbruptDoctypePublicIdentifier = "abrupt-doctype-public-identifier",
    AbruptDoctypeSystemIdentifier = "abrupt-doctype-system-identifier",
    AbsenceOfDigitsInNumericCharacterReference = "absence-of-digits-in-numeric-character-reference",
    CdataInHtmlContent = "cdata-in-html-content",
    CharacterReferenceOutsideUnicodeRange = "character-reference-outside-unicode-range",
    ControlCharacterInInputStream = "control-character-in-input-stream",
    ControlCharacterReference = "control-character-reference",
    DisallowedProcessingInstructionTarget = "disallowed-processing-instruction-target",
    DuplicateAttribute = "duplicate-attribute",
    EndTagWithAttributes = "end-tag-with-attributes",
    EndTagWithTrailingSolidus = "end-tag-with-trailing-solidus",
    EofBeforeTagName = "eof-before-tag-name",
    EofInCdata = "eof-in-cdata",
    EofInComment = "eof-in-comment",
    EofInDoctype = "eof-in-doctype",
    EofInProcessingInstruction = "eof-in-processing-instruction",
    EofInScriptHtmlCommentLikeText = "eof-in-script-html-comment-like-text",
    EofInTag = "eof-in-tag",
    IncorrectlyClosedComment = "incorrectly-closed-comment",
    IncorrectlyOpenedComment = "incorrectly-opened-comment",
    InvalidCharacterSequenceAfterDoctypeName = "invalid-character-sequence-after-doctype-name",
    InvalidFirstCharacterOfProcessingInstructionTarget = "invalid-first-character-of-processing-instruction-target",
    InvalidFirstCharacterOfTagName = "invalid-first-character-of-tag-name",
    InvalidProcessingInstructionTarget = "invalid-processing-instruction-target",
    MissingAttributeValue = "missing-attribute-value",
    MissingDoctypeName = "missing-doctype-name",
    MissingDoctypePublicIdentifier = "missing-doctype-public-identifier",
    MissingDoctypeSystemIdentifier = "missing-doctype-system-identifier",
    MissingEndTagName = "missing-end-tag-name",
    MissingQuoteBeforeDoctypePublicIdentifier = "missing-quote-before-doctype-public-identifier",
    MissingQuoteBeforeDoctypeSystemIdentifier = "missing-quote-before-doctype-system-identifier",
    MissingSemicolonAfterCharacterReference = "missing-semicolon-after-character-reference",
    MissingWhitespaceAfterDoctypePublicKeyword = "missing-whitespace-after-doctype-public-keyword",
    MissingWhitespaceAfterDoctypeSystemKeyword = "missing-whitespace-after-doctype-system-keyword",
    MissingWhitespaceBeforeDoctypeName = "missing-whitespace-before-doctype-name",
    MissingWhitespaceBetweenAttributes = "missing-whitespace-between-attributes",
    MissingWhitespaceBetweenDoctypePublicAndSystemIdentifiers = "missing-whitespace-between-doctype-public-and-system-identifiers",
    NestedComment = "nested-comment",
    NoncharacterCharacterReference = "noncharacter-character-reference",
    NoncharacterInInputStream = "noncharacter-in-input-stream",
    NullCharacterReference = "null-character-reference",
    SurrogateCharacterReference = "surrogate-character-reference",
    UnexpectedCharacterAfterDoctypeSystemIdentifier = "unexpected-character-after-doctype-system-identifier",
    UnexpectedCharacterInAttributeName = "unexpected-character-in-attribute-name",
    UnexpectedCharacterInUnquotedAttributeValue = "unexpected-character-in-unquoted-attribute-value",
    UnexpectedEqualsSignBeforeAttributeName = "unexpected-equals-sign-before-attribute-name",
    UnexpectedNullCharacter = "unexpected-null-character",
    UnexpectedSolidusInTag = "unexpected-solidus-in-tag",
    UnknownNamedCharacterReference = "unknown-named-character-reference",
}

/// Which character an error is about.
#[derive(Clone, Copy, Debug)]
pub(crate) enum At {
    /// The one just read, or the end if that was reached.
    Current,
    /// The one after it.
    Next,
}

/// Collects errors, if asked to. Places are worked out only then, so nobody else
/// pays for them.
#[derive(Debug)]
pub(crate) struct Reporter {
    enabled: bool,
    errors: Vec<ParseError>,
    /// How far into the input's buffer the places below are.
    offset: usize,
    next: (u32, u32),
    current: (u32, u32),
}

impl Reporter {
    pub(crate) fn new() -> Self {
        Self {
            enabled: false,
            errors: Vec::new(),
            offset: 0,
            next: (1, 1),
            current: (1, 1),
        }
    }

    pub(crate) fn enable(&mut self) {
        self.enabled = true;
    }

    pub(crate) fn take(&mut self) -> Vec<ParseError> {
        std::mem::take(&mut self.errors)
    }

    /// Catches up with the input, noting characters that may not be in it. To be
    /// called before the input drops what has been read.
    pub(crate) fn catch_up(&mut self, input: &Input) {
        if !self.enabled {
            return;
        }
        let read = input
            .buffer()
            .get(self.offset..input.position())
            .unwrap_or_default();
        self.offset = self.offset.max(input.position());
        for c in read.chars() {
            self.current = self.next;
            let (line, column) = self.next;
            self.next = match c {
                '\n' => (line.saturating_add(1), 1),
                _ if c.len_utf16() == 1 => (line, column.saturating_add(1)),
                _ => (line, column.saturating_add(2)),
            };
            if is_noncharacter(c) {
                self.add(ErrorCode::NoncharacterInInputStream, self.current);
            } else if is_control(c) && c != '\0' {
                self.add(ErrorCode::ControlCharacterInInputStream, self.current);
            }
        }
    }

    /// The input dropped its first `bytes`.
    pub(crate) fn drop_front(&mut self, bytes: usize) {
        self.offset = self.offset.saturating_sub(bytes);
    }

    pub(crate) fn report(&mut self, code: ErrorCode, input: &Input, at: At) {
        if self.enabled {
            self.catch_up(input);
            self.add(
                code,
                match at {
                    At::Current => self.current,
                    At::Next => self.next,
                },
            );
        }
    }

    fn add(&mut self, code: ErrorCode, (line, column): (u32, u32)) {
        if self.errors.len() < MAX_ERRORS {
            self.errors.push(ParseError { code, line, column });
        }
    }
}

/// A control character other than white space.
pub(crate) fn is_control(c: char) -> bool {
    c.is_control() && !matches!(c, '\t' | '\n' | '\x0C' | '\r')
}

/// A code point that will never be a character.
pub(crate) fn is_noncharacter(c: char) -> bool {
    matches!(c, '\u{FDD0}'..='\u{FDEF}') || u32::from(c) & 0xFFFE == 0xFFFE
}

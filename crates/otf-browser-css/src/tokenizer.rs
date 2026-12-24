use std::borrow::Cow;

use crate::token::{Bracket, Number, Token, TokenKind};

/// Makes the replacements that come before all else: one kind of line end, and no
/// U+0000.
pub(crate) fn preprocess(css: &str) -> Cow<'_, str> {
    if !css.contains(['\r', '\x0C', '\0']) {
        return Cow::Borrowed(css);
    }
    Cow::Owned(
        css.replace("\r\n", "\n")
            .replace(['\r', '\x0C'], "\n")
            .replace('\0', "\u{FFFD}"),
    )
}

/// All tokens of a text, linked.
pub(crate) fn tokenize(css: &str, unicode_ranges: bool) -> Vec<Token> {
    let mut input = Input { css, rest: css };
    let mut tokens: Vec<Token> = Vec::new();
    loop {
        input.skip_comments();
        let start = input.position();
        let Some(kind) = input.token(unicode_ranges) else {
            break;
        };
        tokens.push(Token {
            kind,
            start,
            end: input.position(),
            length: 1,
            closed: false,
        });
    }
    link(&mut tokens);
    tokens
}

/// Connects each bracket to where it closes. None may be connected yet.
pub(crate) fn link(tokens: &mut [Token]) {
    let mut open: Vec<(usize, Bracket)> = Vec::new();
    for index in 0..tokens.len() {
        match tokens.get(index).map(|token| &token.kind) {
            Some(TokenKind::Function(_)) => open.push((index, Bracket::Round)),
            Some(TokenKind::Open(bracket)) => open.push((index, *bracket)),
            Some(TokenKind::Close(bracket)) => {
                // One that closes nothing, or not what was opened last, is a token
                // like any other.
                if let Some((at, _)) = open.pop_if(|(_, last)| *last == *bracket)
                    && let Some(token) = tokens.get_mut(at)
                {
                    token.length = index.saturating_sub(at).saturating_add(1);
                    token.closed = true;
                }
            }
            _ => {}
        }
    }
    // The end of the text closes all.
    let count = tokens.len();
    for (at, _) in open {
        if let Some(token) = tokens.get_mut(at) {
            token.length = count.saturating_sub(at);
        }
    }
}

struct Input<'a> {
    css: &'a str,
    rest: &'a str,
}

impl<'a> Input<'a> {
    fn position(&self) -> usize {
        self.css.len().saturating_sub(self.rest.len())
    }

    /// The character after `skip` others.
    fn peek(&self, skip: usize) -> Option<char> {
        self.rest.chars().nth(skip)
    }

    fn next(&mut self) -> Option<char> {
        let mut characters = self.rest.chars();
        let next = characters.next();
        self.rest = characters.as_str();
        next
    }

    fn eat(&mut self, text: &str) -> bool {
        match self.rest.strip_prefix(text) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn eat_while(&mut self, keep: impl Fn(char) -> bool) -> &'a str {
        let start = self.rest;
        self.rest = start.trim_start_matches(keep);
        self.since(start)
    }

    /// What has been read since the rest was `start`.
    fn since(&self, start: &'a str) -> &'a str {
        // Not `strip_suffix`: that compares all of the rest.
        start
            .get(..start.len().saturating_sub(self.rest.len()))
            .unwrap_or_default()
    }

    /// The same, for at most this many characters.
    fn eat_some(&mut self, most: usize, keep: impl Fn(char) -> bool) -> &'a str {
        let count = self
            .rest
            .chars()
            .take(most)
            .take_while(|c| keep(*c))
            .map(char::len_utf8)
            .sum();
        let (eaten, rest) = self.rest.split_at_checked(count).unwrap_or_default();
        self.rest = rest;
        eaten
    }

    fn skip_comments(&mut self) {
        while self.eat("/*") {
            self.rest = self.rest.split_once("*/").map_or("", |(_, rest)| rest);
        }
    }

    fn token(&mut self, unicode_ranges: bool) -> Option<TokenKind> {
        let first = self.peek(0)?;
        if is_whitespace(first) {
            self.eat_while(is_whitespace);
            return Some(TokenKind::Whitespace);
        }
        if self.starts_number() {
            return Some(self.numeric());
        }
        if unicode_ranges
            && matches!(first, 'u' | 'U')
            && self.peek(1) == Some('+')
            && self
                .peek(2)
                .is_some_and(|c| c == '?' || c.is_ascii_hexdigit())
        {
            return Some(self.unicode_range());
        }
        if self.eat("-->") {
            return Some(TokenKind::Cdc);
        }
        if self.starts_ident(0) {
            return Some(self.ident_like());
        }
        self.next();
        Some(match first {
            '"' | '\'' => self.string(first),
            '#' if self.peek(0).is_some_and(is_ident) || self.starts_escape(0) => {
                let is_id = self.starts_ident(0);
                TokenKind::Hash {
                    name: self.ident(),
                    is_id,
                }
            }
            '@' if self.starts_ident(0) => TokenKind::AtKeyword(self.ident()),
            '<' if self.eat("!--") => TokenKind::Cdo,
            '(' => TokenKind::Open(Bracket::Round),
            ')' => TokenKind::Close(Bracket::Round),
            '[' => TokenKind::Open(Bracket::Square),
            ']' => TokenKind::Close(Bracket::Square),
            '{' => TokenKind::Open(Bracket::Curly),
            '}' => TokenKind::Close(Bracket::Curly),
            ':' => TokenKind::Colon,
            ';' => TokenKind::Semicolon,
            ',' => TokenKind::Comma,
            other => TokenKind::Delim(other),
        })
    }

    fn starts_escape(&self, skip: usize) -> bool {
        self.peek(skip) == Some('\\') && self.peek(skip.saturating_add(1)) != Some('\n')
    }

    fn starts_ident(&self, skip: usize) -> bool {
        match self.peek(skip) {
            Some('-') => {
                let next = skip.saturating_add(1);
                self.peek(next)
                    .is_some_and(|c| c == '-' || is_ident_start(c))
                    || self.starts_escape(next)
            }
            Some('\\') => self.starts_escape(skip),
            Some(c) => is_ident_start(c),
            None => false,
        }
    }

    fn starts_number(&self) -> bool {
        let digit = |skip| self.peek(skip).is_some_and(|c| c.is_ascii_digit());
        match self.peek(0) {
            Some('+' | '-') => digit(1) || self.peek(1) == Some('.') && digit(2),
            Some('.') => digit(1),
            _ => digit(0),
        }
    }

    fn ident(&mut self) -> Box<str> {
        let start = self.eat_while(is_ident);
        if !self.starts_escape(0) {
            return start.into();
        }
        let mut name = start.to_owned();
        while self.starts_escape(0) {
            self.next();
            name.push(self.escape());
            name.push_str(self.eat_while(is_ident));
        }
        name.into()
    }

    /// The character that an escape stands for. The backslash is read already.
    fn escape(&mut self) -> char {
        let digits = self.eat_some(6, |c| c.is_ascii_hexdigit());
        if digits.is_empty() {
            return self.next().unwrap_or(char::REPLACEMENT_CHARACTER);
        }
        self.eat_some(1, is_whitespace);
        let code = u32::from_str_radix(digits, 16).unwrap_or(0);
        char::from_u32(code)
            .filter(|c| *c != '\0')
            .unwrap_or(char::REPLACEMENT_CHARACTER)
    }

    fn ident_like(&mut self) -> TokenKind {
        let name = self.ident();
        if !self.eat("(") {
            return TokenKind::Ident(name);
        }
        if name.eq_ignore_ascii_case("url") {
            let quoted = self.rest.trim_start_matches(is_whitespace);
            if !quoted.starts_with(['"', '\'']) {
                return self.url();
            }
        }
        TokenKind::Function(name)
    }

    fn url(&mut self) -> TokenKind {
        self.eat_while(is_whitespace);
        let mut address = String::new();
        loop {
            address.push_str(self.eat_while(|c| {
                !matches!(c, '"' | '\'' | '(' | ')' | '\\') && !is_whitespace(c) && !is_control(c)
            }));
            if self.starts_escape(0) {
                self.next();
                address.push(self.escape());
                continue;
            }
            self.eat_while(is_whitespace);
            if self.rest.is_empty() || self.eat(")") {
                return TokenKind::Url(address.into());
            }
            break;
        }
        // Skip all of it, so that the rest is read as it was meant.
        loop {
            self.eat_while(|c| !matches!(c, ')' | '\\'));
            if self.starts_escape(0) {
                self.next();
                self.escape();
            } else if self.next() != Some('\\') {
                return TokenKind::BadUrl;
            }
        }
    }

    fn string(&mut self, quote: char) -> TokenKind {
        let mut text = String::new();
        loop {
            text.push_str(self.eat_while(|c| c != quote && c != '\n' && c != '\\'));
            match self.peek(0) {
                // The line end is a token of its own.
                Some('\n') => return TokenKind::BadString,
                Some('\\') => {
                    self.next();
                    if !self.eat("\n") && !self.rest.is_empty() {
                        text.push(self.escape());
                    }
                }
                _ => {
                    self.next();
                    return TokenKind::String(text.into());
                }
            }
        }
    }

    fn numeric(&mut self) -> TokenKind {
        let number = self.number();
        if self.starts_ident(0) {
            TokenKind::Dimension(number, self.ident())
        } else if self.eat("%") {
            TokenKind::Percentage(number)
        } else {
            TokenKind::Number(number)
        }
    }

    fn number(&mut self) -> Number {
        let start = self.rest;
        let digit = |c: char| c.is_ascii_digit();
        let sign = self.eat_some(1, |c| matches!(c, '+' | '-'));
        self.eat_while(digit);
        let mut is_integer = true;
        if self.peek(0) == Some('.') && self.peek(1).is_some_and(digit) {
            self.next();
            self.eat_while(digit);
            is_integer = false;
        }
        if matches!(self.peek(0), Some('e' | 'E')) {
            let signs = usize::from(matches!(self.peek(1), Some('+' | '-')));
            if self.peek(signs.saturating_add(1)).is_some_and(digit) {
                self.eat_some(signs.saturating_add(1), |_| true);
                self.eat_while(digit);
                is_integer = false;
            }
        }
        let text = self.since(start);
        let value = text.parse::<f64>().unwrap_or(0.0).clamp(f64::MIN, f64::MAX);
        let nearest = if sign == "-" { i32::MIN } else { i32::MAX };
        let integer = is_integer.then(|| text.parse().unwrap_or(nearest));
        Number {
            value,
            integer,
            signed: !sign.is_empty(),
        }
    }

    fn unicode_range(&mut self) -> TokenKind {
        let hex = |digits: &str| u32::from_str_radix(digits, 16).unwrap_or(0);
        self.next();
        self.next();
        let digits = self.eat_some(6, |c| c.is_ascii_hexdigit());
        let any = self.eat_some(6_usize.saturating_sub(digits.len()), |c| c == '?');
        if !any.is_empty() {
            let fill = |digit| hex(&format!("{digits}{}", any.replace('?', digit)));
            return TokenKind::UnicodeRange {
                start: fill("0"),
                end: fill("F"),
            };
        }
        let start = hex(digits);
        if self.peek(0) == Some('-') && self.peek(1).is_some_and(|c| c.is_ascii_hexdigit()) {
            self.next();
            let end = hex(self.eat_some(6, |c| c.is_ascii_hexdigit()));
            return TokenKind::UnicodeRange { start, end };
        }
        TokenKind::UnicodeRange { start, end: start }
    }
}

fn is_whitespace(c: char) -> bool {
    matches!(c, '\n' | '\t' | ' ')
}

fn is_control(c: char) -> bool {
    matches!(c, '\0'..='\x08' | '\x0B' | '\x0E'..='\x1F' | '\x7F')
}

fn is_ident(c: char) -> bool {
    is_ident_start(c) || c.is_ascii_digit() || c == '-'
}

fn is_ident_start(c: char) -> bool {
    matches!(c,
        'a'..='z' | 'A'..='Z' | '_' | '\u{B7}' | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}'
        | '\u{F8}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' | '\u{200C}' | '\u{200D}' | '\u{203F}'
        | '\u{2040}' | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}'
        | '\u{3001}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}'
        | '\u{10000}'..)
}

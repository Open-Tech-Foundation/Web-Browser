//! The words of a keymap.

use super::KeymapError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Token<'a> {
    /// A name or a keyword.
    Word(&'a str),
    /// The name of a key, in angle brackets.
    Key(&'a [u8]),
    /// Text in quotes, as it is written.
    Text(&'a [u8]),
    Number(u32),
    Sign(u8),
    End,
}

pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    pub(super) line: u32,
    pub(super) next: Token<'a>,
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Result<Self, KeymapError> {
        let mut reader = Self {
            bytes,
            at: 0,
            line: 1,
            next: Token::End,
        };
        reader.step()?;
        Ok(reader)
    }

    pub(super) fn syntax<T>(&self) -> Result<T, KeymapError> {
        Err(KeymapError::Syntax { line: self.line })
    }

    pub(super) fn unsupported<T>(&self) -> Result<T, KeymapError> {
        Err(KeymapError::Unsupported { line: self.line })
    }

    pub(super) fn unknown(&self, name: &[u8]) -> KeymapError {
        unknown(self.line, name)
    }

    /// The bytes from here on that `is_in` takes.
    fn run(&mut self, is_in: impl Fn(u8) -> bool) -> &'a [u8] {
        let rest = self.bytes.get(self.at..).unwrap_or_default();
        let length = rest.iter().position(|b| !is_in(*b)).unwrap_or(rest.len());
        self.at = self.at.saturating_add(length);
        rest.get(..length).unwrap_or_default()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// What is between here, after an opening mark, and `end`, which must be in the same line.
    fn until(&mut self, end: u8) -> Result<&'a [u8], KeymapError> {
        self.at = self.at.saturating_add(1);
        let inside = self.run(|b| b != end && b != b'\n');
        if self.peek() != Some(end) {
            return self.syntax();
        }
        self.at = self.at.saturating_add(1);
        Ok(inside)
    }

    /// Goes on to the next word, and gives the last one.
    pub(super) fn step(&mut self) -> Result<Token<'a>, KeymapError> {
        let space = self.run(|b| b.is_ascii_whitespace());
        let lines = space.iter().filter(|b| **b == b'\n').count();
        self.line = self
            .line
            .saturating_add(u32::try_from(lines).unwrap_or(u32::MAX));
        let next = match self.peek() {
            None => Token::End,
            Some(b'<') => Token::Key(self.until(b'>')?),
            Some(b'"') => Token::Text(self.until(b'"')?),
            Some(b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b'_') => {
                let word = self.run(|b| b.is_ascii_alphanumeric() || b == b'_');
                let Ok(word) = std::str::from_utf8(word) else {
                    return self.syntax();
                };
                match number(word) {
                    None => Token::Word(word),
                    Some(Some(number)) => Token::Number(number),
                    Some(None) => return self.syntax(),
                }
            }
            Some(
                sign @ (b'{' | b'}' | b'[' | b']' | b'(' | b')' | b';' | b',' | b'=' | b'+' | b'-'
                | b'!' | b'.'),
            ) => {
                self.at = self.at.saturating_add(1);
                Token::Sign(sign)
            }
            Some(_) => return self.syntax(),
        };
        Ok(std::mem::replace(&mut self.next, next))
    }

    /// Goes past this sign if it is next.
    pub(super) fn skip(&mut self, sign: u8) -> Result<bool, KeymapError> {
        let is_next = self.next == Token::Sign(sign);
        if is_next {
            self.step()?;
        }
        Ok(is_next)
    }

    pub(super) fn sign(&mut self, sign: u8) -> Result<(), KeymapError> {
        if self.skip(sign)? {
            Ok(())
        } else {
            self.syntax()
        }
    }

    pub(super) fn word(&mut self) -> Result<&'a str, KeymapError> {
        match self.next {
            Token::Word(word) => {
                self.step()?;
                Ok(word)
            }
            _ => self.syntax(),
        }
    }

    pub(super) fn number(&mut self) -> Result<u32, KeymapError> {
        match self.next {
            Token::Number(number) => {
                self.step()?;
                Ok(number)
            }
            _ => self.syntax(),
        }
    }

    pub(super) fn text(&mut self) -> Result<&'a [u8], KeymapError> {
        match self.next {
            Token::Text(text) => {
                self.step()?;
                Ok(text)
            }
            _ => self.syntax(),
        }
    }

    pub(super) fn key(&mut self) -> Result<&'a [u8], KeymapError> {
        match self.next {
            Token::Key(name) => {
                self.step()?;
                Ok(name)
            }
            _ => self.syntax(),
        }
    }

    /// `= 5;` and the like.
    pub(super) fn is(&mut self) -> Result<(), KeymapError> {
        self.sign(b'=')
    }

    pub(super) fn end(&mut self) -> Result<(), KeymapError> {
        self.sign(b';')
    }

    /// A number as in `[Group1]`, `[1]` or `[Level2]`, from 1 on.
    pub(super) fn index(&mut self, name: &str) -> Result<usize, KeymapError> {
        self.sign(b'[')?;
        let index = self.place(name)?;
        self.sign(b']')?;
        Ok(index)
    }

    /// `Group1`, `1` or `Level2`, but as a number from 0 on.
    pub(super) fn place(&mut self, name: &str) -> Result<usize, KeymapError> {
        let number = match self.step()? {
            Token::Number(number) => Some(number),
            Token::Word(word) => word
                .get(..name.len())
                .filter(|start| start.eq_ignore_ascii_case(name))
                .and_then(|_| word.get(name.len()..)?.parse().ok()),
            _ => None,
        };
        match number.and_then(|number| usize::try_from(number.checked_sub(1)?).ok()) {
            Some(index) => Ok(index),
            None => self.syntax(),
        }
    }

    /// Goes past everything up to the end of what is in these brackets.
    pub(super) fn pass(&mut self, open: u8, close: u8) -> Result<(), KeymapError> {
        self.sign(open)?;
        let mut depth = 1_usize;
        while depth > 0 {
            match self.step()? {
                Token::Sign(sign) if sign == open => depth = depth.saturating_add(1),
                Token::Sign(sign) if sign == close => depth = depth.saturating_sub(1),
                Token::End => return self.syntax(),
                _ => {}
            }
        }
        Ok(())
    }
}

pub(super) fn unknown(line: u32, name: &[u8]) -> KeymapError {
    KeymapError::Unknown {
        line,
        name: String::from_utf8_lossy(name).into_owned(),
    }
}

/// Nothing if it is a word, and nothing inside if it is a number that is too large. The names
/// of a few symbols begin with a digit.
fn number(word: &str) -> Option<Option<u32>> {
    if let Some(digits) = word.strip_prefix("0x") {
        let is_number = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_hexdigit());
        return is_number.then(|| u32::from_str_radix(digits, 16).ok());
    }
    word.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| word.parse().ok())
}

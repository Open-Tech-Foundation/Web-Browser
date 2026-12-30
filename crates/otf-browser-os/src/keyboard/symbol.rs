//! What a key stands for: a letter, or a function such as Escape.

use super::names::{CHARS, NAMES};

/// Unicode's characters are symbols too, from here on.
const UNICODE: u32 = 0x0100_0000;
/// The names that we do not know are numbered from here on. No symbol is as high.
const UNKNOWN: u32 = 0x8000_0000;

/// What a key stands for, by the numbers of XKB: a letter, or a function such as Escape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Symbol(pub u32);

impl Symbol {
    /// The symbol of this name, as in `Escape`, `Cyrillic_ie` or `U20AC`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        if let Ok(at) = NAMES.binary_search_by_key(&name, |entry| entry.0) {
            return NAMES.get(at).map(|entry| Self(entry.1));
        }
        let digits = name.strip_prefix('U')?;
        if !(4..=8).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let char = char::from_u32(u32::from_str_radix(digits, 16).ok()?)?;
        (!char.is_control()).then(|| Self::of(char))
    }

    /// The symbol of a character, by its number in Unicode, except in Latin-1.
    fn of(char: char) -> Self {
        match u32::from(char) {
            code @ (0x20..=0x7e | 0xa0..=0xff) => Self(code),
            code => Self(code | UNICODE),
        }
    }

    pub(super) fn unknown(number: usize) -> Self {
        Self(UNKNOWN | u32::try_from(number).unwrap_or(u32::MAX))
    }

    pub(super) fn is_unknown(self) -> bool {
        self.0 >= UNKNOWN
    }

    /// The character that it types. Return, Tab, Escape and the like have one too, a control
    /// character.
    #[must_use]
    pub fn char(self) -> Option<char> {
        let code = match self.0 {
            code @ (0x20..=0x7e | 0xa0..=0xff) => code,
            0xff80 => 0x20,
            code @ (0xff08..=0xff0b
            | 0xff0d
            | 0xff1b
            | 0xff89
            | 0xff8d
            | 0xffaa..=0xffb9
            | 0xffbd
            | 0xffff) => code & 0x7f,
            code @ 0x0100_0001..=0x0110_ffff => code & 0x00ff_ffff,
            code => {
                let at = CHARS.binary_search_by_key(&code, |entry| entry.0).ok()?;
                return CHARS.get(at).map(|entry| entry.1);
            }
        };
        char::from_u32(code)
    }

    /// Whether it is on the part of the keyboard with the numbers.
    pub(super) fn is_keypad(self) -> bool {
        (0xff80..=0xffbd).contains(&self.0)
    }

    /// The letter that Caps Lock makes of it, or itself.
    pub(super) fn upper(self) -> Self {
        let Some(char) = self.letter() else {
            return self;
        };
        // Unicode writes the capital of ß as SS. Keyboards have one of their own.
        let upper = if char == 'ß' {
            'ẞ'
        } else {
            only(char.to_uppercase()).unwrap_or(char)
        };
        if upper == char {
            return self;
        }
        if self.0 < UNICODE
            && let Some(old) = CHARS.iter().find(|entry| entry.1 == upper)
        {
            return Self(old.0);
        }
        Self::of(upper)
    }

    pub(super) fn is_lower(self) -> bool {
        self.letter().is_some_and(char::is_lowercase)
    }

    /// Whether it is a capital, or two letters of which the first is one, such as ǅ.
    pub(super) fn is_upper(self) -> bool {
        let is_upper = |char: char| {
            let is_changed = only(char.to_lowercase()) != Some(char);
            char.is_uppercase() || !char.is_lowercase() && is_changed
        };
        self.letter().is_some_and(is_upper)
    }

    /// Its character, if it can have another case. Those of Latin-1 have numbers of their
    /// own, and the ones that they have in Unicode do not count as letters.
    fn letter(self) -> Option<char> {
        let is_other = (UNICODE..=UNICODE | 0xff).contains(&self.0);
        self.char().filter(|_| !is_other)
    }
}

fn only(mut chars: impl Iterator<Item = char>) -> Option<char> {
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

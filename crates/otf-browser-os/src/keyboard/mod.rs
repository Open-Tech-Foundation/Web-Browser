//! Which letters the keys of a keyboard type.
//!
//! A desktop on Wayland describes the layout as text, in the format of XKB. This reads the
//! part of that format that `libxkbcommon` writes, with which all desktops make it: no
//! files, rules or includes. Anything else in it is an error.
//!
//! The desktop keeps count of the modifiers and tells their [`State`]. What the keys do to
//! them is in the text too, but is not needed here.

use std::collections::BTreeMap;

mod held;
mod names;
mod parse;
mod read;
mod symbol;

pub use held::{Key, KeyChange, KeyError, Keyboard};
pub use symbol::Symbol;

/// The longest text of a keymap, in bytes. Real ones have about 70,000.
pub const MAX_BYTES: usize = 1 << 20;
/// The highest number of a key. Those of Linux end at 775.
pub const MAX_CODE: u32 = 4095;
/// Names of keys, with the other names that they have.
pub const MAX_NAMES: usize = 8192;
/// Symbols of all keys together.
pub const MAX_SYMBOLS: usize = 16_384;
/// Layouts that one can switch between.
pub const MAX_GROUPS: usize = 32;
/// Meanings of one key in a layout.
pub const MAX_LEVELS: usize = 64;
/// Ways in which modifiers choose a level.
pub const MAX_TYPES: usize = 512;
/// Rules in one of them.
pub const MAX_RULES: usize = 256;
/// Rules for what symbols do.
pub const MAX_INTERPRETS: usize = 1024;

const LOCK: u32 = 1 << 1;
const CONTROL: u32 = 1 << 2;
/// The modifiers that have the same number in every keymap.
const REAL: u32 = 0xff;

/// Why a keymap cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeymapError {
    /// It has more than [`MAX_BYTES`].
    TooLarge,
    /// It has more of something than the limits in this module allow.
    TooMany {
        /// Of what.
        what: &'static str,
    },
    /// It is not written as a keymap.
    Syntax {
        /// In this line, from 1 on.
        line: u32,
    },
    /// The format has this, but desktops do not send it, and we do not know it.
    Unsupported {
        /// In this line, from 1 on.
        line: u32,
    },
    /// It uses a name that it does not explain.
    Unknown {
        /// In this line, from 1 on.
        line: u32,
        /// The name.
        name: String,
    },
}

impl std::fmt::Display for KeymapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(f, "the keymap is too long"),
            Self::TooMany { what } => write!(f, "the keymap has too many {what}"),
            Self::Syntax { line } => write!(f, "line {line} of the keymap is not valid"),
            Self::Unsupported { line } => {
                write!(
                    f,
                    "line {line} of the keymap has something we do not support"
                )
            }
            Self::Unknown { line, name } => {
                write!(f, "line {line} of the keymap has the unknown name {name:?}")
            }
        }
    }
}

impl std::error::Error for KeymapError {}

/// What the desktop says of the modifiers: one bit for each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Those whose keys are down.
    pub depressed: u32,
    /// Those that are on for the next key only.
    pub latched: u32,
    /// Those that are on until they are pressed again, such as Caps Lock.
    pub locked: u32,
    /// The layout, from 0 on.
    pub group: u32,
}

/// What a key means now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Typed {
    /// Usually one. Some layouts have keys that type several letters, and a key can have no
    /// meaning with these modifiers.
    pub symbols: Vec<Symbol>,
    /// What is written. With Control it is a control character, as in terminals.
    pub text: String,
}

/// The desktop's library knows a symbol that we do not, and this key has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownSymbol;

impl std::fmt::Display for UnknownSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the key has a symbol that we do not know")
    }
}

impl std::error::Error for UnknownSymbol {}

/// The layout of a keyboard, or several to switch between.
#[derive(Clone, Debug)]
pub struct Keymap {
    keys: BTreeMap<u32, Meanings>,
    types: Vec<Type>,
    groups: usize,
    /// The bits that stand for each modifier, in the order of their numbers.
    modifiers: Vec<u32>,
}

#[derive(Clone, Debug)]
struct Meanings {
    groups: Vec<Group>,
    /// What a layout that it does not have means for it.
    outside: Outside,
    repeats: bool,
}

#[derive(Clone, Debug)]
struct Group {
    /// The place of its type.
    kind: usize,
    levels: Vec<Vec<Symbol>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outside {
    Wrap,
    Clamp,
    /// It is as in this one.
    To(usize),
}

/// How modifiers choose the level of a key.
#[derive(Clone, Debug)]
struct Type {
    modifiers: u32,
    rules: Vec<Rule>,
}

#[derive(Clone, Copy, Debug)]
struct Rule {
    modifiers: u32,
    level: usize,
    /// These still act on the symbol: Caps Lock makes it a capital, for one.
    kept: u32,
}

impl Keymap {
    /// Reads the text of a keymap, as the desktop sends it.
    ///
    /// # Errors
    ///
    /// [`KeymapError`], if it is anything but what `libxkbcommon` writes.
    pub fn parse(text: &[u8]) -> Result<Self, KeymapError> {
        parse::keymap(text)
    }

    /// Whether a key types again and again while it is down.
    #[must_use]
    pub fn repeats(&self, code: u32) -> bool {
        self.key(code).is_some_and(|key| key.repeats)
    }

    /// The numbers of all its keys, as in the input events of Linux.
    pub fn codes(&self) -> impl Iterator<Item = u32> + '_ {
        self.keys.keys().filter_map(|code| code.checked_sub(8))
    }

    /// The number of its layouts.
    #[must_use]
    pub fn groups(&self) -> usize {
        self.groups
    }

    /// What a key means, by its number in the input events of Linux.
    ///
    /// # Errors
    ///
    /// [`UnknownSymbol`].
    pub fn typed(&self, code: u32, state: State) -> Result<Typed, UnknownSymbol> {
        let Some(key) = self.key(code) else {
            return Ok(Typed::default());
        };
        let modifiers = self.modifiers(state);
        let Some(group) = self.group(key, state.group) else {
            return Ok(Typed::default());
        };
        let (symbols, taken) = self.level(group, modifiers);
        if symbols.iter().any(|symbol| symbol.is_unknown()) {
            return Err(UnknownSymbol);
        }
        let is_on = |modifier| modifiers & modifier & !taken != 0;
        let capital = |symbol: Symbol| {
            if is_on(LOCK) { symbol.upper() } else { symbol }
        };
        let [symbol] = symbols else {
            let text = symbols.iter().filter_map(|symbol| symbol.char()).collect();
            return Ok(Typed {
                symbols: symbols.to_vec(),
                text,
            });
        };
        let mut typed = *symbol;
        if is_on(CONTROL) && typed.0 > 0x7f {
            // Control and a letter are the same in all layouts, if one of them is Latin.
            let latin = key
                .groups
                .iter()
                .find_map(|group| match self.level(group, modifiers).0 {
                    [symbol] if symbol.0 <= 0x7f => Some(*symbol),
                    _ => None,
                });
            typed = latin.unwrap_or(typed);
        }
        let char = capital(typed).char();
        let char = if is_on(CONTROL) {
            char.map(control)
        } else {
            char
        };
        Ok(Typed {
            symbols: vec![capital(*symbol)],
            text: char.into_iter().collect(),
        })
    }

    fn key(&self, code: u32) -> Option<&Meanings> {
        self.keys.get(&code.checked_add(8)?)
    }

    /// All modifiers that are on, as the bits that the types know.
    fn modifiers(&self, state: State) -> u32 {
        bits(
            &self.modifiers,
            state.depressed | state.latched | state.locked,
        )
    }

    fn group<'a>(&self, key: &'a Meanings, group: u32) -> Option<&'a Group> {
        let group = usize::try_from(group).ok()?.checked_rem(self.groups)?;
        let count = key.groups.len();
        let group = match key.outside {
            _ if group < count => group,
            Outside::Wrap => group.checked_rem(count)?,
            Outside::Clamp => count.checked_sub(1)?,
            Outside::To(other) if other < count => other,
            Outside::To(_) => 0,
        };
        key.groups.get(group)
    }

    /// The symbols of a key, and the modifiers that had a part in choosing them.
    fn level<'a>(&self, group: &'a Group, modifiers: u32) -> (&'a [Symbol], u32) {
        let Some(kind) = self.types.get(group.kind) else {
            return (&[], 0);
        };
        let on = modifiers & kind.modifiers;
        let rule = kind.rules.iter().find(|rule| rule.modifiers == on);
        let (level, kept) = rule.map_or((0, 0), |rule| (rule.level, rule.kept));
        let symbols = group.levels.get(level).map_or(&[][..], Vec::as_slice);
        (symbols, kind.modifiers & !kept)
    }
}

/// The bits that a set of modifiers stands for. The first eight stand for themselves.
fn bits(modifiers: &[u32], set: u32) -> u32 {
    let mut found = set & REAL;
    for (index, bits) in modifiers.iter().enumerate() {
        if u32::try_from(index).is_ok_and(|index| set & bit(index) != 0) {
            found |= bits;
        }
    }
    found
}

fn bit(index: u32) -> u32 {
    1_u32.checked_shl(index).unwrap_or(0)
}

/// What a terminal gets for Control and this character.
fn control(char: char) -> char {
    let code = match char {
        '@'..='~' | ' ' => u32::from(char) & 0x1f,
        '2' => 0,
        '3'..='7' => u32::from(char) & 0x07 | 0x18,
        '8' => 0x7f,
        '/' => 0x1f,
        _ => return char,
    };
    char::from_u32(code).unwrap_or(char)
}

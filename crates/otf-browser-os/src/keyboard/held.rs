//! A keyboard over time: its layout, its modifiers, and the key that is held down.

use std::time::{Duration, Instant};

use super::{Keymap, KeymapError, State, Typed};

/// A key, and what it means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// Its number, as in the input events of Linux. It stands for a place on the keyboard.
    pub code: u32,
    /// What happened to it.
    pub change: KeyChange,
    /// What it types now.
    pub typed: Result<Typed, KeyError>,
}

/// What happened to a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyChange {
    /// It was pressed.
    Down,
    /// It is still down, and types once more.
    Repeated,
    /// It is up again.
    Up,
}

/// Why nobody knows what a key types.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyError {
    /// The desktop has not told the layout.
    NoKeymap,
    /// We cannot read the layout.
    Keymap(KeymapError),
    /// The key has a symbol that we do not know.
    Symbol,
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoKeymap => write!(f, "the desktop has not told the layout of the keyboard"),
            Self::Keymap(e) => write!(f, "{e}"),
            Self::Symbol => write!(f, "{}", super::UnknownSymbol),
        }
    }
}

impl std::error::Error for KeyError {}

/// A keyboard, as the desktop tells of it.
#[derive(Debug)]
pub struct Keyboard {
    keymap: Result<Keymap, KeyError>,
    state: State,
    /// How long a key waits before it repeats, and how long between two times.
    pace: Option<(Duration, Duration)>,
    /// The key that repeats, and when it does next.
    held: Option<(u32, Instant)>,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            keymap: Err(KeyError::NoKeymap),
            state: State::default(),
            pace: None,
            held: None,
        }
    }
}

impl Keyboard {
    /// It has another layout from now on, or none that we know.
    pub fn set_keymap(&mut self, text: Result<&[u8], KeyError>) {
        self.held = None;
        self.keymap = text.and_then(|text| Keymap::parse(text).map_err(KeyError::Keymap));
    }

    /// Other modifiers are on.
    pub fn set_state(&mut self, state: State) {
        self.state = state;
    }

    /// How many times a second a key repeats, and after how many milliseconds it begins. With
    /// a rate of nothing it never does.
    pub fn set_pace(&mut self, rate: i32, delay: i32) {
        self.held = None;
        self.pace = u32::try_from(rate).ok().and_then(|rate| {
            let between = Duration::from_secs(1).checked_div(rate)?;
            let delay = u64::try_from(delay).unwrap_or(0);
            Some((Duration::from_millis(delay), between))
        });
    }

    fn key(&self, code: u32, change: KeyChange) -> Key {
        let typed = match &self.keymap {
            Ok(keymap) => keymap.typed(code, self.state).map_err(|_| KeyError::Symbol),
            Err(e) => Err(e.clone()),
        };
        Key {
            code,
            change,
            typed,
        }
    }

    /// A key is down. It takes the place of the one that repeats, if it does so itself.
    pub fn press(&mut self, code: u32, now: Instant) -> Key {
        if let (Ok(keymap), Some((delay, _))) = (&self.keymap, self.pace)
            && keymap.repeats(code)
        {
            self.held = now.checked_add(delay).map(|at| (code, at));
        }
        self.key(code, KeyChange::Down)
    }

    /// A key is up.
    pub fn release(&mut self, code: u32) -> Key {
        self.held = self.held.filter(|held| held.0 != code);
        self.key(code, KeyChange::Up)
    }

    /// Its keys go to somebody else.
    pub fn leave(&mut self) {
        self.held = None;
    }

    /// When a key repeats next.
    #[must_use]
    pub fn next(&self) -> Option<Instant> {
        self.held.map(|held| held.1)
    }

    /// The key that repeats, if it is time. After a long while it does so once, not for all
    /// the times that were missed.
    pub fn repeat(&mut self, now: Instant) -> Option<Key> {
        let (code, at) = self.held.filter(|held| held.1 <= now)?;
        let (_, between) = self.pace?;
        let next = at.checked_add(between)?.max(now);
        self.held = Some((code, next));
        Some(self.key(code, KeyChange::Repeated))
    }
}

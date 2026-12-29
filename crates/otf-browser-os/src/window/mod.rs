//! Windows on Wayland, and nothing else ([D44]).
//!
//! All windows belong to one thread, the one that has the [`Display`]. It sleeps only in
//! [`Display::wait`], which an event, a time or a [`Waker`] ends. Nothing else here waits,
//! apart from [`Display::connect`], so a slow page can never hold up a window ([D45]).
//!
//! [D44]: https://github.com/Open-Tech-Foundation/Web-Browser/blob/main/docs/DECISIONS.md
//! [D45]: https://github.com/Open-Tech-Foundation/Web-Browser/blob/main/docs/DECISIONS.md

mod pixels;
mod protocols;
mod wayland;

use std::{fmt, io};

pub use pixels::{Area, MAX_SIDE, Pixels, Size};
pub use wayland::{Display, Waker};

/// Names a window. No two windows of a [`Display`] ever have the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(u64);

/// What happened, and in which window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    /// The window.
    pub window: WindowId,
    /// What happened there.
    pub kind: EventKind,
}

/// What can happen to a window. Positions are in its own pixels, from its top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    /// It has another size or scale, or its first. It has to be drawn.
    Resized {
        /// The size in its own pixels.
        size: Size,
        /// How many pixels of the screen a picture for it needs.
        pixels: Size,
        /// How many pixels of the screen one of its own is, in 120ths.
        scale: u32,
    },
    /// It is a good time to show the next picture: the last one was taken, or there is room
    /// again after one was refused.
    Shown,
    /// The user wants to close it. It stays until [`Display::close`].
    CloseAsked,
    /// It has the keyboard now, or no longer.
    Focused(bool),
    /// The mouse is over it, here.
    PointerMoved {
        /// From the left.
        x: f64,
        /// From the top.
        y: f64,
    },
    /// The mouse has left it.
    PointerLeft,
    /// A button of the mouse.
    Button {
        /// Which one.
        button: Button,
        /// Whether it is down now.
        is_down: bool,
    },
    /// The wheel, or two fingers. More than nothing is to the right, and down.
    Scrolled {
        /// To the right.
        x: f64,
        /// Down.
        y: f64,
    },
    /// A key, by its place on the keyboard. What letter that is comes later (Q10).
    Key {
        /// Its number, as in the input events of Linux.
        code: u32,
        /// Whether it is down now.
        is_down: bool,
    },
    /// The keys that change the meaning of others.
    Modifiers(Modifiers),
}

/// A button of the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The main one, usually on the left.
    Main,
    /// The one for menus.
    Menu,
    /// The one in the middle.
    Middle,
    /// Back to the page before.
    Back,
    /// Forward again.
    Forward,
}

/// Which of these keys are down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Shift.
    pub shift: bool,
    /// Control.
    pub control: bool,
    /// Alt.
    pub alt: bool,
    /// The key with a logo.
    pub logo: bool,
}

/// How the mouse looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    /// An arrow.
    #[default]
    Arrow,
    /// A hand, over a link.
    Link,
    /// A beam, over text.
    Text,
    /// Something is going on, but the interface works.
    Progress,
    /// This cannot be done.
    Forbidden,
}

/// Why there is no window.
#[derive(Debug)]
#[non_exhaustive]
pub enum WindowError {
    /// No Wayland desktop was found.
    NoDesktop(String),
    /// The desktop lacks a protocol that windows need.
    Missing(&'static str),
    /// The connection has ended, and with it all windows.
    Lost(String),
    /// The system refused memory or a handle.
    System(io::Error),
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDesktop(why) => write!(f, "no Wayland desktop: {why}"),
            Self::Missing(name) => write!(f, "the desktop does not support `{name}`"),
            Self::Lost(why) => write!(f, "the connection to the desktop has ended: {why}"),
            Self::System(error) => write!(f, "the system refused: {error}"),
        }
    }
}

impl std::error::Error for WindowError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::System(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for WindowError {
    fn from(error: io::Error) -> Self {
        Self::System(error)
    }
}

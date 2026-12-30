//! What the browser needs from the operating system: windows, input, processes,
//! the sandbox and shared memory.
//!
//! **The only crate that may contain `unsafe`** (rule R7 in the
//! [architecture](https://github.com/Open-Tech-Foundation/Web-Browser/blob/main/docs/ARCHITECTURE.md)).
//! It is denied here too, and allowed item by item, with a reason. The interface
//! to other crates is safe.
//!
//! So far it has [windows](window), on Linux, and reads the layout of a [keyboard].

pub mod keyboard;
#[cfg(target_os = "linux")]
pub mod window;

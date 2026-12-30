//! Reads a keymap and prints what each key means with each modifier, for
//! `scripts/check-keymaps.py`.

#![forbid(unsafe_code)]

use std::io::{Read, Write};

use otf_browser_os::keyboard::{Keymap, State};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut text = Vec::new();
    std::io::stdin().read_to_end(&mut text)?;
    let keymap = Keymap::parse(&text)?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for code in keymap.codes() {
        writeln!(out, "{code} {}", u8::from(keymap.repeats(code)))?;
        // One more than there are, as the desktop could say any number.
        for group in 0..=u32::try_from(keymap.groups())? {
            for modifiers in 0..256 {
                // It does not matter which of the three it is.
                let mut state = State {
                    group,
                    ..State::default()
                };
                match modifiers % 3 {
                    0 => state.depressed = modifiers,
                    1 => state.latched = modifiers,
                    _ => state.locked = modifiers,
                }
                let Ok(typed) = keymap.typed(code, state) else {
                    writeln!(out, "unknown")?;
                    continue;
                };
                for symbol in &typed.symbols {
                    write!(out, "{:x},", symbol.0)?;
                }
                writeln!(out, " {}", typed.text.escape_unicode())?;
            }
        }
    }
    out.flush()?;
    Ok(())
}

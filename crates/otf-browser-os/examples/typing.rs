//! Opens a window and prints what each key types, for `scripts/check-typing.py`. Escape ends it.

#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::time::{Duration, Instant};

    use otf_browser_os::keyboard::KeyChange;
    use otf_browser_os::window::{Display, EventKind, Pixels, Size};

    let mut display = Display::connect()?;
    let size = Size {
        width: 300,
        height: 200,
    };
    let window = display.open("Typing", size);
    let end = Instant::now().checked_add(Duration::from_secs(20));
    while end.is_some_and(|end| Instant::now() < end) {
        for event in display.wait(end)? {
            match event.kind {
                EventKind::Resized { pixels, .. } => {
                    let bytes = vec![255; pixels.bytes()];
                    let picture = Pixels::new(pixels, &bytes).ok_or("a wrong size")?;
                    display.show(window, picture, &[pixels.all()])?;
                }
                EventKind::Focused(true) => println!("ready"),
                EventKind::Key(key) if key.change != KeyChange::Up => {
                    println!("{} {:?} {:?}", key.code, key.change, key.typed?.text);
                    if key.code == 1 {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
    }
    Err("nobody pressed Escape".into())
}

#[cfg(not(target_os = "linux"))]
fn main() {}

//! Opens windows, shows pictures in them and closes them again, for
//! `scripts/check-window.py`. Each step prints what it has seen.

#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::run()
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::thread;
    use std::time::{Duration, Instant};

    use otf_browser_os::window::{Area, Cursor, Display, EventKind, Pixels, Size, WindowId};

    const PATIENCE: Duration = Duration::from_secs(10);

    fn picture(size: Size, shade: u8) -> Vec<u8> {
        [shade, 128, 200, 255].repeat(size.bytes() / 4)
    }

    /// Waits for an event of a window, and gives what `pick` takes of it.
    fn next<T>(
        display: &mut Display,
        window: WindowId,
        what: &str,
        pick: impl Fn(EventKind) -> Option<T>,
    ) -> Result<T, Box<dyn Error>> {
        let end = Instant::now().checked_add(PATIENCE).ok_or("no time")?;
        while Instant::now() < end {
            for event in display.wait(Some(end))? {
                if event.window == window
                    && let Some(found) = pick(event.kind)
                {
                    println!("{what}");
                    return Ok(found);
                }
            }
        }
        Err(format!("waited for this in vain: {what}").into())
    }

    fn pixels(kind: EventKind) -> Option<Size> {
        match kind {
            EventKind::Resized { pixels, .. } => Some(pixels),
            _ => None,
        }
    }

    pub fn run() -> Result<(), Box<dyn Error>> {
        let mut display = Display::connect()?;
        println!("connected");
        let asked = Size {
            width: 640,
            height: 400,
        };
        let window = display.open("A window", asked);
        let size = next(&mut display, window, "has a size", pixels)?;
        let shown = |kind: EventKind| (kind == EventKind::Shown).then_some(());

        // More pictures than there are buffers, of which only the first is all new.
        let mut changed = size.all();
        for shade in 0..20 {
            let bytes = picture(size, shade);
            let picture = Pixels::new(size, &bytes).ok_or("a wrong size")?;
            if !display.show(window, picture, &[changed])? {
                return Err("the picture was refused".into());
            }
            next(&mut display, window, "is shown", shown)?;
            changed = Area {
                x: 10,
                y: 10,
                width: 50,
                height: 50,
            };
        }

        // Without a change nothing happens (R11).
        display.set_cursor(window, Cursor::Link);
        display.set_title(window, &"A long title. ".repeat(1000));
        let start = Instant::now();
        let end = start.checked_add(Duration::from_millis(500));
        let late: Vec<_> = display.wait(end)?;
        if !late.iter().any(|e| e.kind == EventKind::Shown) && start.elapsed().as_millis() >= 500 {
            println!("is quiet");
        }

        // Another thread can end a wait that has no end.
        let waker = display.waker();
        let other = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            waker.wake();
        });
        display.wait(None)?;
        other.join().map_err(|_| "the other thread ended")?;
        println!("is woken");

        // A picture of the wrong size is refused, and does no harm.
        let small = Size {
            width: 5,
            height: 5,
        };
        let bytes = picture(small, 0);
        let wrong = Pixels::new(small, &bytes).ok_or("a wrong size")?;
        if !display.show(window, wrong, &[small.all()])? {
            println!("refuses a wrong size");
        }

        // A second window lives on without the first.
        let second = display.open("Another", asked);
        let size = next(&mut display, second, "the second has a size", pixels)?;
        display.close(window);
        let bytes = picture(size, 9);
        let picture = Pixels::new(size, &bytes).ok_or("a wrong size")?;
        display.show(second, picture, &[size.all()])?;
        next(&mut display, second, "the second is shown", shown)?;
        if !display.show(window, picture, &[size.all()])? {
            println!("the first is closed");
        }
        println!("done");
        Ok(())
    }
}

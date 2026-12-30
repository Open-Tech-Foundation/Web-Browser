//! Shows a page in a window: `show page.html`. The wheel and the arrow keys scroll it, and
//! Escape ends it. `show --check` tries it by itself, for `scripts/check-window.py`.
//!
//! The window and the page are one program here, on threads of their own. In the browser they
//! are two (D31), with messages between them, once there are any (M2).

#![forbid(unsafe_code)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "for a check"
)]

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    match std::env::args().nth(1).as_deref() {
        Some("--check") => linux::check(),
        Some(file) => linux::show(std::fs::read_to_string(file)?),
        None => Err("which page?".into()),
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::time::{Duration, Instant};

    use otf_browser_os::keyboard::KeyChange;
    use otf_browser_os::window::{Display, EventKind, Pixels, Size, WindowId};
    use otf_browser_page::{Drawing, Fonts, Frames, OpenPage, PageError, PageView, Picture};

    type Result<T> = std::result::Result<T, Box<dyn Error>>;
    /// The bytes, and how far the page can be scrolled.
    type Drawn = std::result::Result<(Vec<u8>, (f64, f64)), PageError>;

    /// A page is late after this.
    const LATE: Duration = Duration::from_secs(3);

    /// What a window needs to know of the page that it shows.
    struct Tab {
        window: WindowId,
        frames: Frames<PageView, Drawn>,
        /// What is asked for, once the window has a size.
        view: Option<PageView>,
        /// The last picture that came.
        last: Option<Picture<PageView, Drawn>>,
        is_changed: bool,
        /// The window takes no picture at the moment.
        is_full: bool,
        is_late: bool,
    }

    impl Tab {
        fn new(display: &mut Display, frames: Frames<PageView, Drawn>) -> Self {
            let size = Size {
                width: 800,
                height: 600,
            };
            Self {
                window: display.open("OTF Web Browser", size),
                frames,
                view: None,
                last: None,
                is_changed: false,
                is_full: false,
                is_late: false,
            }
        }

        fn scroll(&mut self, by: f64) {
            let most = match &self.last {
                Some(Picture {
                    pixels: Ok((_, reach)),
                    ..
                }) => reach.1,
                _ => 0.0,
            };
            if let Some(view) = &mut self.view {
                let y = (view.y + by).clamp(0.0, most);
                if y.to_bits() != view.y.to_bits() {
                    view.y = y;
                    self.frames.ask(*view);
                    self.is_changed = true;
                }
            }
        }

        /// False if the window is to be closed.
        fn event(&mut self, event: EventKind) -> bool {
            match event {
                EventKind::Resized { pixels, scale, .. } => {
                    let view = PageView {
                        x: 0.0,
                        y: self.view.map_or(0.0, |view| view.y),
                        width: pixels.width,
                        height: pixels.height,
                        scale: f64::from(scale) / 120.0,
                    };
                    self.view = Some(view);
                    self.frames.ask(view);
                    self.is_changed = true;
                }
                EventKind::Shown => self.is_full = false,
                EventKind::Scrolled { y, .. } => self.scroll(y),
                EventKind::CloseAsked => return false,
                EventKind::Key(key) if key.change != KeyChange::Up => match key.code {
                    1 => return false,
                    103 => self.scroll(-40.0),
                    108 => self.scroll(40.0),
                    _ => {}
                },
                _ => {}
            }
            true
        }

        /// Shows what there is, which is never a reason to wait.
        fn update(&mut self, display: &mut Display) -> Result<()> {
            if let Some(picture) = self.frames.take() {
                if let Err(error) = &picture.pixels {
                    display.set_title(self.window, &error.to_string());
                }
                self.last = Some(picture);
                self.is_changed = true;
            }
            let is_late = self
                .frames
                .waits_since()
                .is_some_and(|at| at.elapsed() >= LATE);
            if is_late != self.is_late {
                let title = if is_late {
                    "This page does not answer"
                } else {
                    "OTF Web Browser"
                };
                display.set_title(self.window, title);
                self.is_late = is_late;
            }
            if let Some(view) = self.view
                && self.is_changed
                && !self.is_full
            {
                let bytes = place(&view, self.last.as_ref());
                let size = Size {
                    width: view.width,
                    height: view.height,
                };
                let pixels = Pixels::new(size, &bytes).ok_or("a wrong size")?;
                self.is_full = !display.show(self.window, pixels, &[size.all()])?;
                self.is_changed = self.is_full;
            }
            Ok(())
        }
    }

    /// The last picture where the page is now, with white where there is none yet.
    fn place(view: &PageView, last: Option<&Picture<PageView, Drawn>>) -> Vec<u8> {
        let side = |side: u32| usize::try_from(side).unwrap_or(0);
        let (width, height) = (side(view.width), side(view.height));
        let mut bytes = vec![255; width * height * 4];
        let Some(Picture {
            view: had,
            pixels: Ok((pixels, _)),
            ..
        }) = last
        else {
            return bytes;
        };
        if had.scale.to_bits() != view.scale.to_bits() || width == 0 || had.width == 0 {
            return bytes;
        }
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a cast of a float stops at the ends"
        )]
        let up = ((view.y - had.y) * view.scale).round() as i64;
        let common = width.min(side(had.width)) * 4;
        for (row, y) in bytes.chunks_exact_mut(width * 4).zip(up..) {
            let from = usize::try_from(y).ok();
            let old = from.and_then(|y| pixels.chunks_exact(side(had.width) * 4).nth(y));
            if let Some(old) = old {
                row[..common].copy_from_slice(&old[..common]);
            }
        }
        bytes
    }

    /// The threads of a page that is made of this.
    fn frames(html: String, display: &Display) -> Result<Frames<PageView, Drawn>> {
        let drawing = Drawing::new(&Fonts::bundled());
        let mut page = None;
        let work = move |view: &PageView| {
            let page = page.get_or_insert_with(|| OpenPage::new(&html, Fonts::bundled()));
            page.as_mut().map_err(|e| e.clone())?.scene(view)
        };
        let draw = move |view: &PageView, scene| {
            let (scene, reach) = scene?;
            Ok((drawing.draw(&scene, view)?, reach))
        };
        let waker = display.waker();
        Ok(Frames::start(work, draw, move || waker.wake())?)
    }

    pub fn show(html: String) -> Result<()> {
        let mut display = Display::connect()?;
        let frames = frames(html, &display)?;
        let mut tab = Tab::new(&mut display, frames);
        loop {
            // The time when the page is late, if it is not yet.
            let until = tab.frames.waits_since().and_then(|at| at.checked_add(LATE));
            for event in display.wait(until.filter(|_| !tab.is_late))? {
                if !tab.event(event.kind) {
                    return Ok(());
                }
            }
            tab.update(&mut display)?;
        }
    }

    /// Goes on for a while, or until this is so. The longest time that the window took for
    /// one round is less than a page could make it wait.
    fn until(
        display: &mut Display,
        tab: &mut Tab,
        is_so: impl Fn(&Tab) -> bool,
    ) -> Result<Duration> {
        let end = Instant::now() + Duration::from_secs(20);
        let mut longest = Duration::ZERO;
        while Instant::now() < end {
            let events = display.wait(Some(Instant::now() + Duration::from_millis(20)))?;
            let before = Instant::now();
            for event in events {
                tab.event(event.kind);
            }
            tab.update(display)?;
            longest = longest.max(before.elapsed());
            if is_so(tab) {
                return Ok(longest);
            }
        }
        Err("waited in vain".into())
    }

    pub fn check() -> Result<()> {
        let mut display = Display::connect()?;
        let html = "<style>body { margin: 0; background: rgb(255 0 0) }
            div { margin-top: 2000px }</style><div>end</div>";
        let page = frames(html.into(), &display)?;
        let mut tab = Tab::new(&mut display, page);
        let first = |tab: &Tab| {
            let last = tab.last.as_ref().and_then(|last| last.pixels.as_ref().ok());
            last.is_some_and(|(bytes, _)| bytes.starts_with(&[255, 0, 0, 255]))
        };
        until(&mut display, &mut tab, |tab| first(tab) && !tab.is_changed)?;
        println!("the page is shown");
        tab.scroll(500.0);
        let is_there = |tab: &Tab| tab.last.as_ref().is_some_and(|last| last.view.y > 499.0);
        until(&mut display, &mut tab, |tab| {
            is_there(tab) && !tab.is_changed
        })?;
        println!("it is scrolled");

        // From now on the page never comes back.
        let work = |_: &PageView| loop {
            std::hint::spin_loop();
        };
        tab.frames = Frames::start(work, |_, drawn| drawn, || {})?;
        for _ in 0..50 {
            tab.scroll(-1.0);
        }
        let took = until(&mut display, &mut tab, |tab| tab.is_late && !tab.is_changed)?;
        if took < Duration::from_millis(500) && tab.frames.take().is_none() {
            println!("a page that never ends holds up no window");
        }
        display.close(tab.window);
        println!("done");
        Ok(())
    }
}

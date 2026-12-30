//! The threads of a page: whoever shows its pictures never waits for it (D45).

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "a test may panic"
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use otf_browser_page::{Drawing, Fonts, Frames, OpenPage, PageError, PageView, Picture};

const PATIENCE: Duration = Duration::from_secs(20);

fn view(y: f64, width: u32) -> PageView {
    PageView {
        x: 0.0,
        y,
        width,
        height: 100,
        scale: 1.0,
    }
}

/// Waits for the next picture as a window would: until it is told of one.
fn next<V, P>(frames: &Frames<V, P>, told: &Receiver<()>) -> Picture<V, P> {
    told.recv_timeout(PATIENCE).unwrap();
    frames.take().unwrap()
}

#[test]
fn a_page_whose_layout_never_ends_holds_up_nobody() {
    let (begin, begun) = channel();
    let work = move |_: &u32| -> u32 {
        begin.send(()).unwrap();
        loop {
            std::hint::spin_loop();
        }
    };
    let frames = Frames::start(work, |_, scene| scene, || {}).unwrap();
    let start = Instant::now();
    frames.ask(0);
    begun.recv_timeout(PATIENCE).unwrap();
    let mut longest = Duration::ZERO;
    for number in 0..10_000 {
        let before = Instant::now();
        frames.ask(number);
        assert_eq!(frames.take(), None);
        longest = longest.max(before.elapsed());
    }
    // A frame of 60 Hz has 16 ms. The machine may take the processor away from us, but not
    // for as long as a page would.
    assert!(longest < Duration::from_millis(500), "{longest:?}");
    // The window can tell for how long, and offer to end the page.
    assert!(frames.waits_since().unwrap() >= start);
    let before = Instant::now();
    drop(frames);
    assert!(before.elapsed() < Duration::from_millis(500));
}

#[test]
fn later_news_replaces_older() {
    let (begin, begun) = channel();
    let (go, wait) = channel::<()>();
    let (tell, told) = channel();
    let work = move |view: &u32| {
        begin.send(*view).unwrap();
        wait.recv().unwrap();
        *view * 2
    };
    let frames = Frames::start(work, |_, scene| scene, move || tell.send(()).unwrap()).unwrap();
    frames.ask(1);
    assert_eq!(begun.recv_timeout(PATIENCE), Ok(1));
    for number in 2..=100 {
        frames.ask(number);
    }
    go.send(()).unwrap();
    go.send(()).unwrap();
    let first = next(&frames, &told);
    assert_eq!((first.number, first.view, first.pixels), (1, 1, 2));
    // All between were never begun.
    let second = next(&frames, &told);
    assert_eq!((second.number, second.view, second.pixels), (2, 100, 200));
    assert_eq!(frames.waits_since(), None);
}

#[test]
fn a_page_begins_nothing_before_its_picture_is_taken() {
    let count = Arc::new(AtomicUsize::new(0));
    let (tell, told) = channel();
    let counter = Arc::clone(&count);
    let work = move |_: &u32| counter.fetch_add(1, Ordering::SeqCst);
    let frames = Frames::start(work, |_, scene| scene, move || tell.send(()).unwrap()).unwrap();
    frames.ask(1);
    told.recv_timeout(PATIENCE).unwrap();
    for number in 0..100 {
        frames.ask(number);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert!(frames.take().is_some());
    assert_eq!(next(&frames, &told).view, 99);
}

/// The colour of a pixel in the first column.
fn color(page: &mut OpenPage, view: PageView, y: usize) -> [u8; 3] {
    let (scene, _) = page.scene(&view).unwrap();
    let pixels = Drawing::new(&Fonts::bundled()).draw(&scene, &view).unwrap();
    let at = y * usize::try_from(view.width).unwrap() * 4;
    pixels[at..at + 3].try_into().unwrap()
}

const PAGE: &str = "<style>
    body { margin: 0 }
    div { height: 150px; background: rgb(255 0 0) }
    p { height: 250px; margin: 0; background: rgb(0 255 0) }
    @media (width < 300px) { div { background: rgb(0 0 255) } }
</style><div></div><p>";

#[test]
fn an_open_page_scrolls_and_has_other_styles_at_another_size() {
    let mut page = OpenPage::new(PAGE, Fonts::bundled()).unwrap();
    assert_eq!(color(&mut page, view(0.0, 400), 50), [255, 0, 0]);
    assert_eq!(page.scene(&view(0.0, 400)).unwrap().1, (0.0, 300.0));
    assert_eq!(color(&mut page, view(100.0, 400), 40), [255, 0, 0]);
    assert_eq!(color(&mut page, view(100.0, 400), 60), [0, 255, 0]);
    assert_eq!(color(&mut page, view(0.0, 200), 50), [0, 0, 255]);
    let large = PageView {
        scale: 2.0,
        ..view(0.0, 400)
    };
    // The window is as wide as 200 pixels of the page.
    assert_eq!(color(&mut page, large, 50), [0, 0, 255]);
}

#[test]
fn a_page_that_is_too_much_says_so_each_time() {
    let deep = "<div>".repeat(5000);
    let error = OpenPage::new(&deep, Fonts::bundled()).unwrap_err();
    assert!(matches!(error, PageError::Document(_)), "{error}");
}

#[test]
fn a_page_works_on_threads() {
    let (tell, told) = channel();
    let mut page = None;
    let drawing = Drawing::new(&Fonts::bundled());
    let work = move |view: &PageView| {
        page.get_or_insert_with(|| OpenPage::new(PAGE, Fonts::bundled()).unwrap())
            .scene(view)
            .unwrap()
            .0
    };
    let draw = move |view: &PageView, scene| drawing.draw(&scene, view).unwrap();
    let frames = Frames::start(work, draw, move || tell.send(()).unwrap()).unwrap();
    for (y, wanted) in [(0.0, [255, 0, 0]), (200.0, [0, 255, 0])] {
        frames.ask(view(y, 400));
        let picture = next(&frames, &told);
        assert_eq!(picture.pixels.len(), 400 * 100 * 4);
        assert_eq!(picture.pixels[..3], wanted);
    }
}

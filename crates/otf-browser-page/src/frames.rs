//! The threads of a page: one makes its pictures ready to be drawn, one draws them, and
//! whoever shows them waits for neither.

use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

/// A finished picture of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture<V, P> {
    /// How many were begun up to this one.
    pub number: u64,
    /// What was asked for.
    pub view: V,
    /// What was drawn.
    pub pixels: P,
}

/// A page at work on threads of its own.
///
/// Nothing here waits for the page. What is asked for replaces what was asked for before, if
/// the page has not begun with it. A page makes one picture at a time, and the next only when
/// that one was [taken](Self::take).
///
/// Dropping this tells the threads to end. It does not wait until they do: a page that never
/// comes back can only be ended with its process.
#[derive(Debug)]
pub struct Frames<V, P> {
    shared: Arc<Shared<V, P>>,
}

#[derive(Debug)]
struct Shared<V, P> {
    state: Mutex<State<V, P>>,
    /// The page can begin with a picture, or has to end.
    changed: Condvar,
}

#[derive(Debug)]
struct State<V, P> {
    asked: Option<(V, Instant)>,
    /// When the oldest thing was asked for that has no picture yet.
    since: Option<Instant>,
    /// A picture was begun, and nobody has taken it.
    is_begun: bool,
    ready: Option<Picture<V, P>>,
    number: u64,
    is_over: bool,
}

impl<V, P> Shared<V, P> {
    /// Nobody holds this for longer than it takes to move a few values, so that it is no
    /// wait, whatever the page does.
    fn state(&self) -> MutexGuard<'_, State<V, P>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next thing to do, once there is one. Nothing if this is over.
    fn next(&self) -> Option<(u64, V)> {
        let mut state = self.state();
        loop {
            if state.is_over {
                return None;
            }
            if !state.is_begun
                && let Some((view, _)) = state.asked.take()
            {
                state.is_begun = true;
                state.number = state.number.saturating_add(1);
                return Some((state.number, view));
            }
            let woken = self.changed.wait(state);
            state = woken.unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl<V, P> Frames<V, P>
where
    V: Clone + Send + 'static,
    P: Send + 'static,
{
    /// Starts the threads. `work` does what the page has to do for a picture, `draw` makes
    /// the picture of it, and `tell` says that there is one.
    ///
    /// # Errors
    ///
    /// If the system gives no more threads.
    pub fn start<S: Send + 'static>(
        mut work: impl FnMut(&V) -> S + Send + 'static,
        mut draw: impl FnMut(&V, S) -> P + Send + 'static,
        tell: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                asked: None,
                since: None,
                is_begun: false,
                ready: None,
                number: 0,
                is_over: false,
            }),
            changed: Condvar::new(),
        });
        // If the second one cannot start, this ends the first.
        let frames = Self {
            shared: Arc::clone(&shared),
        };
        type Scene<V, S> = (u64, V, S);
        let (send, receive): (SyncSender<Scene<V, S>>, Receiver<_>) = sync_channel(1);
        let page = Arc::clone(&shared);
        thread::Builder::new().name("page".into()).spawn(move || {
            while let Some((number, view)) = page.next() {
                let scene = work(&view);
                if send.send((number, view, scene)).is_err() {
                    return;
                }
            }
        })?;
        thread::Builder::new()
            .name("drawing".into())
            .spawn(move || {
                for (number, view, scene) in receive {
                    let pixels = draw(&view, scene);
                    let mut state = shared.state();
                    if state.is_over {
                        return;
                    }
                    state.ready = Some(Picture {
                        number,
                        view,
                        pixels,
                    });
                    drop(state);
                    tell();
                }
            })?;
        Ok(frames)
    }
}

impl<V, P> Frames<V, P> {
    /// Asks for a picture. It takes the place of what was asked for before, unless the page
    /// has begun with that.
    pub fn ask(&self, view: V) {
        let now = Instant::now();
        let mut state = self.shared.state();
        state.asked = Some((view, now));
        state.since.get_or_insert(now);
        drop(state);
        self.shared.changed.notify_one();
    }

    /// The picture that is finished, if there is one. The page goes on with the next.
    #[must_use]
    pub fn take(&self) -> Option<Picture<V, P>> {
        let mut state = self.shared.state();
        let picture = state.ready.take()?;
        state.is_begun = false;
        state.since = state.asked.as_ref().map(|asked| asked.1);
        drop(state);
        self.shared.changed.notify_one();
        Some(picture)
    }

    /// Since when a picture has been asked for that is not there yet.
    #[must_use]
    pub fn waits_since(&self) -> Option<Instant> {
        self.shared.state().since
    }
}

impl<V, P> Drop for Frames<V, P> {
    fn drop(&mut self) {
        self.shared.state().is_over = true;
        self.shared.changed.notify_all();
    }
}

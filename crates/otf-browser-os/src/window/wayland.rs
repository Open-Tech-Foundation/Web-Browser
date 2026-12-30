//! The connection to the desktop, and what it says.

use std::collections::BTreeMap;
use std::fs::File;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use rustix::fs::{MemfdFlags, ftruncate, memfd_create};
use wayland_client::backend::WaylandError;
use wayland_client::globals::{BindError, GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm,
    wl_shm_pool, wl_surface,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop};

use crate::keyboard::{self, KeyError, Keyboard, KeymapError};

use super::pixels::Stale;
use super::protocols::cursor_shape::{
    wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
    wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
};
use super::protocols::decoration::{
    zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
    zxdg_toplevel_decoration_v1::{Mode, ZxdgToplevelDecorationV1},
};
use super::protocols::fractional_scale::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use super::protocols::viewporter::{wp_viewport::WpViewport, wp_viewporter::WpViewporter};
use super::protocols::xdg_shell::{xdg_surface, xdg_toplevel, xdg_wm_base};
use super::{
    Area, Button, Cursor, Event, EventKind, MAX_SIDE, Modifiers, Pixels, Size, WindowError,
    WindowId,
};

/// The scale of a screen without one, in 120ths.
const PLAIN: u32 = 120;
/// One is shown, one waits to be, and one is written.
const MAX_BUFFERS: usize = 3;

/// The desktop, and all windows on it.
#[derive(Debug)]
pub struct Display {
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
    woken: Arc<OwnedFd>,
}

/// Ends [`Display::wait`], from any thread.
#[derive(Clone, Debug)]
pub struct Waker(Arc<OwnedFd>);

impl Waker {
    /// Ends the wait that is going on, or else the next one.
    pub fn wake(&self) {
        // It fails only if so many wakes wait that one more says nothing new.
        let _ = rustix::io::write(&*self.0, &1_u64.to_ne_bytes());
    }
}

/// What the desktop offers.
#[derive(Debug)]
struct Offers {
    compositor: wl_compositor::WlCompositor,
    shm: wl_shm::WlShm,
    shell: xdg_wm_base::XdgWmBase,
    viewporter: Option<WpViewporter>,
    scales: Option<WpFractionalScaleManagerV1>,
    decorations: Option<ZxdgDecorationManagerV1>,
    cursors: Option<WpCursorShapeManagerV1>,
}

#[derive(Debug)]
struct State {
    offers: Offers,
    handle: QueueHandle<Self>,
    windows: BTreeMap<WindowId, Window>,
    next: u64,
    events: Vec<Event>,
    pointer: Option<Pointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    keys: Keyboard,
    /// The window that has the keyboard.
    focus: Option<WindowId>,
}

#[derive(Debug)]
struct Pointer {
    pointer: wl_pointer::WlPointer,
    cursors: Option<WpCursorShapeDeviceV1>,
    /// The window that it is over.
    over: Option<WindowId>,
    /// Names the time when it came there.
    serial: u32,
    /// What was scrolled since the last frame of events.
    scrolled: (f64, f64),
}

#[derive(Debug)]
struct Window {
    surface: wl_surface::WlSurface,
    shell: xdg_surface::XdgSurface,
    toplevel: xdg_toplevel::XdgToplevel,
    decoration: Option<ZxdgToplevelDecorationV1>,
    /// The two that a scale with a fraction needs.
    fraction: Option<(WpFractionalScaleV1, WpViewport)>,
    size: Size,
    /// What the desktop asks for, until it says that this is all.
    asked: Option<Size>,
    /// In 120ths of a pixel of the screen.
    scale: u32,
    /// What the last event said, once there was one.
    told: Option<(Size, u32)>,
    cursor: Cursor,
    buffers: Vec<Buffer>,
    /// A picture was refused because all buffers were in use.
    is_refused: bool,
}

#[derive(Debug)]
struct Buffer {
    file: File,
    buffer: wl_buffer::WlBuffer,
    size: Size,
    /// The desktop still reads it.
    is_used: bool,
    stale: Stale,
}

impl Window {
    fn pixels(&self) -> Size {
        self.size.scaled(self.scale)
    }

    /// Buffers of another size go, but not while the desktop reads them.
    fn drop_old_buffers(&mut self) {
        let size = self.pixels();
        self.buffers.retain(|buffer| {
            let stays = buffer.is_used || buffer.size == size;
            if !stays {
                buffer.buffer.destroy();
            }
            stays
        });
    }

    fn end(self) {
        for buffer in self.buffers {
            buffer.buffer.destroy();
        }
        if let Some((scale, viewport)) = self.fraction {
            scale.destroy();
            viewport.destroy();
        }
        if let Some(decoration) = self.decoration {
            decoration.destroy();
        }
        self.toplevel.destroy();
        self.shell.destroy();
        self.surface.destroy();
    }
}

impl Display {
    /// Finds the desktop of the user. This waits for its first answers.
    ///
    /// # Errors
    ///
    /// [`WindowError`].
    pub fn connect() -> Result<Self, WindowError> {
        let connection = Connection::connect_to_env();
        let connection = connection.map_err(|e| WindowError::NoDesktop(e.to_string()))?;
        let found = registry_queue_init::<State>(&connection);
        let (globals, queue) = found.map_err(|e| WindowError::Lost(e.to_string()))?;
        let handle = queue.handle();
        let offers = Offers {
            compositor: needed(&globals, &handle, 4..=6, "wl_compositor")?,
            shm: needed(&globals, &handle, 1..=1, "wl_shm")?,
            shell: needed(&globals, &handle, 1..=5, "xdg_wm_base")?,
            viewporter: globals.bind(&handle, 1..=1, ()).ok(),
            scales: globals.bind(&handle, 1..=1, ()).ok(),
            decorations: globals.bind(&handle, 1..=1, ()).ok(),
            cursors: globals.bind(&handle, 1..=1, ()).ok(),
        };
        // Its events bring the mouse and the keyboard.
        let _: Option<wl_seat::WlSeat> = globals.bind(&handle, 5..=7, ()).ok();
        let woken = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK);
        let mut display = Self {
            connection,
            queue,
            state: State {
                offers,
                handle,
                windows: BTreeMap::new(),
                next: 0,
                events: Vec::new(),
                pointer: None,
                keyboard: None,
                keys: Keyboard::default(),
                focus: None,
            },
            woken: Arc::new(woken.map_err(std::io::Error::from)?),
        };
        let answered = display.queue.roundtrip(&mut display.state);
        answered.map_err(|e| WindowError::Lost(e.to_string()))?;
        Ok(display)
    }

    /// Ends [`wait`](Self::wait) from another thread.
    #[must_use]
    pub fn waker(&self) -> Waker {
        Waker(Arc::clone(&self.woken))
    }

    /// Opens a window. It can be seen once it has a picture, which it wants with its first
    /// [`EventKind::Resized`]. The desktop may give it another size.
    pub fn open(&mut self, title: &str, size: Size) -> WindowId {
        let State {
            offers,
            handle,
            windows,
            next,
            ..
        } = &mut self.state;
        let id = WindowId(*next);
        *next = next.saturating_add(1);
        let surface = offers.compositor.create_surface(handle, id);
        let shell = offers.shell.get_xdg_surface(&surface, handle, id);
        let toplevel = shell.get_toplevel(handle, id);
        toplevel.set_title(short(title));
        toplevel.set_app_id("org.opentechf.Browser".to_owned());
        let decoration = offers.decorations.as_ref().map(|decorations| {
            let decoration = decorations.get_toplevel_decoration(&toplevel, handle, ());
            decoration.set_mode(Mode::ServerSide);
            decoration
        });
        // Without both, only whole scales can be sharp.
        let fraction = offers.scales.as_ref().zip(offers.viewporter.as_ref());
        let fraction = fraction.map(|(scales, viewporter)| {
            (
                scales.get_fractional_scale(&surface, handle, id),
                viewporter.get_viewport(&surface, handle, ()),
            )
        });
        surface.commit();
        let window = Window {
            surface,
            shell,
            toplevel,
            decoration,
            fraction,
            size: Size {
                width: size.width.clamp(1, MAX_SIDE),
                height: size.height.clamp(1, MAX_SIDE),
            },
            asked: None,
            scale: PLAIN,
            told: None,
            cursor: Cursor::default(),
            buffers: Vec::new(),
            is_refused: false,
        };
        windows.insert(id, window);
        id
    }

    /// Gives a window another title.
    pub fn set_title(&mut self, window: WindowId, title: &str) {
        if let Some(window) = self.state.windows.get(&window) {
            window.toplevel.set_title(short(title));
        }
    }

    /// How the mouse looks over a window.
    pub fn set_cursor(&mut self, window: WindowId, cursor: Cursor) {
        if let Some(found) = self.state.windows.get_mut(&window)
            && found.cursor != cursor
        {
            found.cursor = cursor;
            self.state.show_cursor(window);
        }
    }

    /// Closes a window. There are no more events of it.
    pub fn close(&mut self, window: WindowId) {
        if let Some(found) = self.state.windows.remove(&window) {
            found.end();
        }
        self.state.events.retain(|event| event.window != window);
    }

    /// Shows a picture. `changed` is where it differs from the last one that was shown.
    ///
    /// It is `false` if the picture was not taken: it has the wrong size, as the window has
    /// changed since, or the desktop still reads all others. Then the next event tells when
    /// to try again. `changed` has to hold these changes too then.
    ///
    /// # Errors
    ///
    /// [`WindowError`].
    pub fn show(
        &mut self,
        window: WindowId,
        picture: Pixels<'_>,
        changed: &[Area],
    ) -> Result<bool, WindowError> {
        let State {
            offers,
            handle,
            windows,
            ..
        } = &mut self.state;
        let Some(found) = windows.get_mut(&window) else {
            return Ok(false);
        };
        let size = picture.size();
        if found.told.is_none() || size != found.pixels() {
            return Ok(false);
        }
        found.drop_old_buffers();
        let is_free = |buffer: &Buffer| !buffer.is_used && buffer.size == size;
        if !found.buffers.iter().any(is_free) {
            let fitting = found.buffers.iter().filter(|b| b.size == size).count();
            let old = found.buffers.len().saturating_sub(fitting);
            if fitting >= MAX_BUFFERS || old >= MAX_BUFFERS {
                found.is_refused = true;
                return Ok(false);
            }
            let new = Buffer::new(&offers.shm, handle, window, size)?;
            found.buffers.push(new);
        }
        for buffer in &mut found.buffers {
            buffer.stale.add(changed);
        }
        let Some(buffer) = found.buffers.iter_mut().find(|buffer| is_free(buffer)) else {
            return Ok(false);
        };
        for area in buffer.stale.take() {
            picture.copy(area, |at, bytes| buffer.file.write_all_at(bytes, at))?;
        }
        buffer.is_used = true;
        found.is_refused = false;

        let surface = &found.surface;
        surface.attach(Some(&buffer.buffer), 0, 0);
        for area in changed.iter().filter_map(|area| area.inside(size)) {
            let [x, y, width, height] = [area.x, area.y, area.width, area.height].map(signed);
            surface.damage_buffer(x, y, width, height);
        }
        match &found.fraction {
            Some((_, viewport)) => {
                viewport.set_destination(signed(found.size.width), signed(found.size.height));
            }
            None => surface.set_buffer_scale(signed(found.scale / PLAIN)),
        }
        surface.frame(handle, window);
        surface.commit();
        Ok(true)
    }

    /// Sleeps until something happens, or until a time, and tells what it was. That is
    /// nothing if the time has come, or a [`Waker`] ended it.
    ///
    /// # Errors
    ///
    /// [`WindowError::Lost`].
    pub fn wait(&mut self, until: Option<Instant>) -> Result<Vec<Event>, WindowError> {
        let lost = |e: &dyn std::fmt::Display| WindowError::Lost(e.to_string());
        loop {
            let dispatched = self.queue.dispatch_pending(&mut self.state);
            dispatched.map_err(|e| lost(&e))?;
            let mut wanted = PollFlags::IN;
            match self.connection.flush() {
                Ok(()) => {}
                // The desktop is slow to read. We go on when it can take more.
                Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    wanted |= PollFlags::OUT;
                }
                Err(e) => return Err(lost(&e)),
            }
            self.state.repeat();
            if !self.state.events.is_empty() {
                return Ok(std::mem::take(&mut self.state.events));
            }
            let Some(reading) = self.queue.prepare_read() else {
                continue;
            };
            let first = until.into_iter().chain(self.state.keys.next()).min();
            let left = first.map(|first| first.saturating_duration_since(Instant::now()));
            let socket = reading.connection_fd();
            let mut waiting = [
                PollFd::new(&socket, wanted),
                PollFd::from_borrowed_fd(self.woken.as_fd(), PollFlags::IN),
            ];
            let ready = poll(&mut waiting, left.map(time).as_ref());
            let [has_answer, is_woken] = waiting.map(|fd| !fd.revents().is_empty());
            match ready {
                Ok(0) if until.is_some_and(|until| until <= Instant::now()) => {
                    return Ok(Vec::new());
                }
                // It is time for a key to repeat.
                Ok(0) => continue,
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(WindowError::System(e.into())),
            }
            if has_answer {
                match reading.read() {
                    Ok(_) => {}
                    Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(lost(&e)),
                }
            }
            if is_woken {
                let _ = rustix::io::read(&*self.woken, &mut [0_u8; 8]);
                let dispatched = self.queue.dispatch_pending(&mut self.state);
                dispatched.map_err(|e| lost(&e))?;
                return Ok(std::mem::take(&mut self.state.events));
            }
        }
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        for (_, window) in std::mem::take(&mut self.state.windows) {
            window.end();
        }
        let _ = self.connection.flush();
    }
}

fn time(left: Duration) -> Timespec {
    Timespec {
        tv_sec: i64::try_from(left.as_secs()).unwrap_or(i64::MAX),
        tv_nsec: left.subsec_nanos().into(),
    }
}

fn signed(number: u32) -> i32 {
    i32::try_from(number).unwrap_or(i32::MAX)
}

/// A message of Wayland holds 4 KiB, and a longer title would end the connection.
fn short(title: &str) -> String {
    title.chars().filter(|c| *c != '\0').take(256).collect()
}

fn needed<I>(
    globals: &GlobalList,
    handle: &QueueHandle<State>,
    versions: std::ops::RangeInclusive<u32>,
    name: &'static str,
) -> Result<I, WindowError>
where
    I: Proxy + 'static,
    State: Dispatch<I, ()>,
{
    let bound = globals.bind(handle, versions, ());
    bound.map_err(|_: BindError| WindowError::Missing(name))
}

impl Buffer {
    fn new(
        shm: &wl_shm::WlShm,
        handle: &QueueHandle<State>,
        window: WindowId,
        size: Size,
    ) -> Result<Self, WindowError> {
        let refused = |e: rustix::io::Errno| WindowError::System(e.into());
        let length = i32::try_from(size.bytes())
            .map_err(|_| WindowError::System(std::io::ErrorKind::OutOfMemory.into()))?;
        let file = memfd_create("otf-browser-window", MemfdFlags::CLOEXEC).map_err(refused)?;
        ftruncate(&file, u64::try_from(length).unwrap_or(0)).map_err(refused)?;
        let pool = shm.create_pool(file.as_fd(), length, handle, ());
        let [width, height] = [size.width, size.height].map(signed);
        let buffer = pool.create_buffer(
            0,
            width,
            height,
            width.saturating_mul(4),
            wl_shm::Format::Argb8888,
            handle,
            window,
        );
        pool.destroy();
        Ok(Self {
            file: file.into(),
            buffer,
            size,
            is_used: false,
            stale: Stale::new(size),
        })
    }
}

impl State {
    fn tell(&mut self, window: WindowId, kind: EventKind) {
        if self.windows.contains_key(&window) {
            self.events.push(Event { window, kind });
        }
    }

    /// Tells of the key that is held down, if it is time.
    fn repeat(&mut self) {
        if let Some(window) = self.focus
            && let Some(key) = self.keys.repeat(Instant::now())
        {
            self.tell(window, EventKind::Key(key));
        }
    }

    /// Tells the size and scale of a window if they are new.
    fn tell_size(&mut self, id: WindowId) {
        let Some(window) = self.windows.get_mut(&id) else {
            return;
        };
        let now = (window.size, window.scale);
        if window.told == Some(now) {
            return;
        }
        window.told = Some(now);
        let kind = EventKind::Resized {
            size: window.size,
            pixels: window.pixels(),
            scale: window.scale,
        };
        // Only the last size matters.
        let is_old = |e: &Event| e.window == id && matches!(e.kind, EventKind::Resized { .. });
        self.events.retain(|event| !is_old(event));
        self.tell(id, kind);
    }

    fn rescale(&mut self, id: WindowId, scale: u32) {
        if let Some(window) = self.windows.get_mut(&id) {
            window.scale = scale.clamp(PLAIN / 4, PLAIN.saturating_mul(8));
            // Before the first size, that will tell the scale too.
            if window.told.is_some() {
                self.tell_size(id);
            }
        }
    }

    fn show_cursor(&self, id: WindowId) {
        let Some(pointer) = &self.pointer else {
            return;
        };
        if pointer.over == Some(id)
            && let Some(window) = self.windows.get(&id)
            && let Some(cursors) = &pointer.cursors
        {
            let shape = match window.cursor {
                Cursor::Arrow => Shape::Default,
                Cursor::Link => Shape::Pointer,
                Cursor::Text => Shape::Text,
                Cursor::Progress => Shape::Progress,
                Cursor::Forbidden => Shape::NotAllowed,
            };
            cursors.set_shape(pointer.serial, shape);
        }
    }

    fn window_of(&self, surface: &wl_surface::WlSurface) -> Option<WindowId> {
        surface.data::<WindowId>().copied()
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        shell: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let xdg_wm_base::Event::Ping { serial } = event;
        shell.pong(serial);
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, WindowId> for State {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        id: &WindowId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } => {
                if let Some(window) = state.windows.get_mut(id) {
                    // Nothing means that we may choose, and we keep what there is.
                    let side = |asked: i32, now: u32| match u32::try_from(asked) {
                        Ok(asked) if asked > 0 => asked.min(MAX_SIDE),
                        _ => now,
                    };
                    window.asked = Some(Size {
                        width: side(width, window.size.width),
                        height: side(height, window.size.height),
                    });
                }
            }
            xdg_toplevel::Event::Close => state.tell(*id, EventKind::CloseAsked),
            _ => {}
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, WindowId> for State {
    fn event(
        state: &mut Self,
        shell: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        id: &WindowId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let xdg_surface::Event::Configure { serial } = event;
        shell.ack_configure(serial);
        if let Some(window) = state.windows.get_mut(id) {
            window.size = window.asked.take().unwrap_or(window.size);
        }
        state.tell_size(*id);
    }
}

impl Dispatch<wl_surface::WlSurface, WindowId> for State {
    fn event(
        state: &mut Self,
        _: &wl_surface::WlSurface,
        event: wl_surface::Event,
        id: &WindowId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_surface::Event::PreferredBufferScale { factor } = event
            && state.windows.get(id).is_some_and(|w| w.fraction.is_none())
        {
            let factor = u32::try_from(factor).unwrap_or(1).max(1);
            state.rescale(*id, factor.saturating_mul(PLAIN));
        }
    }
}

impl Dispatch<WpFractionalScaleV1, WindowId> for State {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        id: &WindowId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let wp_fractional_scale_v1::Event::PreferredScale { scale } = event;
        state.rescale(*id, scale);
    }
}

impl Dispatch<wl_callback::WlCallback, WindowId> for State {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        id: &WindowId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            state.tell(*id, EventKind::Shown);
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, WindowId> for State {
    fn event(
        state: &mut Self,
        buffer: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        id: &WindowId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event
            && let Some(window) = state.windows.get_mut(id)
            && let Some(found) = window.buffers.iter_mut().find(|b| b.buffer == *buffer)
        {
            found.is_used = false;
            window.drop_old_buffers();
            if std::mem::take(&mut window.is_refused) {
                state.tell(*id, EventKind::Shown);
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        (): &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(has),
        } = event
        else {
            return;
        };
        if !has.contains(wl_seat::Capability::Pointer) {
            if let Some(old) = state.pointer.take() {
                old.cursors.inspect(WpCursorShapeDeviceV1::destroy);
                old.pointer.release();
            }
        } else if state.pointer.is_none() {
            let pointer = seat.get_pointer(handle, ());
            let cursors = state.offers.cursors.as_ref();
            state.pointer = Some(Pointer {
                cursors: cursors.map(|cursors| cursors.get_pointer(&pointer, handle, ())),
                pointer,
                over: None,
                serial: 0,
                scrolled: (0.0, 0.0),
            });
        }
        if !has.contains(wl_seat::Capability::Keyboard) {
            state
                .keyboard
                .take()
                .inspect(wl_keyboard::WlKeyboard::release);
        } else if state.keyboard.is_none() {
            state.keyboard = Some(seat.get_keyboard(handle, ()));
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_pointer::{Axis, ButtonState, Event as E};
        let entered = match &event {
            E::Enter { surface, .. } => state.window_of(surface),
            _ => None,
        };
        let Some(pointer) = &mut state.pointer else {
            return;
        };
        match event {
            E::Enter {
                serial,
                surface_x: x,
                surface_y: y,
                ..
            } => {
                pointer.over = entered;
                pointer.serial = serial;
                if let Some(window) = entered {
                    state.show_cursor(window);
                    state.tell(window, EventKind::PointerMoved { x, y });
                }
            }
            E::Leave { .. } => {
                if let Some(window) = pointer.over.take() {
                    state.tell(window, EventKind::PointerLeft);
                }
            }
            E::Motion {
                surface_x: x,
                surface_y: y,
                ..
            } => {
                if let Some(window) = pointer.over {
                    state.tell(window, EventKind::PointerMoved { x, y });
                }
            }
            E::Button {
                button,
                state: WEnum::Value(now),
                ..
            } => {
                // The numbers of `linux/input-event-codes.h`.
                let button = match button {
                    0x110 => Button::Main,
                    0x111 => Button::Menu,
                    0x112 => Button::Middle,
                    0x113 | 0x116 => Button::Back,
                    0x114 | 0x115 => Button::Forward,
                    _ => return,
                };
                let is_down = now == ButtonState::Pressed;
                if let Some(window) = pointer.over {
                    state.tell(window, EventKind::Button { button, is_down });
                }
            }
            E::Axis { axis, value, .. } => match axis {
                WEnum::Value(Axis::VerticalScroll) => pointer.scrolled.1 += value,
                WEnum::Value(Axis::HorizontalScroll) => pointer.scrolled.0 += value,
                _ => {}
            },
            // Both directions are one event.
            E::Frame => {
                let (x, y) = std::mem::take(&mut pointer.scrolled);
                if let Some(window) = pointer.over
                    && (x, y) != (0.0, 0.0)
                {
                    state.tell(window, EventKind::Scrolled { x, y });
                }
            }
            _ => {}
        }
    }
}

/// The text of a keymap, from the file that the desktop shares.
fn keymap(file: OwnedFd, size: u32) -> Result<Vec<u8>, KeyError> {
    let size = usize::try_from(size).unwrap_or(usize::MAX);
    if size > keyboard::MAX_BYTES {
        return Err(KeyError::Keymap(KeymapError::TooLarge));
    }
    let mut text = vec![0; size];
    // Reading at a place leaves the file as it is for the other programs that have it.
    let read = File::from(file).read_exact_at(&mut text, 0);
    read.map(|()| text).map_err(|_| KeyError::NoKeymap)
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_keyboard::{Event as E, KeyState, KeymapFormat};
        match event {
            E::Enter { surface, .. } => {
                state.focus = state.window_of(&surface);
                if let Some(window) = state.focus {
                    state.tell(window, EventKind::Focused(true));
                }
            }
            E::Keymap { format, fd, size } => {
                let text = match format {
                    WEnum::Value(KeymapFormat::XkbV1) => keymap(fd, size),
                    _ => Err(KeyError::NoKeymap),
                };
                let text = text.as_deref().map_err(Clone::clone);
                state.keys.set_keymap(text);
            }
            E::RepeatInfo { rate, delay } => state.keys.set_pace(rate, delay),
            E::Leave { .. } => {
                state.keys.leave();
                if let Some(window) = state.focus.take() {
                    state.tell(window, EventKind::Focused(false));
                }
            }
            E::Key {
                key: code,
                state: WEnum::Value(now),
                ..
            } => {
                let Some(window) = state.focus else {
                    return;
                };
                let key = if now == KeyState::Pressed {
                    state.keys.press(code, Instant::now())
                } else {
                    state.keys.release(code)
                };
                state.tell(window, EventKind::Key(key));
            }
            E::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                state.keys.set_state(keyboard::State {
                    depressed: mods_depressed,
                    latched: mods_latched,
                    locked: mods_locked,
                    group,
                });
                // These four have fixed places in every layout.
                let down = mods_depressed | mods_latched;
                let modifiers = Modifiers {
                    shift: down & 1 != 0,
                    control: down & 4 != 0,
                    alt: down & 8 != 0,
                    logo: down & 64 != 0,
                };
                if let Some(window) = state.focus {
                    state.tell(window, EventKind::Modifiers(modifiers));
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

// These say nothing that we need.
delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore WpViewporter);
delegate_noop!(State: ignore WpViewport);
delegate_noop!(State: ignore WpFractionalScaleManagerV1);
delegate_noop!(State: ignore ZxdgDecorationManagerV1);
delegate_noop!(State: ignore ZxdgToplevelDecorationV1);
delegate_noop!(State: ignore WpCursorShapeManagerV1);
delegate_noop!(State: ignore WpCursorShapeDeviceV1);

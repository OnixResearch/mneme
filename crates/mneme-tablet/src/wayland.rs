//! The reader: a second event queue on the window's own Wayland connection.
//!
//! The compositor sends a surface's tablet events only to the client that owns
//! the surface, so the reader must speak on winit's connection. libwayland
//! lets several threads each read the socket for their own queue: whichever
//! thread reads distributes events to every queue, and each queue's owner
//! dispatches its own.

type ManagerProxy =
    wayland_protocols::wp::tablet::zv2::client::zwp_tablet_manager_v2::ZwpTabletManagerV2;
type SeatProxy = wayland_protocols::wp::tablet::zv2::client::zwp_tablet_seat_v2::ZwpTabletSeatV2;
type SeatEvent = wayland_protocols::wp::tablet::zv2::client::zwp_tablet_seat_v2::Event;
type DeviceProxy = wayland_protocols::wp::tablet::zv2::client::zwp_tablet_v2::ZwpTabletV2;
type ToolProxy = wayland_protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::ZwpTabletToolV2;
type ToolEvent = wayland_protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::Event;
type ToolType = wayland_protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::Type;
type PadProxy = wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_v2::ZwpTabletPadV2;
type PadEvent = wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_v2::Event;
type GroupProxy =
    wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_group_v2::ZwpTabletPadGroupV2;
type GroupEvent = wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_group_v2::Event;
type RingProxy =
    wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_ring_v2::ZwpTabletPadRingV2;
type StripProxy =
    wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_strip_v2::ZwpTabletPadStripV2;

/// The tablet protocol version the reader asks for. Version 2 adds pad dials,
/// which the reader has no use for.
const TABLET_VERSION: u32 = 1;

/// The seat version the reader asks for: it only names the seat to the tablet
/// manager.
const SEAT_VERSION: u32 = 1;

/// The most tools one seat may announce; a further tool is not tracked.
const MAX_TOOLS: usize = 64;

/// How long the reader waits on the socket before it checks whether to stop.
const STOP_CHECK: rustix::event::Timespec = rustix::event::Timespec {
    tv_sec: 0,
    tv_nsec: 100_000_000,
};

/// What the reader thread dispatches into.
pub(crate) struct Reader {
    /// The window surface's proxy address: compared, never dereferenced.
    window: usize,
    manager: ManagerProxy,
    tablets: SeatProxy,
    tools: Vec<(ToolProxy, crate::tracker::Tool)>,
    next_tool: u64,
    deliver: Box<dyn FnMut(crate::Report) -> bool + Send>,
    is_closed: bool,
}

/// Bind the tablet protocol on the window's connection and start the reader.
pub(crate) fn listen(
    display: std::ptr::NonNull<std::ffi::c_void>,
    window: std::ptr::NonNull<std::ffi::c_void>,
    deliver: Box<dyn FnMut(crate::Report) -> bool + Send>,
) -> Result<Option<crate::Listener>, String> {
    let connection = adopt(display);
    let (globals, queue) = wayland_client::globals::registry_queue_init::<Reader>(&connection)
        .map_err(|error| format!("the window's Wayland globals are unavailable: {error}"))?;
    let handle = queue.handle();
    let Ok(manager) =
        globals.bind::<ManagerProxy, _, _>(&handle, TABLET_VERSION..=TABLET_VERSION, ())
    else {
        return Ok(None);
    };
    let seat = globals
        .bind::<wayland_client::protocol::wl_seat::WlSeat, _, _>(
            &handle,
            SEAT_VERSION..=SEAT_VERSION,
            (),
        )
        .map_err(|error| format!("the window's Wayland seat is unavailable: {error}"))?;
    let tablets = manager.get_tablet_seat(&seat, &handle, ());
    queue
        .flush()
        .map_err(|error| format!("the tablet request was not sent: {error}"))?;
    let reader = Reader {
        window: window.as_ptr().addr(),
        manager,
        tablets,
        tools: Vec::new(),
        next_tool: 0,
        deliver,
        is_closed: false,
    };
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = std::sync::Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("mneme-tablet".to_owned())
        .spawn(move || read(queue, reader, &flag))
        .map_err(|error| format!("the stylus reader did not start: {error}"))?;
    Ok(Some(crate::Listener {
        stop,
        reader: Some(thread),
    }))
}

/// Adopt the window's `wl_display`, so the reader can keep its own event queue
/// on the connection the window's tablet events arrive on.
#[allow(unsafe_code)] // the application's one FFI adoption; the SAFETY note below is its argument
fn adopt(display: std::ptr::NonNull<std::ffi::c_void>) -> wayland_client::Connection {
    // SAFETY: `display` is the `wl_display` of the live window iced handed to
    // `window::run`, and winit keeps it connected until its event loop drops.
    // A backend made from a foreign display never disconnects it. This one is
    // owned by the reader thread, which `Listener::drop` stops and joins, and
    // `listen`'s contract requires the `Listener` to drop before the window's
    // connection closes, so this backend and every proxy it made are gone
    // before winit disconnects the display.
    let backend =
        unsafe { wayland_client::backend::Backend::from_foreign_display(display.as_ptr().cast()) };
    wayland_client::Connection::from_backend(backend)
}

/// Dispatch the reader's queue until asked to stop, until the receiver goes
/// away, or until the connection fails. Waits on the socket are bounded so a
/// stop request is seen promptly.
fn read(
    mut queue: wayland_client::EventQueue<Reader>,
    mut reader: Reader,
    stop: &std::sync::atomic::AtomicBool,
) {
    while !stop.load(std::sync::atomic::Ordering::Acquire) && !reader.is_closed {
        if queue.dispatch_pending(&mut reader).is_err() || queue.flush().is_err_and(is_fatal) {
            break;
        }
        // `None` means events are already queued: dispatch them first.
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        match wait(&guard) {
            Some(true) => {
                if guard.read().is_err_and(is_fatal) {
                    break;
                }
            }
            // Dropping the guard cancels this read so another thread may read.
            Some(false) => {}
            None => break,
        }
    }
    reader.release();
}

/// Whether the socket became readable before the stop check; `None` when it
/// cannot be waited on at all.
fn wait(guard: &wayland_client::backend::ReadEventsGuard) -> Option<bool> {
    let socket = guard.connection_fd();
    let mut sockets = [rustix::event::PollFd::new(
        &socket,
        rustix::event::PollFlags::IN,
    )];
    match rustix::event::poll(&mut sockets, Some(&STOP_CHECK)) {
        Ok(ready) => Some(ready > 0),
        Err(rustix::io::Errno::INTR) => Some(false),
        Err(_) => None,
    }
}

/// A full send buffer, or events another thread already read, is not a failure.
fn is_fatal(error: wayland_client::backend::WaylandError) -> bool {
    !matches!(
        &error,
        wayland_client::backend::WaylandError::Io(io) if io.kind() == std::io::ErrorKind::WouldBlock
    )
}

/// The pen end a tool type is, if it is one.
fn kind_of(tool_type: wayland_client::WEnum<ToolType>) -> Option<crate::Kind> {
    match tool_type {
        wayland_client::WEnum::Value(
            ToolType::Pen | ToolType::Pencil | ToolType::Brush | ToolType::Airbrush,
        ) => Some(crate::Kind::Pen),
        wayland_client::WEnum::Value(ToolType::Eraser) => Some(crate::Kind::Eraser),
        // Finger, mouse and lens tools, and types this version does not name.
        _ => None,
    }
}

impl Reader {
    /// The part of a tool event a contact needs, or `None` for one it does not
    /// use (serials, capabilities, distance, rotation, sliders, wheels and
    /// buttons).
    fn signal(&self, event: ToolEvent) -> Option<crate::tracker::Signal> {
        let signal = match event {
            ToolEvent::Type { tool_type } => crate::tracker::Signal::Kind(kind_of(tool_type)),
            ToolEvent::ProximityIn { surface, .. } => crate::tracker::Signal::Enter {
                is_window: wayland_client::Proxy::id(&surface).as_ptr().addr() == self.window,
            },
            ToolEvent::ProximityOut => crate::tracker::Signal::Leave,
            ToolEvent::Down { .. } => crate::tracker::Signal::Down,
            ToolEvent::Up => crate::tracker::Signal::Up,
            ToolEvent::Motion { x, y } => crate::tracker::Signal::Motion { x, y },
            ToolEvent::Pressure { pressure } => crate::tracker::Signal::Pressure(pressure),
            ToolEvent::Tilt { tilt_x, tilt_y } => crate::tracker::Signal::Tilt {
                x: tilt_x,
                y: tilt_y,
            },
            ToolEvent::Frame { time } => crate::tracker::Signal::Frame(time),
            ToolEvent::Removed => crate::tracker::Signal::Removed,
            _ => return None,
        };
        Some(signal)
    }

    /// Feed a signal to the tool it concerns. A receiver that is gone closes
    /// the reader.
    fn apply(&mut self, proxy: &ToolProxy, signal: crate::tracker::Signal) {
        let Self {
            tools,
            deliver,
            is_closed,
            ..
        } = self;
        let Some((_, tool)) = tools.iter_mut().find(|(known, _)| known == proxy) else {
            return;
        };
        tool.apply(signal, &mut |report| {
            if !deliver(report) {
                *is_closed = true;
            }
        });
    }

    /// Destroy what the reader made, so the compositor stops addressing a
    /// queue that is going away. The requests share the window connection's
    /// buffer, so winit's next flush sends them; a connection that already
    /// failed has nowhere to send them.
    fn release(&mut self) {
        for (tool, _) in self.tools.drain(..) {
            tool.destroy();
        }
        self.tablets.destroy();
        self.manager.destroy();
    }
}

impl
    wayland_client::Dispatch<
        wayland_client::protocol::wl_registry::WlRegistry,
        wayland_client::globals::GlobalListContents,
    > for Reader
{
    fn event(
        _reader: &mut Self,
        _registry: &wayland_client::protocol::wl_registry::WlRegistry,
        _event: wayland_client::protocol::wl_registry::Event,
        _globals: &wayland_client::globals::GlobalListContents,
        _connection: &wayland_client::Connection,
        _handle: &wayland_client::QueueHandle<Self>,
    ) {
        // Globals that appear later are not needed: the tablet seat itself
        // announces tablets and tools as they come and go.
    }
}

impl wayland_client::Dispatch<SeatProxy, ()> for Reader {
    fn event(
        reader: &mut Self,
        _seat: &SeatProxy,
        event: SeatEvent,
        _data: &(),
        _connection: &wayland_client::Connection,
        _handle: &wayland_client::QueueHandle<Self>,
    ) {
        if let SeatEvent::ToolAdded { id } = event
            && reader.tools.len() < MAX_TOOLS
        {
            reader.next_tool = reader.next_tool.saturating_add(1);
            reader
                .tools
                .push((id, crate::tracker::Tool::new(reader.next_tool)));
        }
    }

    wayland_client::event_created_child!(Reader, SeatProxy, [
        wayland_protocols::wp::tablet::zv2::client::zwp_tablet_seat_v2::EVT_TABLET_ADDED_OPCODE => (DeviceProxy, ()),
        wayland_protocols::wp::tablet::zv2::client::zwp_tablet_seat_v2::EVT_TOOL_ADDED_OPCODE => (ToolProxy, ()),
        wayland_protocols::wp::tablet::zv2::client::zwp_tablet_seat_v2::EVT_PAD_ADDED_OPCODE => (PadProxy, ()),
    ]);
}

impl wayland_client::Dispatch<ToolProxy, ()> for Reader {
    fn event(
        reader: &mut Self,
        tool: &ToolProxy,
        event: ToolEvent,
        _data: &(),
        _connection: &wayland_client::Connection,
        _handle: &wayland_client::QueueHandle<Self>,
    ) {
        let is_removed = matches!(event, ToolEvent::Removed);
        if let Some(signal) = reader.signal(event) {
            reader.apply(tool, signal);
        }
        if is_removed {
            reader.tools.retain(|(known, _)| known != tool);
            tool.destroy();
        }
    }
}

/// Pads are announced whether or not the reader wants them; their groups,
/// rings and strips must still be accepted as they are created.
impl wayland_client::Dispatch<PadProxy, ()> for Reader {
    fn event(
        _reader: &mut Self,
        _pad: &PadProxy,
        _event: PadEvent,
        _data: &(),
        _connection: &wayland_client::Connection,
        _handle: &wayland_client::QueueHandle<Self>,
    ) {
    }

    wayland_client::event_created_child!(Reader, PadProxy, [
        wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_v2::EVT_GROUP_OPCODE => (GroupProxy, ()),
    ]);
}

impl wayland_client::Dispatch<GroupProxy, ()> for Reader {
    fn event(
        _reader: &mut Self,
        _group: &GroupProxy,
        _event: GroupEvent,
        _data: &(),
        _connection: &wayland_client::Connection,
        _handle: &wayland_client::QueueHandle<Self>,
    ) {
    }

    wayland_client::event_created_child!(Reader, GroupProxy, [
        wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_group_v2::EVT_RING_OPCODE => (RingProxy, ()),
        wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_group_v2::EVT_STRIP_OPCODE => (StripProxy, ()),
    ]);
}

wayland_client::delegate_noop!(Reader: ignore ManagerProxy);
wayland_client::delegate_noop!(Reader: ignore DeviceProxy);
wayland_client::delegate_noop!(Reader: ignore RingProxy);
wayland_client::delegate_noop!(Reader: ignore StripProxy);
wayland_client::delegate_noop!(Reader: ignore wayland_client::protocol::wl_seat::WlSeat);

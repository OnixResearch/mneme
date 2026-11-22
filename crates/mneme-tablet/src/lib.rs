//! Stylus input on Wayland.
//!
//! iced's windowing layer (winit 0.30) never binds the compositor's tablet
//! protocol, and a compositor that does not turn tablet tools into pointer
//! input (niri does not) then delivers no pen input to the window at all.
//! [`listen`] binds `zwp_tablet_manager_v2` on a second event queue of the
//! window's own Wayland connection and reports each pen contact made over the
//! window, in the window surface's logical coordinates, with the pressure and
//! tilt the tool itself reported.
//!
//! This crate holds the application's one `unsafe` call: adopting the window's
//! `wl_display`. The lifetime argument for it sits beside it, in
//! `wayland::adopt`.

mod tracker;
#[cfg(target_os = "linux")]
mod wayland;

/// Which end of a tool touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A pen, pencil, brush or airbrush tip.
    Pen,
    /// The eraser end of a stylus.
    Eraser,
}

/// Where a contact is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
    /// The tool disappeared mid-contact: what it drew is not a finished stroke.
    Cancel,
}

/// One contact sample, in the window surface's logical coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    /// Which announced tool this is; stable while the compositor knows it.
    pub tool: u64,
    pub kind: Kind,
    pub phase: Phase,
    pub x: f64,
    pub y: f64,
    /// Milliseconds since this contact went down, by compositor timestamps.
    pub elapsed_ms: u64,
    /// Tip pressure in 0..=1, once the tool reported pressure in this proximity.
    pub pressure: Option<f64>,
    /// Tilt in degrees towards positive x, once the tool reported tilt.
    pub tilt_x: Option<f64>,
    /// Tilt in degrees towards positive y, once the tool reported tilt.
    pub tilt_y: Option<f64>,
}

/// Reads the stylus until dropped.
///
/// Dropping it stops the reader thread and waits for it. That thread owns
/// every protocol object the reader made, so none of them outlives this value.
#[derive(Debug)]
pub struct Listener {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    reader: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        if let Some(reader) = self.reader.take() {
            match reader.join() {
                Ok(()) => {}
                // A reader that panicked dropped its queue while unwinding,
                // so nothing is left to release either way.
                Err(_unwound) => {}
            }
        }
    }
}

/// Start reading the stylus over `window`'s own Wayland connection.
///
/// `deliver` receives each contact report on the reader thread and answers
/// whether to keep reading. `Ok(None)` means there is no pen input to read:
/// the window is not a Wayland window, or the compositor has no tablet
/// protocol.
///
/// The [`Listener`] must be dropped before the window's Wayland connection
/// closes. Under iced, call this from `iced::window::run` and keep the
/// listener in program state or in a stream the runtime runs: iced drops both
/// before winit closes the connection. A message that is still queued then is
/// dropped later, so a listener must not travel inside one.
#[cfg(target_os = "linux")]
pub fn listen<W>(
    window: &W,
    deliver: impl FnMut(Report) -> bool + Send + 'static,
) -> Result<Option<Listener>, String>
where
    W: raw_window_handle::HasDisplayHandle + raw_window_handle::HasWindowHandle + ?Sized,
{
    let Ok(display) = raw_window_handle::HasDisplayHandle::display_handle(window) else {
        return Ok(None);
    };
    let raw_window_handle::RawDisplayHandle::Wayland(display) = display.as_raw() else {
        return Ok(None);
    };
    let Ok(surface) = raw_window_handle::HasWindowHandle::window_handle(window) else {
        return Ok(None);
    };
    let raw_window_handle::RawWindowHandle::Wayland(surface) = surface.as_raw() else {
        return Ok(None);
    };
    wayland::listen(display.display, surface.surface, Box::new(deliver))
}

/// Other platforms deliver pen input through the windowing layer itself.
#[cfg(not(target_os = "linux"))]
pub fn listen<W>(
    _window: &W,
    _deliver: impl FnMut(Report) -> bool + Send + 'static,
) -> Result<Option<Listener>, String>
where
    W: raw_window_handle::HasDisplayHandle + raw_window_handle::HasWindowHandle + ?Sized,
{
    Ok(None)
}

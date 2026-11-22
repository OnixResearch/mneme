//! One tablet tool's protocol events, reduced to contact reports.
//!
//! The protocol groups a tool's changes into frames. A frame that carries a
//! press reports the contact going down, later frames with motion or axis
//! changes report moves, and a frame that carries a lift reports it going up.
//! Leaving the window mid-contact finishes the contact where it last was; a
//! tool that disappears mid-contact cancels it.

/// The largest pressure value the tablet protocol carries.
const PRESSURE_RANGE: f64 = 65_535.0;

/// One protocol event for one tool, reduced to what a contact needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Signal {
    /// The tool's type: `None` for a tool that is not a pen end (a finger,
    /// mouse or lens tool), whose contacts are not reported.
    Kind(Option<crate::Kind>),
    /// The tool came into proximity of a surface: the window's, or another one.
    Enter {
        is_window: bool,
    },
    Leave,
    Down,
    Up,
    Motion {
        x: f64,
        y: f64,
    },
    /// The raw protocol pressure, 0..=65535.
    Pressure(u32),
    Tilt {
        x: f64,
        y: f64,
    },
    /// The end of one group of events, with its compositor timestamp.
    Frame(u32),
    Removed,
}

/// What one tool has reported, and what the current frame changed.
#[derive(Debug)]
pub(crate) struct Tool {
    id: u64,
    kind: Option<crate::Kind>,
    is_over_window: bool,
    is_down: bool,
    should_press: bool,
    should_lift: bool,
    has_moved: bool,
    position: (f64, f64),
    pressure: Option<f64>,
    tilt: Option<(f64, f64)>,
    down_at: u32,
    now: u32,
}

impl Tool {
    pub(crate) fn new(id: u64) -> Self {
        Self {
            id,
            kind: None,
            is_over_window: false,
            is_down: false,
            should_press: false,
            should_lift: false,
            has_moved: false,
            position: (0.0, 0.0),
            pressure: None,
            tilt: None,
            down_at: 0,
            now: 0,
        }
    }

    /// Apply one signal. Reports go to `emit` as frames complete them, or at
    /// once when the tool leaves or disappears mid-contact.
    pub(crate) fn apply(&mut self, signal: Signal, emit: &mut dyn FnMut(crate::Report)) {
        match signal {
            Signal::Kind(kind) => self.kind = kind,
            Signal::Enter { is_window } => {
                // Axis values from an earlier proximity are stale: a contact
                // carries only what the tool reports from here on.
                self.is_over_window = is_window;
                self.pressure = None;
                self.tilt = None;
            }
            Signal::Leave => {
                self.end(crate::Phase::Up, emit);
                self.is_over_window = false;
            }
            Signal::Down => self.should_press = true,
            Signal::Up => self.should_lift = true,
            Signal::Motion { x, y } => {
                self.position = (x, y);
                self.has_moved = true;
            }
            Signal::Pressure(raw) => {
                self.pressure = Some(f64::from(raw) / PRESSURE_RANGE);
                self.has_moved = true;
            }
            Signal::Tilt { x, y } => {
                self.tilt = Some((x, y));
                self.has_moved = true;
            }
            Signal::Frame(time) => self.frame(time, emit),
            Signal::Removed => {
                self.end(crate::Phase::Cancel, emit);
                self.is_over_window = false;
            }
        }
    }

    /// Turn what one frame grouped into reports. A press and a lift in the
    /// same frame are a tap: it goes down, then up.
    fn frame(&mut self, time: u32, emit: &mut dyn FnMut(crate::Report)) {
        self.now = time;
        let should_press = std::mem::take(&mut self.should_press);
        let should_lift = std::mem::take(&mut self.should_lift);
        let has_moved = std::mem::take(&mut self.has_moved);
        if !self.is_over_window {
            return;
        }
        if should_press && !self.is_down {
            self.is_down = true;
            self.down_at = time;
            self.report(crate::Phase::Down, emit);
        } else if has_moved && self.is_down {
            self.report(crate::Phase::Move, emit);
        }
        if should_lift {
            self.end(crate::Phase::Up, emit);
        }
    }

    /// End a contact in progress, reporting how it ended.
    fn end(&mut self, phase: crate::Phase, emit: &mut dyn FnMut(crate::Report)) {
        if self.is_down {
            self.report(phase, emit);
            self.is_down = false;
        }
    }

    fn report(&self, phase: crate::Phase, emit: &mut dyn FnMut(crate::Report)) {
        let Some(kind) = self.kind else {
            return;
        };
        emit(crate::Report {
            tool: self.id,
            kind,
            phase,
            x: self.position.0,
            y: self.position.1,
            // Compositor timestamps are 32-bit milliseconds that wrap; the
            // difference stays right across one wrap.
            elapsed_ms: u64::from(self.now.wrapping_sub(self.down_at)),
            pressure: self.pressure,
            tilt_x: self.tilt.map(|(x, _)| x),
            tilt_y: self.tilt.map(|(_, y)| y),
        });
    }
}

#[cfg(test)]
mod tests;

//! Platform-independent Android touch routing, gesture conversion, native ink
//! bridge coordinate/fencing model, pixmap row padding, and vault settings I/O.
//!
//! Used directly by the `target_os = "android"` runner and exercised by host
//! tests so touch-before-gesture ordering, bridge geometry, session fencing,
//! and suspend/resume invariants stay verified without requiring Android OS.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use iced_winit::core::{Event, Point, Rectangle, mouse, touch};

/// Logical pixels a finger moves before a touch is a drag rather than a tap.
pub const DRAG_THRESHOLD: f32 = 10.0;

/// Maximum queued native stylus packets before explicit overflow cancellation
/// (mirrors `InkInput.QUEUE_BOUND`).
pub const INK_QUEUE_BOUND: usize = 4096;

/// Maximum native stylus packets drained per JNI poll call
/// (mirrors `InkInput.poll()` and `mobile::State::ink_packets`).
pub const INK_POLL_BATCH_LIMIT: usize = 128;

/// One touch turned into pointer events: a tap presses and releases where it
/// started, and a drag cancels that press and scrolls what is under the
/// finger by the distance it moves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gesture {
    start: Option<Point>,
    last: Point,
    is_dragging: bool,
}

impl Gesture {
    /// Convert a single touch event into mouse/scroll events when ink routing
    /// did not claim it.
    pub fn events(&mut self, event: touch::Event, cursor: &mut mouse::Cursor) -> Vec<Event> {
        match event {
            touch::Event::FingerPressed { position, .. } => {
                *self = Self {
                    start: Some(position),
                    last: position,
                    is_dragging: false,
                };
                *cursor = mouse::Cursor::Available(position);
                vec![
                    Event::Mouse(mouse::Event::CursorMoved { position }),
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                ]
            }
            touch::Event::FingerMoved { position, .. } => self.moved(position, cursor),
            touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. } => {
                let was_dragging = self.is_dragging;
                *self = Self::default();
                if was_dragging {
                    Vec::new()
                } else {
                    vec![Event::Mouse(mouse::Event::ButtonReleased(
                        mouse::Button::Left,
                    ))]
                }
            }
        }
    }

    /// True while a finger drag has crossed `DRAG_THRESHOLD` into scroll mode.
    pub fn is_dragging(&self) -> bool {
        self.is_dragging
    }

    fn moved(&mut self, position: Point, cursor: &mut mouse::Cursor) -> Vec<Event> {
        let Some(start) = self.start else {
            return Vec::new();
        };
        if !self.is_dragging {
            if start.distance(position) < DRAG_THRESHOLD {
                return Vec::new();
            }
            // Release the press away from every widget, so nothing clicks.
            self.is_dragging = true;
            self.last = position;
            *cursor = mouse::Cursor::Unavailable;
            return vec![Event::Mouse(mouse::Event::ButtonReleased(
                mouse::Button::Left,
            ))];
        }
        let delta = position - self.last;
        self.last = position;
        *cursor = mouse::Cursor::Available(position);
        vec![
            Event::Mouse(mouse::Event::CursorMoved { position }),
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels {
                    x: delta.x,
                    y: delta.y,
                },
            }),
        ]
    }
}

/// Route raw `Event::Touch` to the ink surface before `Gesture` can turn it
/// into scrolling. When `claim_for_ink` returns `true`, `gesture` is cleared,
/// `cursor` reflects the touch position (or `Unavailable` on `FingerLost`),
/// and the raw touch event is returned untouched.
pub fn route_touch_before_gesture(
    touch_event: touch::Event,
    time_ms: u64,
    gesture: &mut Gesture,
    cursor: &mut mouse::Cursor,
    claim_for_ink: impl FnOnce(&touch::Event, u64) -> bool,
) -> Vec<Event> {
    if claim_for_ink(&touch_event, time_ms) {
        *gesture = Gesture::default();
        *cursor = match &touch_event {
            touch::Event::FingerPressed { position, .. }
            | touch::Event::FingerMoved { position, .. }
            | touch::Event::FingerLifted { position, .. } => mouse::Cursor::Available(*position),
            touch::Event::FingerLost { .. } => mouse::Cursor::Unavailable,
        };
        vec![Event::Touch(touch_event)]
    } else {
        gesture.events(touch_event, cursor)
    }
}

/// Compute unpadded and 256-byte-aligned row strides for wgpu texture uploads.
pub fn pad_row_stride(width: u32) -> Result<(usize, usize), String> {
    let unpadded = usize::try_from(width)
        .ok()
        .and_then(|width| width.checked_mul(4))
        .ok_or_else(|| "Android surface row size overflow".to_owned())?;
    let padded = unpadded
        .checked_add(255)
        .map(|bytes| bytes & !255)
        .ok_or_else(|| "Android padded row size overflow".to_owned())?;
    Ok((unpadded, padded))
}

/// Compute total wgpu upload buffer size with 256-byte row alignment.
pub fn upload_size(width: u32, height: u32) -> Result<usize, String> {
    let (_, padded) = pad_row_stride(width)?;
    padded
        .checked_mul(
            usize::try_from(height)
                .map_err(|_| "Android surface height is too large".to_owned())?,
        )
        .ok_or_else(|| "Android upload buffer size overflow".to_owned())
}

/// Read persisted `<folder>\n<scope>\n` settings from app-private storage.
pub fn read_settings(path: &Path) -> Option<(PathBuf, String)> {
    let content = std::fs::read_to_string(path).ok()?;
    let mut lines = content.lines();
    let folder = PathBuf::from(lines.next()?);
    let scope = lines.next()?.to_owned();
    if lines.next().is_some() || !folder.is_absolute() {
        return None;
    }
    Some((folder, scope))
}

/// Atomically persist `<folder>\n<scope>\n` settings via a sibling `.tmp` file.
pub fn write_settings(path: &Path, folder: &Path, scope: &str) -> Result<(), String> {
    let temporary = path.with_extension("tmp");
    let content = format!("{}\n{scope}\n", folder.display());
    std::fs::write(&temporary, content).map_err(|error| error.to_string())?;
    std::fs::rename(temporary, path).map_err(|error| error.to_string())
}

/// Android `MotionEvent` tool type subset relevant to `InkInput.java`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionTool {
    Finger,
    Stylus,
    Eraser,
    Mouse,
    Unknown,
}

impl MotionTool {
    pub fn is_pen(self) -> bool {
        matches!(self, Self::Stylus | Self::Eraser)
    }
}

/// Android `MotionEvent` action subset handled by `InkInput.route`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionAction {
    Down,
    PointerDown,
    Move,
    Up,
    PointerUp,
    Cancel,
}

/// One raw Android `MotionEvent` sample (current or historical).
#[derive(Clone, Debug, PartialEq)]
pub struct RawMotionSample {
    pub x: f32,
    pub y: f32,
    pub event_time_ms: u64,
    pub pressure: Option<f32>,
    pub tilt_rad: Option<f32>,
    pub orientation_rad: Option<f32>,
}

/// One dispatched Android `MotionEvent` entering `InkInput.route`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeMotionEvent {
    pub action: MotionAction,
    pub pointer_id: i32,
    pub tool: MotionTool,
    /// `event.getRawX()` and `event.getRawY()` (pointer 0 screen pixels).
    pub raw_x: f32,
    pub raw_y: f32,
    /// `event.getX(0)` and `event.getY(0)` (pointer 0 window pixels).
    pub pointer0_x: f32,
    pub pointer0_y: f32,
    /// Surface/DecorView screen origin from `surface.getLocationOnScreen`.
    pub surface_origin: [i32; 2],
    /// Historical samples (oldest first) for `MotionAction::Move`.
    pub history: Vec<RawMotionSample>,
    /// Current sample for `pointer_id`.
    pub current: RawMotionSample,
    /// Whether `InputDevice.getMotionRange(AXIS_PRESSURE)` is non-null.
    pub has_pressure_range: bool,
    /// Whether both `AXIS_TILT` and `AXIS_ORIENTATION` ranges are non-null.
    pub has_tilt_range: bool,
}

/// Active ink bridge configuration mirroring `InkInput.configure`.
#[derive(Clone, Debug, PartialEq)]
pub struct InkBridgeConfig {
    pub session: String,
    pub bounds: Rectangle,
    pub scale: f32,
}

/// Host-executable Rust specification of `InkInput.java` coordinate mapping,
/// session fencing, palm rejection, overflow cancellation, and bounded polling.
#[derive(Clone, Debug)]
pub struct InkBridge {
    session: String,
    bounds: Rectangle,
    scale: f32,
    owner: Option<i32>,
    packets: VecDeque<serde_json::Value>,
}

impl Default for InkBridge {
    fn default() -> Self {
        Self {
            session: String::new(),
            bounds: Rectangle::default(),
            scale: 1.0,
            owner: None,
            packets: VecDeque::new(),
        }
    }
}

impl InkBridge {
    /// Mirror `InkInput.configure(key, x, y, w, h, density)`.
    /// Any change in session, bounds, or density clears queued packets and
    /// drops active pointer ownership. Invalid/non-positive geometry disables
    /// routing cleanly (matching suspend `configure("", 0, 0, 0, 0, 1)`).
    pub fn configure(&mut self, key: &str, bounds: Rectangle, density: f32) {
        let valid = !key.is_empty()
            && bounds.x.is_finite()
            && bounds.y.is_finite()
            && bounds.width.is_finite()
            && bounds.height.is_finite()
            && density.is_finite()
            && bounds.width > 0.0
            && bounds.height > 0.0
            && density > 0.0;
        let (norm_key, norm_bounds, norm_scale) = if valid {
            (key, bounds, density)
        } else {
            ("", Rectangle::default(), 1.0)
        };
        if self.session != norm_key
            || self.scale != norm_scale
            || self.bounds.x != norm_bounds.x
            || self.bounds.y != norm_bounds.y
            || self.bounds.width != norm_bounds.width
            || self.bounds.height != norm_bounds.height
        {
            self.packets.clear();
            self.owner = None;
        }
        self.session = norm_key.to_owned();
        self.bounds = norm_bounds;
        self.scale = norm_scale;
    }

    /// Mirror `MnemeActivity.onPause()` / `Runner::suspended()`.
    pub fn suspend(&mut self) {
        self.configure("", Rectangle::default(), 1.0);
    }

    pub fn active_session(&self) -> Option<&str> {
        (!self.session.is_empty()).then_some(self.session.as_str())
    }

    pub fn active_owner(&self) -> Option<i32> {
        self.owner
    }

    pub fn queued_len(&self) -> usize {
        self.packets.len()
    }

    /// Map one raw Android window coordinate to ink-canvas logical coordinates,
    /// matching `InkInput.java`:
    /// `(x + (rawX - x0) - origin[0]) / scale - left`.
    pub fn map_canvas_point(
        &self,
        point: [f32; 2],
        raw: [f32; 2],
        pointer0: [f32; 2],
        origin: [i32; 2],
    ) -> Option<(f64, f64)> {
        if self.session.is_empty() || !self.scale.is_finite() || self.scale <= 0.0 {
            return None;
        }
        let raw_offset_x = raw[0] - pointer0[0] - origin[0] as f32;
        let raw_offset_y = raw[1] - pointer0[1] - origin[1] as f32;
        let cx = f64::from((point[0] + raw_offset_x) / self.scale - self.bounds.x);
        let cy = f64::from((point[1] + raw_offset_y) / self.scale - self.bounds.y);
        if cx.is_finite() && cy.is_finite() {
            Some((cx, cy))
        } else {
            None
        }
    }

    /// Project Android `AXIS_TILT` (angle from surface normal, `[0, pi/2]`) and
    /// `AXIS_ORIENTATION` (radians) into document `(tilt_x, tilt_y)` degrees,
    /// matching `InkInput.java`.
    pub fn project_tilt_degrees(tilt_rad: f32, orientation_rad: f32) -> Option<(f64, f64)> {
        if !tilt_rad.is_finite()
            || !orientation_rad.is_finite()
            || tilt_rad < 0.0
            || f64::from(tilt_rad) > std::f64::consts::FRAC_PI_2
        {
            return None;
        }
        let tilt = f64::from(tilt_rad);
        let orient = f64::from(orientation_rad);
        let tilt_x = (orient.sin() * tilt.sin()).atan2(tilt.cos()).to_degrees();
        let tilt_y = (-orient.cos() * tilt.sin()).atan2(tilt.cos()).to_degrees();
        Some((tilt_x, tilt_y))
    }

    /// Mirror `InkInput.route(Activity, MotionEvent)`.
    /// Returns `true` if consumed by the native stylus bridge (preventing
    /// `NativeActivity`/winit from also treating a palm or pen as scroll).
    pub fn route(&mut self, event: &NativeMotionEvent) -> bool {
        if self.session.is_empty()
            || !self.scale.is_finite()
            || self.scale <= 0.0
            || self.bounds.width <= 0.0
            || self.bounds.height <= 0.0
        {
            return false;
        }
        let Some((cx, cy)) = self.map_canvas_point(
            [event.current.x, event.current.y],
            [event.raw_x, event.raw_y],
            [event.pointer0_x, event.pointer0_y],
            event.surface_origin,
        ) else {
            return false;
        };
        match event.action {
            MotionAction::Down | MotionAction::PointerDown => {
                if self.owner.is_some() {
                    // Active stylus owns the stream; swallow concurrent palm.
                    return true;
                }
                if !event.tool.is_pen()
                    || cx < 0.0
                    || cy < 0.0
                    || cx > f64::from(self.bounds.width)
                    || cy > f64::from(self.bounds.height)
                {
                    return false;
                }
                self.owner = Some(event.pointer_id);
                self.push_sample(event, &event.current, "down", None);
                true
            }
            MotionAction::Cancel => {
                if self.owner.is_none() {
                    return false;
                }
                self.push_sample(
                    event,
                    &event.current,
                    "cancel",
                    Some("Native pointer cancelled; only unfinished samples were discarded."),
                );
                self.owner = None;
                true
            }
            MotionAction::Move => {
                let Some(owner) = self.owner else {
                    return false;
                };
                if event.pointer_id != owner {
                    // Swallow non-owner pointer moves while stylus stroke is active.
                    return true;
                }
                for hist in &event.history {
                    if self.owner.is_none() {
                        break;
                    }
                    self.push_sample(event, hist, "move", None);
                }
                if self.owner.is_some() {
                    self.push_sample(event, &event.current, "move", None);
                }
                true
            }
            MotionAction::Up | MotionAction::PointerUp => {
                let Some(owner) = self.owner else {
                    return false;
                };
                if event.pointer_id == owner {
                    self.push_sample(event, &event.current, "up", None);
                    self.owner = None;
                }
                true
            }
        }
    }

    /// Mirror `InkInput.poll()`: drain at most 128 queued JSON packets.
    pub fn poll_json(&mut self) -> String {
        let mut batch = Vec::with_capacity(self.packets.len().min(INK_POLL_BATCH_LIMIT));
        while batch.len() < INK_POLL_BATCH_LIMIT {
            let Some(packet) = self.packets.pop_front() else {
                break;
            };
            batch.push(packet);
        }
        serde_json::Value::Array(batch).to_string()
    }

    fn push_sample(
        &mut self,
        event: &NativeMotionEvent,
        sample: &RawMotionSample,
        mut phase: &str,
        mut detail: Option<&str>,
    ) {
        let Some(owner) = self.owner else {
            return;
        };
        let mut overflowed = false;
        if self.packets.len() >= INK_QUEUE_BOUND {
            self.packets.clear();
            phase = "cancel";
            detail = Some(
                "Native pen queue overflow; unfinished input refused, never silently truncated.",
            );
            overflowed = true;
        }
        let Some((cx, cy)) = self.map_canvas_point(
            [sample.x, sample.y],
            [event.raw_x, event.raw_y],
            [event.pointer0_x, event.pointer0_y],
            event.surface_origin,
        ) else {
            self.packets.clear();
            self.owner = None;
            return;
        };
        let pressure = if event.has_pressure_range {
            sample
                .pressure
                .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0)
                .map(f64::from)
        } else {
            None
        };
        let (tilt_x, tilt_y) = if event.has_tilt_range {
            sample
                .tilt_rad
                .zip(sample.orientation_rad)
                .and_then(|(t, o)| Self::project_tilt_degrees(t, o))
                .map_or((None, None), |(tx, ty)| (Some(tx), Some(ty)))
        } else {
            (None, None)
        };
        let packet = serde_json::json!({
            "session": self.session,
            "phase": phase,
            "sample": {
                "pointer": owner,
                "input": "stylus",
                "point": { "x": cx, "y": cy },
                "time_ms": sample.event_time_ms,
                "pressure": pressure,
                "tilt_x": tilt_x,
                "tilt_y": tilt_y,
                "is_eraser": event.tool == MotionTool::Eraser,
            },
            "detail": detail,
        });
        self.packets.push_back(packet);
        if overflowed {
            self.owner = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gesture_tap_presses_and_releases_without_scrolling() {
        let mut gesture = Gesture::default();
        let mut cursor = mouse::Cursor::Unavailable;
        let id = touch::Finger(1);
        let down = gesture.events(
            touch::Event::FingerPressed {
                id,
                position: Point::new(50.0, 80.0),
            },
            &mut cursor,
        );
        assert_eq!(down.len(), 2);
        assert_eq!(cursor, mouse::Cursor::Available(Point::new(50.0, 80.0)));
        // Small jitter below DRAG_THRESHOLD stays a tap.
        let jitter = gesture.events(
            touch::Event::FingerMoved {
                id,
                position: Point::new(54.0, 83.0),
            },
            &mut cursor,
        );
        assert!(jitter.is_empty());
        assert!(!gesture.is_dragging());
        let up = gesture.events(
            touch::Event::FingerLifted {
                id,
                position: Point::new(54.0, 83.0),
            },
            &mut cursor,
        );
        assert_eq!(
            up,
            vec![Event::Mouse(mouse::Event::ButtonReleased(
                mouse::Button::Left
            ))]
        );
    }

    #[test]
    fn gesture_drag_cancels_click_and_scrolls_by_delta() {
        let mut gesture = Gesture::default();
        let mut cursor = mouse::Cursor::Unavailable;
        let id = touch::Finger(2);
        gesture.events(
            touch::Event::FingerPressed {
                id,
                position: Point::new(100.0, 200.0),
            },
            &mut cursor,
        );
        let cross = gesture.events(
            touch::Event::FingerMoved {
                id,
                position: Point::new(100.0, 215.0),
            },
            &mut cursor,
        );
        assert!(gesture.is_dragging());
        assert_eq!(cursor, mouse::Cursor::Unavailable);
        assert_eq!(
            cross,
            vec![Event::Mouse(mouse::Event::ButtonReleased(
                mouse::Button::Left
            ))]
        );
        let scroll = gesture.events(
            touch::Event::FingerMoved {
                id,
                position: Point::new(112.0, 240.0),
            },
            &mut cursor,
        );
        assert_eq!(
            scroll,
            vec![
                Event::Mouse(mouse::Event::CursorMoved {
                    position: Point::new(112.0, 240.0)
                }),
                Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Pixels { x: 12.0, y: 25.0 }
                }),
            ]
        );
        // Releasing after drag emits no click release.
        let lift = gesture.events(
            touch::Event::FingerLifted {
                id,
                position: Point::new(112.0, 240.0),
            },
            &mut cursor,
        );
        assert!(lift.is_empty());
        assert!(!gesture.is_dragging());
    }

    #[test]
    fn raw_touch_routes_to_ink_before_gesture_can_scroll() {
        let mut gesture = Gesture::default();
        let mut cursor = mouse::Cursor::Unavailable;
        let id = touch::Finger(7);
        let mut observed = Vec::new();
        let press = touch::Event::FingerPressed {
            id,
            position: Point::new(40.0, 60.0),
        };
        let events = route_touch_before_gesture(press, 100, &mut gesture, &mut cursor, |ev, ts| {
            observed.push((*ev, ts));
            true
        });
        assert_eq!(events, vec![Event::Touch(press)]);
        assert_eq!(cursor, mouse::Cursor::Available(Point::new(40.0, 60.0)));
        assert!(!gesture.is_dragging());

        // Large movement claimed by ink must NOT convert into WheelScrolled.
        let drag = touch::Event::FingerMoved {
            id,
            position: Point::new(40.0, 160.0),
        };
        let events = route_touch_before_gesture(drag, 116, &mut gesture, &mut cursor, |ev, ts| {
            observed.push((*ev, ts));
            true
        });
        assert_eq!(events, vec![Event::Touch(drag)]);
        assert_eq!(observed.len(), 2);

        let lost = touch::Event::FingerLost {
            id,
            position: Point::new(40.0, 160.0),
        };
        let events = route_touch_before_gesture(lost, 132, &mut gesture, &mut cursor, |_, _| true);
        assert_eq!(events, vec![Event::Touch(lost)]);
        assert_eq!(cursor, mouse::Cursor::Unavailable);
    }

    #[test]
    fn upload_size_aligns_rows_to_256_bytes_and_rejects_overflow() {
        // 10 px * 4 bytes = 40 -> padded to 256 bytes per row.
        assert_eq!(pad_row_stride(10), Ok((40, 256)));
        assert_eq!(upload_size(10, 3), Ok(768));
        // Exact multiple of 64 pixels (256 bytes) needs no extra padding.
        assert_eq!(pad_row_stride(64), Ok((256, 256)));
        assert!(upload_size(u32::MAX, u32::MAX).is_err());
    }

    #[test]
    fn settings_round_trip_and_reject_relative_or_extra_lines() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mneme-vault-path");
        let folder = PathBuf::from("/storage/emulated/0/Documents/Mneme");
        write_settings(&path, &folder, "user:default").expect("write");
        assert_eq!(
            read_settings(&path),
            Some((folder, "user:default".to_owned()))
        );

        std::fs::write(&path, "relative/path\nuser:default\n").expect("relative");
        assert_eq!(read_settings(&path), None);

        std::fs::write(&path, "/abs/path\nuser:default\nextra\n").expect("extra");
        assert_eq!(read_settings(&path), None);
    }

    #[test]
    fn ink_bridge_coordinate_mapping_tilt_and_session_fencing() {
        let mut bridge = InkBridge::default();
        bridge.configure(
            "session-a",
            Rectangle {
                x: 20.0,
                y: 40.0,
                width: 300.0,
                height: 400.0,
            },
            2.5,
        );
        // Window is offset by (10, 30) on screen; surface origin is (10, 50).
        // Physical point in window is (125, 220) -> surface-local = (125, 200)
        // -> logical = (50, 80) -> canvas-local = (30, 40).
        let stylus_down = NativeMotionEvent {
            action: MotionAction::Down,
            pointer_id: 42,
            tool: MotionTool::Stylus,
            raw_x: 135.0,
            raw_y: 250.0,
            pointer0_x: 125.0,
            pointer0_y: 220.0,
            surface_origin: [10, 50],
            history: vec![],
            current: RawMotionSample {
                x: 125.0,
                y: 220.0,
                event_time_ms: 1000,
                pressure: Some(0.625),
                tilt_rad: Some(std::f32::consts::FRAC_PI_6),
                orientation_rad: Some(std::f32::consts::FRAC_PI_2),
            },
            has_pressure_range: true,
            has_tilt_range: true,
        };
        assert!(bridge.route(&stylus_down));
        assert_eq!(bridge.active_owner(), Some(42));

        // Concurrent finger (palm) while stylus owns stroke is swallowed without
        // enqueuing a sample or stealing ownership.
        let mut palm = stylus_down.clone();
        palm.action = MotionAction::PointerDown;
        palm.pointer_id = 99;
        palm.tool = MotionTool::Finger;
        assert!(bridge.route(&palm));
        assert_eq!(bridge.active_owner(), Some(42));
        assert_eq!(bridge.queued_len(), 1);

        let polled: Vec<serde_json::Value> =
            serde_json::from_str(&bridge.poll_json()).expect("valid json");
        assert_eq!(polled.len(), 1);
        assert_eq!(polled[0]["session"], "session-a");
        assert_eq!(polled[0]["phase"], "down");
        assert!((polled[0]["sample"]["point"]["x"].as_f64().expect("x") - 30.0).abs() < 1e-4);
        assert!((polled[0]["sample"]["point"]["y"].as_f64().expect("y") - 40.0).abs() < 1e-4);
        assert!((polled[0]["sample"]["pressure"].as_f64().expect("p") - 0.625).abs() < 1e-4);
        assert!((polled[0]["sample"]["tilt_x"].as_f64().expect("tx") - 30.0).abs() < 1e-3);
        assert!(polled[0]["sample"]["tilt_y"].as_f64().expect("ty").abs() < 1e-3);
        assert_eq!(polled[0]["sample"]["is_eraser"], false);

        // Changing session or suspending fences the active stroke and clears queue.
        bridge.suspend();
        assert_eq!(bridge.active_session(), None);
        assert_eq!(bridge.active_owner(), None);
        assert!(!bridge.route(&stylus_down));
    }

    #[test]
    fn ink_bridge_overflow_emits_cancel_and_resets_owner() {
        let mut bridge = InkBridge::default();
        bridge.configure(
            "session-overflow",
            Rectangle {
                x: 0.0,
                y: 0.0,
                width: 500.0,
                height: 500.0,
            },
            1.0,
        );
        let sample = |t: u64| RawMotionSample {
            x: 10.0,
            y: 10.0,
            event_time_ms: t,
            pressure: None,
            tilt_rad: None,
            orientation_rad: None,
        };
        let down = NativeMotionEvent {
            action: MotionAction::Down,
            pointer_id: 5,
            tool: MotionTool::Eraser,
            raw_x: 10.0,
            raw_y: 10.0,
            pointer0_x: 10.0,
            pointer0_y: 10.0,
            surface_origin: [0, 0],
            history: vec![],
            current: sample(1),
            has_pressure_range: false,
            has_tilt_range: false,
        };
        assert!(bridge.route(&down));
        // Push INK_QUEUE_BOUND moves to trigger overflow on the 4097th sample.
        let mut mv = down.clone();
        mv.action = MotionAction::Move;
        for t in 2..=(INK_QUEUE_BOUND as u64 + 1) {
            mv.current = sample(t);
            bridge.route(&mv);
        }
        assert_eq!(bridge.active_owner(), None);
        assert_eq!(bridge.queued_len(), 1);
        let polled: Vec<serde_json::Value> =
            serde_json::from_str(&bridge.poll_json()).expect("json");
        assert_eq!(polled[0]["phase"], "cancel");
        assert_eq!(polled[0]["sample"]["is_eraser"], true);
        assert!(polled[0]["sample"]["pressure"].is_null());
        assert!(
            polled[0]["detail"]
                .as_str()
                .expect("detail")
                .contains("overflow")
        );
    }
}

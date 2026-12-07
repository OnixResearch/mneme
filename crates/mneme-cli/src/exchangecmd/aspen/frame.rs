//! One newline-terminated JSON frame per direction, under an absolute deadline.
//!
//! A frame counts only when its terminating newline arrives within
//! [`MAX_FRAME_BYTES`](super::MAX_FRAME_BYTES); a peer that stops early, runs
//! past the cap, sends bytes after the newline, or trickles data past the
//! deadline is refused. Socket timeouts are re-armed before every read and
//! write with the time left until one monotonic deadline, so intermittent
//! progress cannot hold the connection past it.
//!
//! [`keys`] walks a decoded frame once and refuses a duplicate object key at
//! any depth, returning the top-level key set so an operation can refuse a
//! field it does not read even when that field is an explicit `null`.

use std::io::{Read as _, Write as _};

const READ_CHUNK_BYTES: usize = 64 * 1024;

/// Why a frame could not be read or written.
#[derive(Debug)]
pub(super) enum FrameError {
    /// The peer closed the connection before sending any byte.
    Closed,
    /// The frame was refused; the detail names why.
    Refused(String),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Closed => formatter.write_str("connection closed before a frame"),
            Self::Refused(detail) => formatter.write_str(detail),
        }
    }
}

fn remaining(deadline: std::time::Instant) -> Result<std::time::Duration, FrameError> {
    let left = deadline.saturating_duration_since(crate::clock::monotonic_now());
    if left.is_zero() {
        return Err(FrameError::Refused("frame deadline expired".to_owned()));
    }
    Ok(left)
}

/// Read exactly one newline-terminated frame (without its newline).
pub(super) fn read(
    stream: &mut std::os::unix::net::UnixStream,
    deadline: std::time::Instant,
    max_bytes: usize,
) -> Result<String, FrameError> {
    let mut frame = Vec::new();
    let mut chunk = vec![0_u8; READ_CHUNK_BYTES];
    loop {
        let left = remaining(deadline)?;
        stream
            .set_read_timeout(Some(left))
            .map_err(|error| FrameError::Refused(format!("arm read deadline: {error}")))?;
        let read = match stream.read(&mut chunk) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Err(FrameError::Refused("frame deadline expired".to_owned()));
            }
            Err(error) => return Err(FrameError::Refused(format!("read error: {error}"))),
        };
        if read == 0 {
            if frame.is_empty() {
                return Err(FrameError::Closed);
            }
            return Err(FrameError::Refused(
                "frame ended without its terminating newline".to_owned(),
            ));
        }
        let received = chunk.get(..read).unwrap_or_default();
        if let Some(newline) = received.iter().position(|byte| *byte == b'\n') {
            if newline.saturating_add(1) != read {
                return Err(FrameError::Refused(
                    "bytes follow the frame's terminating newline".to_owned(),
                ));
            }
            frame.extend_from_slice(received.get(..newline).unwrap_or_default());
            return finish(frame, max_bytes);
        }
        frame.extend_from_slice(received);
        if frame.len() >= max_bytes {
            return Err(FrameError::Refused(format!(
                "frame is not terminated within {max_bytes} bytes"
            )));
        }
    }
}

fn finish(frame: Vec<u8>, max_bytes: usize) -> Result<String, FrameError> {
    // The cap counts the terminating newline.
    if frame.len() >= max_bytes {
        return Err(FrameError::Refused(format!(
            "frame is not terminated within {max_bytes} bytes"
        )));
    }
    String::from_utf8(frame).map_err(|_| FrameError::Refused("frame is not UTF-8 text".to_owned()))
}

/// Write one frame plus its newline before `deadline`.
pub(super) fn write(
    stream: &mut std::os::unix::net::UnixStream,
    deadline: std::time::Instant,
    frame: &str,
    max_bytes: usize,
) -> Result<(), FrameError> {
    if frame.contains('\n') || frame.len() >= max_bytes {
        return Err(FrameError::Refused(format!(
            "outgoing frame must be one line under {max_bytes} bytes"
        )));
    }
    let mut pending = Vec::with_capacity(frame.len().saturating_add(1));
    pending.extend_from_slice(frame.as_bytes());
    pending.push(b'\n');
    let mut offset = 0_usize;
    while offset < pending.len() {
        let left = remaining(deadline)?;
        stream
            .set_write_timeout(Some(left))
            .map_err(|error| FrameError::Refused(format!("arm write deadline: {error}")))?;
        let rest = pending.get(offset..).unwrap_or_default();
        match stream.write(rest) {
            Ok(0) => return Err(FrameError::Refused("peer stopped reading".to_owned())),
            Ok(written) => offset = offset.saturating_add(written),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Err(FrameError::Refused("frame deadline expired".to_owned()));
            }
            Err(error) => return Err(FrameError::Refused(format!("write error: {error}"))),
        }
    }
    stream
        .flush()
        .map_err(|error| FrameError::Refused(format!("flush error: {error}")))
}

/// The top-level object keys of `text`, refusing a duplicate key at any depth.
pub(super) fn keys(text: &str) -> Result<std::collections::BTreeSet<String>, String> {
    let shape = serde_json::from_str::<Shape>(text).map_err(|error| error.to_string())?;
    shape
        .keys
        .ok_or_else(|| "frame is not a JSON object".to_owned())
}

/// A JSON value reduced to its top-level object keys, if it is an object.
struct Shape {
    keys: Option<std::collections::BTreeSet<String>>,
}

impl<'de> serde::Deserialize<'de> for Shape {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ShapeVisitor)
    }
}

struct ShapeVisitor;

impl ShapeVisitor {
    const fn scalar<E>() -> Result<Shape, E> {
        Ok(Shape { keys: None })
    }
}

impl<'de> serde::de::Visitor<'de> for ShapeVisitor {
    type Value = Shape;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Shape, E> {
        Self::scalar()
    }

    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Shape, E> {
        Self::scalar()
    }

    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Shape, E> {
        Self::scalar()
    }

    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Shape, E> {
        Self::scalar()
    }

    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Shape, E> {
        Self::scalar()
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Shape, E> {
        Self::scalar()
    }

    fn visit_none<E: serde::de::Error>(self) -> Result<Shape, E> {
        Self::scalar()
    }

    fn visit_some<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<Shape, D::Error> {
        deserializer.deserialize_any(Self)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Shape, A::Error> {
        while seq.next_element::<Shape>()?.is_some() {}
        Self::scalar()
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Shape, A::Error> {
        let mut keys = std::collections::BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if keys.contains(&key) {
                return Err(serde::de::Error::custom(format!("duplicate key {key:?}")));
            }
            map.next_value::<Shape>()?;
            keys.insert(key);
        }
        Ok(Shape { keys: Some(keys) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_keys_are_refused_at_every_depth() {
        assert!(keys(r#"{"op":"a","op":"b"}"#).is_err());
        assert!(keys(r#"{"a":{"x":1,"x":2}}"#).is_err());
        assert!(keys(r#"{"a":[{"x":1,"x":2}]}"#).is_err());
        assert!(keys("[1]").is_err());
        let present = keys(r#"{"op":"a","relation":null}"#);
        assert_eq!(
            present.map(|keys| keys.into_iter().collect::<Vec<_>>()),
            Ok(vec!["op".to_owned(), "relation".to_owned()])
        );
    }

    #[test]
    fn a_trickling_peer_cannot_outlast_the_deadline() -> Result<(), String> {
        let (mut reader, mut writer) =
            std::os::unix::net::UnixStream::pair().map_err(|error| error.to_string())?;
        let trickle = std::thread::spawn(move || {
            for _ in 0..40 {
                if writer.write_all(b" ").is_err() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        });
        let started = std::time::Instant::now();
        let deadline = started
            .checked_add(std::time::Duration::from_millis(200))
            .ok_or("deadline overflow")?;
        let outcome = read(&mut reader, deadline, 1024);
        let elapsed = started.elapsed();
        drop(reader);
        trickle.join().map_err(|_| "trickle thread panicked")?;
        assert!(
            matches!(&outcome, Err(FrameError::Refused(detail)) if detail.contains("deadline")),
            "{outcome:?}"
        );
        assert!(
            elapsed < std::time::Duration::from_millis(800),
            "{elapsed:?}"
        );
        Ok(())
    }

    #[test]
    fn frames_must_be_terminated_within_the_cap_and_alone() -> Result<(), String> {
        let far = std::time::Instant::now()
            .checked_add(std::time::Duration::from_secs(5))
            .ok_or("deadline overflow")?;
        let cases: [(&[u8], &str); 3] = [
            (b"{\"op\":\"x\"}", "terminating newline"),
            (b"0123456789abcdef\n", "not terminated within"),
            (b"{}\n{}\n", "follow the frame"),
        ];
        for (bytes, expected) in cases {
            let (mut reader, mut writer) =
                std::os::unix::net::UnixStream::pair().map_err(|error| error.to_string())?;
            writer.write_all(bytes).map_err(|error| error.to_string())?;
            drop(writer);
            let outcome = read(&mut reader, far, 16);
            assert!(
                matches!(&outcome, Err(FrameError::Refused(detail)) if detail.contains(expected)),
                "{bytes:?}: {outcome:?}"
            );
        }
        let (mut reader, mut writer) =
            std::os::unix::net::UnixStream::pair().map_err(|error| error.to_string())?;
        writer
            .write_all(b"{}\n")
            .map_err(|error| error.to_string())?;
        assert_eq!(read(&mut reader, far, 16).ok().as_deref(), Some("{}"));
        Ok(())
    }
}

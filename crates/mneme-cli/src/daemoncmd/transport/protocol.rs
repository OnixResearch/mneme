//! Newline-delimited JSON frames on the daemon's Unix socket.
//!
//! A connection carries one request frame and one response frame; a
//! subscription answers with an acknowledgement and then streams event
//! frames. A frame is one line of JSON of at most [`MAX_FRAME_BYTES`], read
//! and written under the fixed overall deadline of [`super::wire`]. Wire integers are
//! fixed-width `u32`/`u64`. Every document is parsed with duplicate object
//! members refused at every depth, so a repeated `scope` can never be read two
//! ways by two layers.

use serde::de::Error as _;

/// Wire protocol version carried by every frame.
const VERSION: u32 = 1;

/// Largest frame accepted or sent, excluding its newline.
const MAX_FRAME_BYTES: u32 = 4 * 1024 * 1024;

const READ_CHUNK_BYTES: usize = 16 * 1024;

/// Whether `length_bytes` exceed [`MAX_FRAME_BYTES`], compared without a
/// platform-dependent cast.
fn over_frame_limit(length_bytes: usize) -> bool {
    u32::try_from(length_bytes)
        .ok()
        .is_none_or(|length_bytes| length_bytes > MAX_FRAME_BYTES)
}

/// What a request frame asks the daemon to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum Operation {
    /// Answer one JSON-RPC MCP message within the requested scope.
    Mcp,
    /// Report revision, generation and cache counters.
    Status,
    /// Stream invalidation events within the requested scope's live grant
    /// until the peer leaves, falls behind, or the grant is revoked.
    Subscribe,
}

/// One decoded request frame.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    v: u32,
    pub(super) op: Operation,
    pub(super) scope: Option<String>,
    pub(super) body: Option<serde_json::Value>,
    pub(super) capability: Option<serde_json::Value>,
    pub(super) presenter: Option<String>,
}

/// Decode one request frame, refusing duplicate members and other versions.
pub(super) fn parse_request(text: &str) -> Result<Request, String> {
    let value = parse_unique(text)?;
    let request: Request =
        serde_json::from_value(value).map_err(|error| format!("malformed request: {error}"))?;
    if request.v != VERSION {
        return Err(format!(
            "unsupported protocol version; this daemon speaks {VERSION}"
        ));
    }
    Ok(request)
}

/// Encode one request frame.
pub(super) fn request_frame(
    op: Operation,
    scope: Option<&str>,
    body: Option<&serde_json::Value>,
) -> serde_json::Value {
    let mut frame = serde_json::json!({ "v": VERSION, "op": op });
    if let Some(object) = frame.as_object_mut() {
        if let Some(scope) = scope {
            object.insert("scope".to_owned(), serde_json::Value::from(scope));
        }
        if let Some(body) = body {
            object.insert("body".to_owned(), body.clone());
        }
    }
    frame
}

/// A successful response carrying `value` under `member`.
pub(super) fn accepted(member: &str, value: serde_json::Value) -> serde_json::Value {
    let mut frame = serde_json::Map::new();
    frame.insert("v".to_owned(), serde_json::Value::from(VERSION));
    frame.insert("ok".to_owned(), serde_json::Value::Bool(true));
    frame.insert(member.to_owned(), value);
    serde_json::Value::Object(frame)
}

/// A refused request; the message never names vault content.
pub(super) fn refusal(message: &str) -> serde_json::Value {
    serde_json::json!({ "v": VERSION, "ok": false, "error": message })
}

/// Buffered reader of newline-terminated frames.
///
/// `scanned` counts the pending bytes already searched for a newline, so a
/// frame arriving in many short reads is scanned once, not once per read.
#[derive(Default)]
pub(super) struct FrameReader {
    pending: Vec<u8>,
    scanned: usize,
}

impl FrameReader {
    /// The next frame, `None` when the peer closed cleanly between frames.
    pub(super) fn next<S: super::wire::Timed>(
        &mut self,
        stream: &mut S,
    ) -> Result<Option<String>, String> {
        loop {
            if let Some(line) = self.take_line()? {
                return Ok(Some(line));
            }
            let mut chunk = [0_u8; READ_CHUNK_BYTES];
            let read = super::wire::read_some(stream, &mut chunk)?;
            if read.is_empty() {
                if self.pending.is_empty() {
                    return Ok(None);
                }
                return Err("peer closed the connection mid-frame".to_owned());
            }
            self.pending.extend_from_slice(read);
        }
    }

    fn take_line(&mut self) -> Result<Option<String>, String> {
        let unscanned = self.pending.get(self.scanned..).unwrap_or_default();
        let Some(offset) = unscanned.iter().position(|byte| *byte == b'\n') else {
            self.scanned = self.pending.len();
            if over_frame_limit(self.pending.len()) {
                return Err(format!("frame exceeds {MAX_FRAME_BYTES} bytes"));
            }
            return Ok(None);
        };
        debug_assert!(
            offset < unscanned.len(),
            "the newline lies inside the unscanned tail"
        );
        let end = self.scanned.saturating_add(offset);
        if over_frame_limit(end) {
            return Err(format!("frame exceeds {MAX_FRAME_BYTES} bytes"));
        }
        debug_assert!(
            !over_frame_limit(end),
            "the accepted frame is within its limit"
        );
        let mut line: Vec<u8> = self.pending.drain(..=end).collect();
        self.scanned = 0;
        line.pop();
        String::from_utf8(line)
            .map(Some)
            .map_err(|_| "frame is not UTF-8".to_owned())
    }
}

/// One frame and its newline as bytes, refused over [`MAX_FRAME_BYTES`].
pub(super) fn encode_frame(frame: &serde_json::Value) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec(frame).map_err(|error| format!("encode: {error}"))?;
    if over_frame_limit(bytes.len()) {
        return Err(format!("frame exceeds {MAX_FRAME_BYTES} bytes"));
    }
    bytes.push(b'\n');
    Ok(bytes)
}

/// Write one frame and its newline.
pub(super) fn write_frame<S: super::wire::Timed>(
    stream: &mut S,
    frame: &serde_json::Value,
) -> Result<(), String> {
    super::wire::write_all(stream, &encode_frame(frame)?)
}

/// Whether `value` encodes to at most `limit_bytes`, measured without
/// materializing the encoding.
pub(super) fn fits(value: &serde_json::Value, limit_bytes: u64) -> bool {
    serde_json::to_writer(Budget { left: limit_bytes }, value).is_ok()
}

/// A sink that refuses bytes beyond its remaining budget.
struct Budget {
    left: u64,
}

impl std::io::Write for Budget {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let over = || std::io::Error::other("over the byte budget");
        let count = u64::try_from(bytes.len()).map_err(|_| over())?;
        self.left = self.left.checked_sub(count).ok_or_else(over)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Parse one JSON document, refusing a duplicate object member at any depth.
pub(super) fn parse_unique(text: &str) -> Result<serde_json::Value, String> {
    let mut deserializer = serde_json::Deserializer::from_str(text);
    let Unique(value) = serde::Deserialize::deserialize(&mut deserializer)
        .map_err(|error| format!("invalid JSON: {error}"))?;
    deserializer
        .end()
        .map_err(|error| format!("invalid JSON: {error}"))?;
    Ok(value)
}

/// A JSON value whose objects carry each member name at most once.
struct Unique(serde_json::Value);

impl<'de> serde::Deserialize<'de> for Unique {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(UniqueVisitor).map(Unique)
    }
}

struct UniqueVisitor;

impl<'de> serde::de::Visitor<'de> for UniqueVisitor {
    type Value = serde_json::Value;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON value without duplicate object members")
    }

    fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<Self::Value, E> {
        Ok(serde_json::Value::Bool(value))
    }

    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Self::Value, E> {
        Ok(serde_json::Value::from(value))
    }

    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Self::Value, E> {
        Ok(serde_json::Value::from(value))
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Self::Value, E> {
        serde_json::Number::from_f64(value)
            .map(serde_json::Value::Number)
            .ok_or_else(|| E::custom("non-finite number"))
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(serde_json::Value::from(value))
    }

    fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Self::Value, E> {
        Ok(serde_json::Value::String(value))
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(serde_json::Value::Null)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        // A frame is bounded, so its items are too; the hint only presizes.
        let mut items = Vec::with_capacity(seq.size_hint().map_or(0, |hint| hint.min(1024)));
        while let Some(Unique(item)) = seq.next_element()? {
            items.push(item);
        }
        Ok(serde_json::Value::Array(items))
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut object = serde_json::Map::new();
        while let Some(name) = map.next_key::<String>()? {
            let Unique(value) = map.next_value()?;
            if object.contains_key(&name) {
                return Err(A::Error::custom(format!("duplicate member {name:?}")));
            }
            object.insert(name, value);
        }
        Ok(serde_json::Value::Object(object))
    }
}

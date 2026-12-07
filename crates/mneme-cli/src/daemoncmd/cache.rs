//! Warm results held as the bytes they are served as, and the payload files
//! they were computed against.
//!
//! An answer is encoded once, into a sink that stops as soon as the encoding,
//! escaped inside the JSON string a transport carries it in, would exceed its
//! budget, so an oversized answer costs at most that budget before it is
//! refused. A cacheable answer is encoded with a per-daemon request-identity
//! placeholder whose byte range is remembered: a warm hit copies the stored
//! bytes around the caller's own identity instead of encoding the document
//! again, and the warm budgets bound exactly the bytes held.
//!
//! The stamp a warm result is keyed by is read from the ledger, which never
//! sees a payload file removed, replaced or rewritten behind the engine's
//! back. Every warm result is therefore also bound to the identity (device,
//! inode, length, modification and change times) of every file under the
//! workspace's payload directory, sampled before the answer was computed. A
//! hit re-checks those identities first, the same per-file check the engine's
//! own verified-record cache makes, and any difference discards the warm
//! results so the read is computed and meets the engine's integrity check.
//! A workspace with more than [`MAX_PAYLOAD_FILES`] payload files is never
//! served warm.

use std::os::unix::fs::MetadataExt as _;

/// Most payload files (and directories) one warm binding samples.
const MAX_PAYLOAD_FILES: usize = 16 * 1024;

/// One cached answer as document text and the byte range of its
/// request-identity placeholder.
#[derive(Clone)]
pub(super) struct Encoded {
    text: std::sync::Arc<str>,
    identity: std::ops::Range<usize>,
}

impl Encoded {
    /// Encode `value` with its request identity replaced by `placeholder`, at
    /// most `limit` bytes once escaped; `None` when over the limit, when the
    /// answer carries no request identity, or when the placeholder cannot be
    /// located exactly once.
    pub(super) fn cacheable(
        value: &mneme_core::Value,
        placeholder: &str,
        limit: u64,
    ) -> Option<Self> {
        let text = encode(&with_request_id(value, placeholder)?, limit)?;
        let mut found = text.match_indices(placeholder);
        let (Some((start, _)), None) = (found.next(), found.next()) else {
            return None;
        };
        Some(Self {
            text: std::sync::Arc::from(text),
            identity: start..start.saturating_add(placeholder.len()),
        })
    }

    /// The bytes this entry holds.
    pub(super) fn bytes(&self) -> Option<u64> {
        u64::try_from(self.text.len()).ok()
    }

    /// The stored document addressed to `request_id`, copied, not re-encoded.
    pub(super) fn addressed(&self, request_id: &str) -> String {
        let quoted = serde_json::Value::from(request_id).to_string();
        let escaped = quoted
            .get(1..quoted.len().saturating_sub(1))
            .unwrap_or_default();
        let head = self.text.get(..self.identity.start).unwrap_or_default();
        let tail = self.text.get(self.identity.end..).unwrap_or_default();
        let mut text = String::with_capacity(
            head.len()
                .saturating_add(escaped.len())
                .saturating_add(tail.len()),
        );
        text.push_str(head);
        text.push_str(escaped);
        text.push_str(tail);
        text
    }
}

/// `value` as document text, or `None` once its size escaped inside a JSON
/// string would exceed `limit`.
///
/// The pinned engine's encoder builds its JSON tree from the in-memory value;
/// only the text is bounded here, and it is never built twice.
pub(super) fn encode(value: &mneme_core::Value, limit: u64) -> Option<String> {
    let mut sink = Capped {
        bytes: Vec::new(),
        escaped: 0,
        limit,
    };
    serde_json::to_writer(&mut sink, &mneme_core::encode_document(value)).ok()?;
    String::from_utf8(sink.bytes).ok()
}

/// `value` re-addressed to `request_id`; `None` when it carries no identity.
fn with_request_id(value: &mneme_core::Value, request_id: &str) -> Option<mneme_core::Value> {
    let mut entries = value.as_dictionary()?.clone();
    entries.insert(
        mneme_core::Value::symbol("request-id"),
        mneme_core::Value::string(request_id),
    );
    Some(mneme_core::Value::dictionary(entries))
}

/// A buffer that refuses bytes once their escaped size passes `limit`.
struct Capped {
    bytes: Vec<u8>,
    escaped: u64,
    limit: u64,
}

impl std::io::Write for Capped {
    fn write(&mut self, chunk: &[u8]) -> std::io::Result<usize> {
        let cost: u64 = chunk.iter().map(|byte| escaped_width(*byte)).sum();
        self.escaped = self.escaped.saturating_add(cost);
        if self.escaped > self.limit {
            return Err(std::io::Error::other("over the encoding budget"));
        }
        self.bytes.extend_from_slice(chunk);
        Ok(chunk.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Bytes `byte` occupies once escaped inside a JSON string.
fn escaped_width(byte: u8) -> u64 {
    match byte {
        b'"' | b'\\' | 0x08 | 0x0c | b'\n' | b'\r' | b'\t' => 2,
        0x00..=0x1f => 6,
        _ => 1,
    }
}

/// What identifies one file's contents without reading them.
#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    device: u64,
    inode: u64,
    length: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl FileStamp {
    fn of(metadata: &std::fs::Metadata) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            length: metadata.len(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        }
    }
}

/// The identity of every payload file at one moment.
pub(super) struct Payloads {
    files: Vec<(std::path::PathBuf, FileStamp)>,
}

impl Payloads {
    /// Sample every file under the workspace's payload directory; `None` when
    /// it cannot be read or holds more than [`MAX_PAYLOAD_FILES`] entries.
    pub(super) fn capture(root: &std::path::Path) -> Option<Self> {
        let mut files = Vec::new();
        let mut directories = vec![root.join(mneme_store::payload::BLOB_DIRECTORY)];
        let mut seen: usize = 0;
        while let Some(directory) = directories.pop() {
            let entries = match std::fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => return None,
            };
            for entry in entries {
                seen = seen.saturating_add(1);
                if seen > MAX_PAYLOAD_FILES {
                    return None;
                }
                let path = entry.ok()?.path();
                let metadata = std::fs::symlink_metadata(&path).ok()?;
                if metadata.is_dir() {
                    directories.push(path);
                } else {
                    files.push((path, FileStamp::of(&metadata)));
                }
            }
        }
        Some(Self { files })
    }

    /// Whether every sampled file is still the same file, unchanged.
    pub(super) fn unchanged(&self) -> bool {
        self.files.iter().all(|(path, stamp)| {
            std::fs::symlink_metadata(path).is_ok_and(|metadata| FileStamp::of(&metadata) == *stamp)
        })
    }
}

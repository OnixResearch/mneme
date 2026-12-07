//! Warm results held as the bytes they are served as.
//!
//! An answer is encoded once, straight from the tagged value into a sink that
//! stops as soon as the encoding, escaped inside the JSON string a transport
//! carries it in, would exceed its budget. The encoder writes the exact text
//! `mneme_core::encode_document` produces without building its JSON tree, so
//! an oversized answer (an image's bytes, say) costs at most that budget before
//! it is refused, and the refusal is final: [`EncodeError::OverBudget`] is never
//! retried, while [`EncodeError::NotCacheable`] only means the answer cannot be
//! re-addressed and is encoded once more without a placeholder.
//!
//! A cacheable answer is encoded with a per-daemon request-identity
//! placeholder written in place of its own identity (the response is never
//! cloned to do so), and the placeholder's byte range is remembered: a warm hit
//! copies the stored bytes around the caller's own identity instead of encoding
//! the document again, and the warm budgets bound exactly the bytes held.

use serde::ser::SerializeMap as _;

/// Input bytes Base64-encoded per formatter write: a multiple of three, so
/// the pieces concatenate to the encoding of the whole.
const BASE64_INPUT_CHUNK: usize = 3 * 1024;

/// Base64 output per [`BASE64_INPUT_CHUNK`].
const BASE64_OUTPUT_CHUNK: usize = BASE64_INPUT_CHUNK / 3 * 4;

/// The standard Base64 alphabet the tagged transport uses.
const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The dictionary key an answer's request identity is stored under.
const REQUEST_ID: &str = "request-id";

/// Why an answer was not encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EncodeError {
    /// The encoding passed its budget; no other encoding of it can fit.
    OverBudget,
    /// The answer carries no single request identity to re-address.
    NotCacheable,
}

/// One cached answer as document text and the byte range of its
/// request-identity placeholder.
#[derive(Clone)]
pub(super) struct Encoded {
    text: std::sync::Arc<str>,
    identity: std::ops::Range<usize>,
}

impl Encoded {
    /// Encode `value` with its request identity replaced by `placeholder`, at
    /// most `limit` bytes once escaped.
    ///
    /// [`EncodeError::NotCacheable`] when the answer carries no request
    /// identity or the placeholder cannot be located exactly once.
    pub(super) fn cacheable(
        value: &mneme_core::Value,
        placeholder: &str,
        limit: u64,
    ) -> Result<Self, EncodeError> {
        let entries = value.as_dictionary().ok_or(EncodeError::NotCacheable)?;
        if !entries.keys().any(is_request_id) {
            return Err(EncodeError::NotCacheable);
        }
        let document = Document {
            value,
            request_id: Some(placeholder),
        };
        let text = write_capped(&document, limit)?;
        let mut found = text.match_indices(placeholder);
        let (Some((start, _)), None) = (found.next(), found.next()) else {
            return Err(EncodeError::NotCacheable);
        };
        Ok(Self {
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

/// `value` as document text, or [`EncodeError::OverBudget`] as soon as its
/// size escaped inside a JSON string would exceed `limit`.
pub(super) fn encode(value: &mneme_core::Value, limit: u64) -> Result<String, EncodeError> {
    write_capped(
        &Document {
            value,
            request_id: None,
        },
        limit,
    )
}

/// `document` written into a buffer that refuses bytes past `limit`.
fn write_capped(document: &Document<'_>, limit: u64) -> Result<String, EncodeError> {
    let mut sink = Capped {
        bytes: Vec::new(),
        escaped: 0,
        limit,
    };
    // The sink is the only source of a write error.
    serde_json::to_writer(&mut sink, document).map_err(|_| EncodeError::OverBudget)?;
    String::from_utf8(sink.bytes).map_err(|_| EncodeError::NotCacheable)
}

fn is_request_id(key: &mneme_core::Value) -> bool {
    key.as_symbol()
        .is_some_and(|symbol| symbol.as_str() == REQUEST_ID)
}

/// Whether this build's `serde_json::Map` keeps its keys sorted rather than
/// in insertion order (the `preserve_order` feature), probed once on the
/// same map type the engine's encoder builds, so members are written in the
/// order that map would hold them.
static MAP_SORTS_KEYS: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
    let mut probe = serde_json::Map::new();
    probe.insert("t".to_owned(), serde_json::Value::Null);
    probe.insert("a".to_owned(), serde_json::Value::Null);
    probe.keys().next().is_some_and(|first| first == "a")
});

/// The versioned transport document; a top-level request identity is
/// written as `request_id` when one is given.
struct Document<'a> {
    value: &'a mneme_core::Value,
    request_id: Option<&'a str>,
}

impl serde::Serialize for Document<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let readdressed = self.readdressed();
        let value = readdressed
            .as_ref()
            .map_or(Part::Value(self.value), Part::Dictionary);
        let format = Part::Text(mneme_core::transport::TRANSPORT_FORMAT);
        let version = Part::Number(u64::from(mneme_core::transport::TRANSPORT_VERSION));
        object(
            serializer,
            &[("format", format), ("version", version), ("value", value)],
        )
    }
}

impl<'a> Document<'a> {
    /// The top-level dictionary with its request identity replaced, when an
    /// identity is given.
    fn readdressed(&self) -> Option<Dictionary<'a>> {
        Some(Dictionary {
            entries: self.value.as_dictionary()?,
            request_id: Some(self.request_id?),
        })
    }
}

/// One value with its explicit type tag, as `mneme_core::encode_value`
/// writes it.
struct Tagged<'a>(&'a mneme_core::Value);

impl serde::Serialize for Tagged<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            mneme_core::Value::Boolean(boolean) => {
                tagged(serializer, "bool", ("v", Part::Boolean(*boolean)))
            }
            mneme_core::Value::Double(double) => {
                let bits = format_args!("{:016x}", double.bits());
                tagged(serializer, "double", ("bits", Part::Shown(&bits)))
            }
            mneme_core::Value::SignedInteger(integer) => {
                tagged(serializer, "int", ("v", Part::Shown(integer.as_bigint())))
            }
            mneme_core::Value::String(text) => {
                tagged(serializer, "string", ("v", Part::Text(text)))
            }
            mneme_core::Value::ByteString(bytes) => {
                let encoded = Base64(bytes.as_slice());
                tagged(serializer, "bytes", ("v", Part::Shown(&encoded)))
            }
            mneme_core::Value::Symbol(symbol) => {
                tagged(serializer, "symbol", ("v", Part::Text(symbol.as_str())))
            }
            mneme_core::Value::Record(record) => object(
                serializer,
                &[
                    ("t", Part::Text("record")),
                    ("label", Part::Value(record.label())),
                    ("fields", Part::Items(record.fields())),
                ],
            ),
            mneme_core::Value::Sequence(items) => {
                tagged(serializer, "sequence", ("items", Part::Items(items)))
            }
            mneme_core::Value::Set(items) => {
                tagged(serializer, "set", ("items", Part::Members(items)))
            }
            mneme_core::Value::Dictionary(entries) => Part::Dictionary(&Dictionary {
                entries,
                request_id: None,
            })
            .serialize(serializer),
            mneme_core::Value::Embedded(inner) => {
                tagged(serializer, "embedded", ("value", Part::Value(inner)))
            }
        }
    }
}

/// A tagged object with one `(name, value)` member besides its tag.
fn tagged<S: serde::Serializer>(
    serializer: S,
    tag: &str,
    member: (&str, Part<'_>),
) -> Result<S::Ok, S::Error> {
    object(serializer, &[("t", Part::Text(tag)), member])
}

/// Write `members`, given in the engine's insertion order, as one JSON
/// object in the order the engine's map holds them.
fn object<S: serde::Serializer>(
    serializer: S,
    members: &[(&str, Part<'_>)],
) -> Result<S::Ok, S::Error> {
    let mut slots = [0_usize, 1, 2];
    let order = slots
        .get_mut(..members.len())
        .ok_or_else(|| serde::ser::Error::custom("a tagged object has at most three members"))?;
    if *MAP_SORTS_KEYS {
        order.sort_by_key(|index| members.get(*index).map(|(name, _)| *name));
    }
    let mut map = serializer.serialize_map(Some(members.len()))?;
    for (name, part) in order.iter().filter_map(|index| members.get(*index)) {
        map.serialize_entry(name, part)?;
    }
    map.end()
}

/// One member's value.
#[derive(Clone, Copy)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Part<'a> {
    /// A plain JSON string.
    Text(&'a str),
    /// A plain JSON number.
    Number(u64),
    /// A plain JSON boolean.
    Boolean(bool),
    /// A plain JSON string streamed from its display form.
    Shown(&'a dyn std::fmt::Display),
    /// A tagged value.
    Value(&'a mneme_core::Value),
    /// A tagged string value standing in for a dictionary entry's value.
    TaggedText(&'a str),
    /// Tagged values, as an array.
    Items(&'a [mneme_core::Value]),
    /// A set's tagged members, in order, as an array.
    Members(&'a std::collections::BTreeSet<mneme_core::Value>),
    /// A tagged dictionary.
    Dictionary(&'a Dictionary<'a>),
    /// A dictionary's tagged entries, as an array.
    Entries(&'a Dictionary<'a>),
}

impl serde::Serialize for Part<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Text(text) => serializer.serialize_str(text),
            Self::Number(number) => serializer.serialize_u64(*number),
            Self::Boolean(boolean) => serializer.serialize_bool(*boolean),
            Self::Shown(shown) => serializer.collect_str(shown),
            Self::Value(value) => Tagged(value).serialize(serializer),
            Self::TaggedText(text) => object(
                serializer,
                &[("t", Self::Text("string")), ("v", Self::Text(text))],
            ),
            Self::Items(items) => serializer.collect_seq(items.iter().map(Tagged)),
            Self::Members(items) => serializer.collect_seq(items.iter().map(Tagged)),
            Self::Dictionary(dictionary) => object(
                serializer,
                &[
                    ("t", Self::Text("dictionary")),
                    ("entries", Self::Entries(dictionary)),
                ],
            ),
            Self::Entries(dictionary) => serializer.collect_seq(dictionary.entries()),
        }
    }
}

/// A dictionary, its request identity optionally replaced.
struct Dictionary<'a> {
    entries: &'a std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    request_id: Option<&'a str>,
}

impl Dictionary<'_> {
    /// Every entry in order, the request identity's value replaced.
    fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        self.entries.iter().map(|(key, value)| Entry {
            key,
            value: self
                .request_id
                .filter(|_| is_request_id(key))
                .map_or(Part::Value(value), Part::TaggedText),
        })
    }
}

/// One dictionary entry.
struct Entry<'a> {
    key: &'a mneme_core::Value,
    value: Part<'a>,
}

impl serde::Serialize for Entry<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        object(
            serializer,
            &[
                ("t", Part::Text("entry")),
                ("key", Part::Value(self.key)),
                ("value", self.value),
            ],
        )
    }
}

/// Bytes as strict standard Base64 with padding, written a bounded piece at
/// a time so a writer that refuses stops the encoding early.
struct Base64<'a>(&'a [u8]);

impl std::fmt::Display for Base64<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut piece = [0_u8; BASE64_OUTPUT_CHUNK];
        for chunk in self.0.chunks(BASE64_INPUT_CHUNK) {
            let written = base64_piece(chunk, &mut piece);
            let text = piece
                .get(..written)
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .ok_or(std::fmt::Error)?;
            formatter.write_str(text)?;
        }
        Ok(())
    }
}

/// Encode `input` (at most [`BASE64_INPUT_CHUNK`] bytes) into `output`; the
/// bytes written.
fn base64_piece(input: &[u8], output: &mut [u8; BASE64_OUTPUT_CHUNK]) -> usize {
    debug_assert!(
        input.len() <= BASE64_INPUT_CHUNK,
        "a piece never exceeds its output buffer"
    );
    let symbol = |index: u8| BASE64_ALPHABET[usize::from(index & 0x3f)];
    let mut written: usize = 0;
    let (slots, _) = output.as_chunks_mut::<4>();
    for (group, slot) in input.chunks(3).zip(slots) {
        let first = group.first().copied().unwrap_or_default();
        let second = group.get(1).copied();
        let third = group.get(2).copied();
        let encoded = [
            symbol(first >> 2),
            symbol(((first & 0b11) << 4) | (second.unwrap_or_default() >> 4)),
            second.map_or(b'=', |second| {
                symbol(((second & 0b1111) << 2) | (third.unwrap_or_default() >> 6))
            }),
            third.map_or(b'=', symbol),
        ];
        *slot = encoded;
        written = written.saturating_add(4);
    }
    debug_assert_eq!(
        written,
        input.len().div_ceil(3).saturating_mul(4),
        "every input group was encoded"
    );
    written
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

#[cfg(test)]
#[path = "cache/tests.rs"]
mod tests;

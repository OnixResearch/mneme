//! The streaming encoder against the engine's own encoder, and its budget.

const PLACEHOLDER: &str = "0123456789abcdef0123456789abcdef";

/// A caller identity exercising every escape `serde_json` writes.
const ESCAPE_HEAVY: &str = "caller \\ 2 \"q\" \u{1}\u{1f}\n\t\u{8}\u{c}\r é ✓ \u{7f} /";

fn symbol(name: &str) -> mneme_core::Symbol {
    mneme_core::Symbol::from(name)
}

/// A value exercising every tagged kind, escapes and multi-piece Base64.
fn every_kind() -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary(scalars().into_iter().chain(compounds()))
}

/// Every scalar kind, with escapes and multi-piece, padded Base64.
fn scalars() -> Vec<(mneme_core::Symbol, mneme_core::Value)> {
    let bytes: Vec<u8> = (0..super::BASE64_INPUT_CHUNK * 2 + 2)
        .map(|index| u8::try_from(index % 251).unwrap_or_default())
        .collect();
    vec![
        (symbol("request-id"), mneme_core::Value::string("req \"1\"")),
        (symbol("flag"), mneme_core::Value::Boolean(true)),
        (symbol("ratio"), mneme_core::Value::double(-0.25)),
        (
            symbol("large"),
            large_integer("-123456789012345678901234567890"),
        ),
        (symbol("text"), mneme_core::Value::string("tab\t é \u{1} /")),
        (symbol("bytes"), mneme_core::Value::bytes(bytes)),
        (symbol("short"), mneme_core::Value::bytes(vec![1_u8, 2])),
        (symbol("empty"), mneme_core::Value::bytes(Vec::new())),
    ]
}

/// Every compound kind.
fn compounds() -> Vec<(mneme_core::Symbol, mneme_core::Value)> {
    let integer = mneme_core::Value::integer;
    let record = mneme_core::Value::record_named("point", vec![integer(3)]);
    let items = mneme_core::Value::sequence(vec![mneme_core::Value::symbol("a")]);
    let set = mneme_core::Value::set([integer(2), integer(1)]);
    let inner = mneme_core::Value::embedded(mneme_core::Value::string("x"));
    vec![
        (symbol("record"), record),
        (symbol("items"), items),
        (symbol("set"), set),
        (symbol("inner"), inner),
    ]
}

/// An integer wider than any machine word, decoded from its transport text.
fn large_integer(text: &str) -> mneme_core::Value {
    let document = serde_json::json!({
        "format": mneme_core::transport::TRANSPORT_FORMAT,
        "version": 1,
        "value": { "t": "int", "v": text },
    });
    mneme_core::decode_document(&document.to_string()).unwrap_or(mneme_core::Value::Boolean(false))
}

#[test]
fn the_streamed_encoding_is_the_engines_encoding() {
    let value = every_kind();
    let streamed = super::encode(&value, u64::MAX);
    assert_eq!(streamed, Ok(mneme_core::encode_document_string(&value)));
}

#[test]
fn a_cacheable_encoding_readdresses_the_engines_encoding() -> Result<(), super::EncodeError> {
    let value = every_kind();
    let entry = super::Encoded::cacheable(&value, PLACEHOLDER, u64::MAX)?;
    let mut entries = value.as_dictionary().cloned().unwrap_or_default();
    entries.insert(
        mneme_core::Value::symbol("request-id"),
        mneme_core::Value::string(ESCAPE_HEAVY),
    );
    let expected = mneme_core::encode_document_string(&mneme_core::Value::dictionary(entries));
    assert_eq!(entry.addressed(ESCAPE_HEAVY), Ok(expected));
    Ok(())
}

#[test]
fn an_identity_that_would_pass_the_budget_is_refused_before_it_is_addressed()
-> Result<(), super::EncodeError> {
    let limit_bytes: u64 = 4 * 1024;
    let value = mneme_core::Value::symbol_dictionary([(
        symbol("request-id"),
        mneme_core::Value::string("small"),
    )]);
    let entry = super::Encoded::cacheable(&value, PLACEHOLDER, limit_bytes)?;
    // Each control character costs seven escaped bytes, so this identity of
    // one budget's length in characters carries seven budgets.
    let huge: String = std::iter::repeat_n('\u{1}', 4 * 1024).collect();
    assert_eq!(entry.addressed(&huge), Err(super::EncodeError::OverBudget));
    let quotes: String = std::iter::repeat_n('"', 1024).collect();
    assert_eq!(
        entry.addressed(&quotes),
        Err(super::EncodeError::OverBudget)
    );
    let fitting = entry.addressed("caller-1")?;
    assert!(fitting.contains("caller-1"), "{fitting}");
    Ok(())
}

#[test]
fn an_answer_without_a_request_identity_is_not_cacheable() {
    let value =
        mneme_core::Value::symbol_dictionary([(symbol("ok"), mneme_core::Value::Boolean(true))]);
    let refused = super::Encoded::cacheable(&value, PLACEHOLDER, u64::MAX).err();
    assert_eq!(refused, Some(super::EncodeError::NotCacheable));
}

#[test]
fn an_oversized_answer_fails_on_the_first_pass_within_its_budget() {
    let limit_bytes: u64 = 1024;
    let value = mneme_core::Value::symbol_dictionary([
        (symbol("request-id"), mneme_core::Value::string("big")),
        (
            symbol("image"),
            mneme_core::Value::bytes(vec![0xa5_u8; 8 * 1024 * 1024]),
        ),
    ]);
    let refused = super::Encoded::cacheable(&value, PLACEHOLDER, limit_bytes).err();
    assert_eq!(refused, Some(super::EncodeError::OverBudget));
    let mut sink = super::Capped {
        bytes: Vec::new(),
        escaped: 0,
        limit_bytes,
    };
    let document = super::Document {
        value: &value,
        request_id: None,
    };
    let written = serde_json::to_writer(&mut sink, &document);
    assert!(written.is_err(), "an 8 MiB answer fit in 1 KiB");
    let held_bytes = u64::try_from(sink.bytes.len()).unwrap_or(u64::MAX);
    assert!(
        held_bytes <= limit_bytes,
        "{held_bytes} bytes were held past the budget"
    );
}

//! Reading a `lattice.pure-inet-result.v1` document.
//!
//! Only the fields this consumer binds are read; other producer fields
//! (counters, limits, semantic counts, invocation identities) are Lattice's
//! and are neither required nor trusted here. Every I64 travels as a
//! canonical decimal string; a JSON number is refused even when it fits.

/// The Lattice binding fields that name the requested computation, in the
/// order they are checked.
const COMPUTATION_FIELDS: [(&str, super::decision::ComputationField); 5] = [
    (
        "program_identity",
        super::decision::ComputationField::ProgramIdentity,
    ),
    (
        "inputs_identity",
        super::decision::ComputationField::InputsIdentity,
    ),
    (
        "producer_revision",
        super::decision::ComputationField::ProducerRevision,
    ),
    (
        "net_contract",
        super::decision::ComputationField::NetContract,
    ),
    ("rule_table", super::decision::ComputationField::RuleTable),
];

/// The exact result of a complete, authoritative document bound to `record`.
pub(super) fn complete_result(
    record: &super::request::BindingRecord,
    document: &serde_json::Value,
) -> Result<i64, super::decision::Refusal> {
    let schema = document.get("schema").and_then(serde_json::Value::as_str);
    if schema != Some(super::contract::RESULT_SCHEMA) {
        return Err(super::decision::Refusal::UnsupportedResultSchema);
    }
    let evaluation = document
        .get("evaluation")
        .and_then(serde_json::Value::as_str)
        .ok_or(super::decision::Refusal::MalformedDocument)?;
    let is_authoritative = document
        .get("authoritative")
        .and_then(serde_json::Value::as_bool)
        .ok_or(super::decision::Refusal::MalformedDocument)?;
    let binding = document
        .get("binding")
        .and_then(serde_json::Value::as_object)
        .ok_or(super::decision::Refusal::MalformedDocument)?;
    let has_result = document.get("result").is_some();
    if evaluation != "complete" || !is_authoritative || !has_result {
        return Err(super::decision::Refusal::NotAuthoritative);
    }
    debug_assert!(is_authoritative);
    if text(binding, "consumer_binding")? != record.consumer_binding {
        return Err(super::decision::Refusal::ForeignBinding);
    }
    check_computation(binding, &record.computation)?;
    debug_assert_eq!(
        text(binding, "consumer_binding"),
        Ok(record.consumer_binding.as_str())
    );
    document
        .get("result")
        .and_then(serde_json::Value::as_str)
        .and_then(parse_canonical_i64)
        .ok_or(super::decision::Refusal::NonCanonicalResult)
}

/// Require every computation field of `binding` to equal the request's.
fn check_computation(
    binding: &serde_json::Map<String, serde_json::Value>,
    computation: &super::request::Computation,
) -> Result<(), super::decision::Refusal> {
    let expected = [
        &computation.program_identity,
        &computation.inputs_identity,
        &computation.producer_revision,
        &computation.net_contract,
        &computation.rule_table,
    ];
    debug_assert_eq!(expected.len(), COMPUTATION_FIELDS.len());
    for ((key, field), expected) in COMPUTATION_FIELDS.into_iter().zip(expected) {
        if text(binding, key)? != expected {
            return Err(super::decision::Refusal::CrossedComputation(field));
        }
    }
    Ok(())
}

/// A required string field of the binding object.
fn text<'a>(
    binding: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<&'a str, super::decision::Refusal> {
    binding
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or(super::decision::Refusal::MalformedDocument)
}

/// Parse only `0` or a signed nonzero decimal with no `+`, leading zero or
/// negative zero, within I64.
pub(super) fn parse_canonical_i64(text: &str) -> Option<i64> {
    if text == "0" {
        return Some(0);
    }
    let digits = text.strip_prefix('-').unwrap_or(text);
    let is_canonical = !digits.is_empty()
        && !digits.starts_with('0')
        && digits.bytes().all(|byte| byte.is_ascii_digit());
    if is_canonical {
        text.parse().ok()
    } else {
        None
    }
}

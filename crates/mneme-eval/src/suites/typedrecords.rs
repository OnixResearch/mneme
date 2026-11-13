//! Suites for the `typed-records` capability.
//!
//! These suites cover schema envelopes, stable identity, tagged transport,
//! canonical content identity, explicit time/scope primitives, and schema
//! evolution. Each case declares the scenario it exercises and the expectations
//! it must satisfy; the runner compares those fixture-authored expectations with
//! what the production crates actually do. A missing fixture or runner is
//! reported as unimplemented, never as success.

/// Every fixture-case key this build reads.
///
/// The derived decoder ignores a member it does not know, so a misspelled
/// expectation (`errorcode`) would otherwise leave the case asserting nothing.
/// The same key set is shared with the other core suites, whose fixtures use the
/// one case schema.
const CASE_KEYS: &[&str] = &[
    "id",
    "expect",
    "value",
    "valueFile",
    "document",
    "left",
    "leftFile",
    "right",
    "rightFile",
    "records",
    "recordsFile",
    "recordFiles",
    "before",
    "beforeFile",
    "beforeFiles",
    "after",
    "afterFile",
    "afterFiles",
    "record",
    "recordFile",
    "sourceFiles",
    "publications",
    "mode",
    "extension",
    "supported",
    "targetRevision",
    "targetVersion",
    "lifecycle",
    "errorCode",
    "errorPath",
    "skip",
];

/// Reject a case member this build does not read.
///
/// The check runs on the raw fixture bytes because the typed decoder drops
/// unknown members: a typo in an expectation must fail the suite instead of
/// silently weakening the case.
pub(crate) fn reject_unknown_case_keys(path: &std::path::Path) -> Result<(), String> {
    let bytes =
        std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let document: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("{} is not valid JSON: {error}", path.display()))?;
    let cases = document
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| format!("{} has no cases array", path.display()))?;
    for case in cases {
        let object = case
            .as_object()
            .ok_or_else(|| format!("{} holds a case that is not an object", path.display()))?;
        for key in object.keys() {
            if !CASE_KEYS.contains(&key.as_str()) {
                return Err(format!(
                    "{} holds a case with unknown expectation key {key:?}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

/// One declared scenario: the fixture case id it implements, the expectation
/// name the fixture must declare for it, and the runner comparing the two.
struct Scenario {
    id: &'static str,
    expect: &'static str,
    run: fn(&std::path::Path, &crate::cases::Case) -> Result<(), String>,
}

/// Fixture-authored expectations for a typed-record case.
///
/// Every member is optional so one shape covers all scenarios; a scenario
/// requires exactly the members it compares, so a deleted expectation fails
/// rather than weakening the case. Unknown members are refused.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Outcome {
    payload_digest_equal: Option<bool>,
    record_ids_differ: Option<bool>,
    full_digest_equal: Option<bool>,
    canonical_bytes_equal: Option<bool>,
    extension_retained: Option<bool>,
    schema_version: Option<u32>,
    predecessor_is_source: Option<bool>,
    lifecycle_preserved: Option<bool>,
    validity_distinct: Option<bool>,
}

fn outcome(case: &crate::cases::Case) -> Result<Outcome, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing its outcome", case.id))?;
    serde_json::from_value(value.clone()).map_err(|error| {
        format!(
            "fixture case {} has an invalid outcome expectation: {error}",
            case.id
        )
    })
}

fn required(flag: Option<bool>, name: &str, case: &crate::cases::Case) -> Result<bool, String> {
    flag.ok_or_else(|| format!("fixture case {} is missing {name}", case.id))
}

/// Compare a rejection with the case's declared error code and optional path.
fn rejects_with(
    case: &crate::cases::Case,
    diagnostics: &[mneme_core::Diagnostic],
) -> Result<(), String> {
    let code = case.error_code.as_deref().ok_or_else(|| {
        format!(
            "fixture case {} declares no errorCode for a rejection",
            case.id
        )
    })?;
    let has_match = diagnostics.iter().any(|diagnostic| {
        diagnostic.code.as_str() == code
            && case
                .error_path
                .as_ref()
                .is_none_or(|path| &diagnostic.path.to_string() == path)
    });
    if has_match {
        return Ok(());
    }
    match &case.error_path {
        Some(path) => Err(format!(
            "expected {code} at {path}, got {}",
            crate::suites::render(diagnostics)
        )),
        None => Err(format!(
            "expected {code}, got {}",
            crate::suites::render(diagnostics)
        )),
    }
}

/// The declared transport scenarios.
const TRANSPORT: &[Scenario] = &[
    Scenario {
        id: "symbol-survives-json",
        expect: "roundtrip",
        run: transport_roundtrip,
    },
    Scenario {
        id: "string-survives-json",
        expect: "roundtrip",
        run: transport_roundtrip,
    },
    Scenario {
        id: "large-integer-survives-json",
        expect: "roundtrip",
        run: transport_roundtrip,
    },
    Scenario {
        id: "exact-double-nan-payload-survives-json",
        expect: "roundtrip",
        run: transport_roundtrip,
    },
    Scenario {
        id: "negative-zero-survives-json",
        expect: "roundtrip",
        run: transport_roundtrip,
    },
    Scenario {
        id: "bytes-survive-json",
        expect: "roundtrip",
        run: transport_roundtrip,
    },
    Scenario {
        id: "record-tag-survives-json",
        expect: "roundtrip",
        run: transport_roundtrip,
    },
    Scenario {
        id: "set-survives-json",
        expect: "roundtrip",
        run: transport_roundtrip,
    },
    Scenario {
        id: "non-string-dictionary-keys-survive-json",
        expect: "roundtrip",
        run: transport_roundtrip,
    },
    Scenario {
        id: "unknown-valid-time-survives-json",
        expect: "roundtrip",
        run: transport_roundtrip,
    },
    Scenario {
        id: "document-envelope-roundtrips",
        expect: "document-roundtrip",
        run: transport_document_roundtrip,
    },
    Scenario {
        id: "leading-zero-integer-is-rejected",
        expect: "reject",
        run: transport_reject,
    },
    Scenario {
        id: "noncanonical-base64-is-rejected",
        expect: "reject",
        run: transport_reject,
    },
    Scenario {
        id: "unknown-tag-is-rejected",
        expect: "reject",
        run: transport_reject,
    },
    Scenario {
        id: "unversioned-document-is-rejected",
        expect: "document-reject",
        run: transport_document_reject,
    },
];

/// The declared schema scenarios.
const SCHEMA: &[Scenario] = &[
    Scenario {
        id: "complete-batch-keeps-assertion-proposed",
        expect: "valid",
        run: schema_valid,
    },
    Scenario {
        id: "unsupported-schema-version-is-field-addressed",
        expect: "invalid",
        run: schema_invalid,
    },
    Scenario {
        id: "unknown-record-kind-is-field-addressed",
        expect: "invalid",
        run: schema_invalid,
    },
    Scenario {
        id: "inverted-valid-time-is-rejected",
        expect: "invalid",
        run: schema_invalid,
    },
    Scenario {
        id: "reference-kind-mismatch-is-rejected",
        expect: "invalid",
        run: schema_invalid,
    },
    Scenario {
        id: "unresolved-local-reference-is-rejected",
        expect: "invalid",
        run: schema_invalid,
    },
];

/// The declared canonical-encoding scenarios.
const CANONICAL: &[Scenario] = &[
    Scenario {
        id: "dictionary-entry-order-does-not-change-bytes",
        expect: "same-canonical-bytes",
        run: canonical_bytes,
    },
    Scenario {
        id: "symbols-and-strings-have-distinct-bytes",
        expect: "different-canonical-bytes",
        run: canonical_bytes,
    },
    Scenario {
        id: "collection-order-does-not-change-full-digest",
        expect: "same-full-digest",
        run: canonical_full_digest,
    },
    Scenario {
        id: "equal-payloads-do-not-merge-identities",
        expect: "different-full-digest",
        run: canonical_full_digest,
    },
];

/// The declared identity scenarios.
const IDENTITY: &[Scenario] = &[
    Scenario {
        id: "equal-content-records-remain-distinct",
        expect: "distinct-identities",
        run: identity_distinct,
    },
    Scenario {
        id: "rename-preserves-identity-and-incoming-references",
        expect: "preserves-identity",
        run: identity_preserves,
    },
    Scenario {
        id: "missing-local-target-is-rejected",
        expect: "invalid",
        run: identity_invalid,
    },
];

/// The declared evolution scenarios.
const EVOLUTION: &[Scenario] = &[
    Scenario {
        id: "retained-extension-is-preserved",
        expect: "extension-retained",
        run: evolution_extension_retained,
    },
    Scenario {
        id: "older-editor-refuses-to-drop-extension",
        expect: "editor-refuses",
        run: evolution_editor_refuses,
    },
    Scenario {
        id: "migration-records-lineage-and-preserves-lifecycle",
        expect: "migration-succeeds",
        run: evolution_migration_succeeds,
    },
    Scenario {
        id: "migration-missing-target-field-commits-nothing",
        expect: "migration-fails",
        run: evolution_migration_fails,
    },
    Scenario {
        id: "migration-to-unregistered-version-is-refused",
        expect: "migration-fails",
        run: evolution_migration_fails,
    },
];

/// The declared time/scope scenarios.
const TIME: &[Scenario] = &[
    Scenario {
        id: "unknown-validity-is-not-the-epoch",
        expect: "unknown-validity-retained",
        run: time_unknown_validity,
    },
    Scenario {
        id: "unknown-and-always-valid-remain-distinct",
        expect: "distinct-validity",
        run: time_distinct_validity,
    },
    Scenario {
        id: "inverted-validity-is-field-addressed",
        expect: "invalid",
        run: time_invalid,
    },
];

fn transport_roundtrip(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let json = crate::suites::required(case.value.as_ref(), "value", case)?;
    let value = crate::suites::decode_tagged(json)?;
    if mneme_core::encode_value(&value) != *json {
        return Err(format!(
            "re-encoded tagged value differs from the fixture: {}",
            mneme_core::encode_value(&value)
        ));
    }
    let bytes = mneme_core::encode(&value);
    let decoded =
        mneme_core::decode_canonical(&bytes).map_err(|error| crate::suites::render(&[error]))?;
    if decoded != value {
        return Err("canonical binary roundtrip changed the value".to_owned());
    }
    Ok(())
}

fn transport_document_roundtrip(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let document = crate::suites::required(case.document.as_ref(), "document", case)?;
    let value = mneme_core::decode_document_value(document)
        .map_err(|diagnostic| crate::suites::render(&[diagnostic]))?;
    if mneme_core::encode_document(&value) != *document {
        return Err("document roundtrip changed the transport document".to_owned());
    }
    Ok(())
}

fn transport_reject(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let json = crate::suites::required(case.value.as_ref(), "value", case)?;
    match mneme_core::decode_value(json, &mneme_core::Path::root()) {
        Err(diagnostic) => rejects_with(case, std::slice::from_ref(&diagnostic)),
        Ok(value) => Err(format!(
            "decoder accepted a value the fixture requires it to reject: {}",
            value.to_text()
        )),
    }
}

fn transport_document_reject(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let document = crate::suites::required(case.document.as_ref(), "document", case)?;
    match mneme_core::decode_document_value(document) {
        Err(diagnostic) => rejects_with(case, std::slice::from_ref(&diagnostic)),
        Ok(value) => Err(format!(
            "document decoder accepted a document the fixture requires it to reject: {}",
            value.to_text()
        )),
    }
}

fn schema_valid(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let values = crate::suites::resolve_values(
        root,
        case.records.as_ref(),
        case.records_file.as_ref(),
        case.record_files.as_ref(),
        "records",
    )?;
    let batch = mneme_core::validate_batch(&values, &mneme_core::SchemaRegistry::v1(), None)
        .map_err(|diagnostics| {
            format!(
                "fixture requires a valid batch: {}",
                crate::suites::render(&diagnostics)
            )
        })?;
    let expectation = case
        .lifecycle
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing its lifecycle", case.id))?;
    let record = batch.records.get(expectation.index).ok_or_else(|| {
        format!(
            "lifecycle index {} is outside the {} validated records",
            expectation.index,
            batch.records.len()
        )
    })?;
    let lifecycle = record
        .assertion_lifecycle()
        .ok_or_else(|| format!("record {} is not an assertion", record.record_id))?;
    if lifecycle.symbol() != expectation.value {
        return Err(format!(
            "fixture expects lifecycle {}, production reports {}",
            expectation.value,
            lifecycle.symbol()
        ));
    }
    Ok(())
}

fn schema_invalid(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let values = crate::suites::resolve_values(
        root,
        case.records.as_ref(),
        case.records_file.as_ref(),
        case.record_files.as_ref(),
        "records",
    )?;
    match mneme_core::validate_batch(&values, &mneme_core::SchemaRegistry::v1(), None) {
        Ok(_) => Err("fixture requires the batch to be rejected".to_owned()),
        Err(diagnostics) => rejects_with(case, &diagnostics),
    }
}

fn canonical_bytes(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let outcome = outcome(case)?;
    let should_be_equal = required(outcome.canonical_bytes_equal, "canonicalBytesEqual", case)?;
    let left =
        crate::suites::resolve_value(root, case.left.as_ref(), case.left_file.as_ref(), "left")?;
    let right =
        crate::suites::resolve_value(root, case.right.as_ref(), case.right_file.as_ref(), "right")?;
    let is_equal = mneme_core::encode(&left) == mneme_core::encode(&right);
    if is_equal != should_be_equal {
        return Err(format!(
            "fixture expects canonicalBytesEqual {should_be_equal}, production reports {is_equal}"
        ));
    }
    Ok(())
}

fn canonical_full_digest(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let outcome = outcome(case)?;
    let left =
        crate::suites::resolve_envelope(root, case.left.as_ref(), case.left_file.as_ref(), "left")?;
    let right = crate::suites::resolve_envelope(
        root,
        case.right.as_ref(),
        case.right_file.as_ref(),
        "right",
    )?;
    mneme_core::validate_record_value(&left.to_value(), &mneme_core::SchemaRegistry::v1(), None)
        .map_err(|diagnostics| crate::suites::render(&diagnostics))?;
    mneme_core::validate_record_value(&right.to_value(), &mneme_core::SchemaRegistry::v1(), None)
        .map_err(|diagnostics| crate::suites::render(&diagnostics))?;
    if let Some(expected) = outcome.full_digest_equal {
        let is_equal = left.full_digest() == right.full_digest();
        if is_equal != expected {
            return Err(format!(
                "fixture expects fullDigestEqual {expected}, production reports {is_equal}"
            ));
        }
    }
    if let Some(expected) = outcome.payload_digest_equal {
        let is_equal = left.payload_digest() == right.payload_digest();
        if is_equal != expected {
            return Err(format!(
                "fixture expects payloadDigestEqual {expected}, production reports {is_equal}"
            ));
        }
    }
    if let Some(expected) = outcome.record_ids_differ {
        let is_different = left.record_id != right.record_id;
        if is_different != expected {
            return Err(format!(
                "fixture expects recordIdsDiffer {expected}, production reports {is_different}"
            ));
        }
    }
    if outcome.full_digest_equal.is_none()
        && outcome.payload_digest_equal.is_none()
        && outcome.record_ids_differ.is_none()
    {
        return Err(format!(
            "fixture case {} declares no digest expectation",
            case.id
        ));
    }
    Ok(())
}

fn identity_distinct(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let outcome = outcome(case)?;
    let left =
        crate::suites::resolve_envelope(root, case.left.as_ref(), case.left_file.as_ref(), "left")?;
    let right = crate::suites::resolve_envelope(
        root,
        case.right.as_ref(),
        case.right_file.as_ref(),
        "right",
    )?;
    if required(outcome.payload_digest_equal, "payloadDigestEqual", case)?
        && left.payload_digest() != right.payload_digest()
    {
        return Err("fixture declares equal payloads but the two inputs differ".to_owned());
    }
    if required(outcome.record_ids_differ, "recordIdsDiffer", case)?
        && left.record_id == right.record_id
    {
        return Err("distinct record identities collapsed into one".to_owned());
    }
    let should_be_equal = required(outcome.full_digest_equal, "fullDigestEqual", case)?;
    let is_equal = left.full_digest() == right.full_digest();
    if is_equal != should_be_equal {
        return Err(format!(
            "fixture expects fullDigestEqual {should_be_equal}, production reports {is_equal}"
        ));
    }
    Ok(())
}

/// Validate the before and after batches of a rename case as one replacement.
fn rename_batches(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(mneme_core::ValidatedBatch, mneme_core::ValidatedBatch), String> {
    let before_values = crate::suites::resolve_values(
        root,
        case.before.as_ref(),
        case.before_file.as_ref(),
        case.before_files.as_ref(),
        "before",
    )?;
    let prior = mneme_core::validate_batch(&before_values, &mneme_core::SchemaRegistry::v1(), None)
        .map_err(|diagnostics| crate::suites::render(&diagnostics))?;
    let after_values = crate::suites::resolve_values(
        root,
        case.after.as_ref(),
        case.after_file.as_ref(),
        case.after_files.as_ref(),
        "after",
    )?;
    let current = mneme_core::validate_batch(
        &after_values,
        &mneme_core::SchemaRegistry::v1(),
        Some(&prior.index),
    )
    .map_err(|diagnostics| {
        format!(
            "fixture requires the replacement batch to be valid: {}",
            crate::suites::render(&diagnostics)
        )
    })?;
    Ok((prior, current))
}

/// The record identity a rename case renames.
fn renamed_record_id(case: &crate::cases::Case) -> Result<mneme_core::RecordId, String> {
    let record_id = crate::suites::required(case.record.as_ref(), "record", case)?;
    record_id
        .as_str()
        .ok_or_else(|| format!("fixture case {} record must be a string", case.id))
        .and_then(|text| mneme_core::RecordId::from_hex(text).map_err(str::to_owned))
}

/// Check that the incoming relation still resolves to the renamed revision.
///
/// The relation in the before batch is an incoming reference to this identity.
/// It is not rebound by the rename, so the reference must still resolve to the
/// renamed revision: a rename that changed the identity would leave it dangling.
fn incoming_reference_survives(
    prior: &mneme_core::ValidatedBatch,
    current: &mneme_core::ValidatedBatch,
    record_id: &mneme_core::RecordId,
    renamed: &mneme_core::RecordEnvelope,
) -> Result<(), String> {
    let incoming = prior
        .records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Relation)
        .find(|record| {
            record.payload.get("from").is_some_and(|value| {
                mneme_core::Reference::from_value(value, &mneme_core::Path::root())
                    .ok()
                    .and_then(|reference| reference.target())
                    == Some(*record_id)
            })
        })
        .ok_or_else(|| {
            "the before batch holds no incoming reference to the renamed record".to_owned()
        })?;
    if current.index.get(&incoming.record_id).is_none() {
        return Err("the incoming relation lost its identity across the rename".to_owned());
    }
    let resolved = current
        .index
        .get(record_id)
        .ok_or_else(|| "the renamed record is missing from the replacement index".to_owned())?;
    if resolved.revision != renamed.revision_id {
        return Err("the incoming reference resolves to a stale revision".to_owned());
    }
    Ok(())
}

fn identity_preserves(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let outcome = outcome(case)?;
    let (prior, current) = rename_batches(root, case)?;
    let record_id = renamed_record_id(case)?;
    let previous = prior
        .records
        .iter()
        .find(|record| record.record_id == record_id)
        .ok_or_else(|| "the renamed record is absent from the before batch".to_owned())?;
    let renamed = current
        .records
        .iter()
        .find(|record| record.record_id == record_id)
        .ok_or_else(|| "the renamed record is absent from the after batch".to_owned())?;
    if renamed.kind != previous.kind {
        return Err("record kind changed across a rename".to_owned());
    }
    if required(outcome.predecessor_is_source, "predecessorIsSource", case)?
        && renamed.predecessor != Some(previous.revision_id)
    {
        return Err("renamed record does not name its previous revision".to_owned());
    }
    if renamed.revision_id == previous.revision_id {
        return Err("rename reused the previous immutable revision".to_owned());
    }
    if !current
        .index
        .knows_revision(&record_id, &renamed.revision_id)
    {
        return Err("the renamed revision is not addressable under its identity".to_owned());
    }
    incoming_reference_survives(&prior, &current, &record_id, renamed)
}

fn identity_invalid(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let values = crate::suites::resolve_values(
        root,
        case.records.as_ref(),
        case.records_file.as_ref(),
        case.record_files.as_ref(),
        "records",
    )?;
    match mneme_core::validate_batch(&values, &mneme_core::SchemaRegistry::v1(), None) {
        Ok(_) => Err("fixture requires the batch to be rejected".to_owned()),
        Err(diagnostics) => rejects_with(case, &diagnostics),
    }
}

fn evolution_extension_retained(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let outcome = outcome(case)?;
    let should_be_retained = required(outcome.extension_retained, "extensionRetained", case)?;
    let record = crate::suites::resolve_envelope(
        root,
        case.record.as_ref(),
        case.record_file.as_ref(),
        "record",
    )?;
    let extension = case
        .extension
        .as_deref()
        .ok_or_else(|| format!("fixture case {} is missing extension", case.id))?;
    let validated = mneme_core::validate_record_value(
        &record.to_value(),
        &mneme_core::SchemaRegistry::v1(),
        None,
    )
    .map_err(|diagnostics| crate::suites::render(&diagnostics))?;
    let is_retained = validated.payload.contains(extension);
    if should_be_retained != is_retained {
        return Err(format!(
            "fixture expects extensionRetained {}, production reports {is_retained}",
            should_be_retained
        ));
    }
    Ok(())
}

fn evolution_editor_refuses(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let record = crate::suites::resolve_envelope(
        root,
        case.record.as_ref(),
        case.record_file.as_ref(),
        "record",
    )?;
    let extension = case
        .extension
        .as_deref()
        .ok_or_else(|| format!("fixture case {} is missing extension", case.id))?;
    let supported = case
        .supported
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing supported", case.id))?;
    let view = mneme_core::editing::EditorView::new(
        record.kind,
        supported.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    let mut replacement = record.payload.clone();
    replacement.remove(extension);
    match view.replace_payload(&record, replacement) {
        Ok(_) => Err("the older editor silently dropped a retained extension".to_owned()),
        Err(diagnostics) => rejects_with(case, &diagnostics),
    }
}

fn target_revision(case: &crate::cases::Case) -> Result<mneme_core::RevisionId, String> {
    case.target_revision
        .as_deref()
        .ok_or_else(|| format!("fixture case {} is missing targetRevision", case.id))
        .and_then(|text| mneme_core::RevisionId::from_hex(text).map_err(str::to_owned))
}

fn next_recorded(record: &mneme_core::RecordEnvelope) -> mneme_core::RecordedTime {
    mneme_core::RecordedTime::new(
        mneme_core::Timestamp::from_nanos(record.recorded.at().nanos() + 1),
        record.recorded.revision_order() + 1,
    )
}

fn evolution_migration_succeeds(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let outcome = outcome(case)?;
    let record = crate::suites::resolve_envelope(
        root,
        case.record.as_ref(),
        case.record_file.as_ref(),
        "record",
    )?;
    mneme_core::validate_record_value(&record.to_value(), &mneme_core::SchemaRegistry::v1(), None)
        .map_err(|diagnostics| crate::suites::render(&diagnostics))?;
    let target_revision = target_revision(case)?;
    let recorded = next_recorded(&record);
    let registry = mneme_core::fixtures::synthetic_v2_registry();
    let migrated = mneme_core::fixtures::synthetic_v1_to_v2_migration()
        .execute(&registry, &record, target_revision, recorded)
        .map_err(|failure| failure.to_string())?;
    let expected_version = outcome
        .schema_version
        .ok_or_else(|| format!("fixture case {} is missing schemaVersion", case.id))?;
    if migrated.target.schema_version != expected_version {
        return Err(format!(
            "fixture expects schema version {expected_version}, production reports {}",
            migrated.target.schema_version
        ));
    }
    if required(outcome.predecessor_is_source, "predecessorIsSource", case)?
        && migrated.target.predecessor != Some(record.revision_id)
    {
        return Err("migration target does not name its source revision".to_owned());
    }
    mneme_core::validate_record_value(&migrated.target.to_value(), &registry, None)
        .map_err(|diagnostics| crate::suites::render(&diagnostics))?;
    if required(outcome.lifecycle_preserved, "lifecyclePreserved", case)?
        && migrated.target.assertion_lifecycle() != record.assertion_lifecycle()
    {
        return Err("migration changed the assertion lifecycle".to_owned());
    }
    Ok(())
}

fn evolution_migration_fails(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let record = crate::suites::resolve_envelope(
        root,
        case.record.as_ref(),
        case.record_file.as_ref(),
        "record",
    )?;
    let target_revision = target_revision(case)?;
    let recorded = next_recorded(&record);
    let registry = mneme_core::fixtures::synthetic_v2_registry();
    let migration = mneme_core::upgrade::Migration::new(
        "fixture-migration",
        1,
        case.target_version,
        |payload: &mneme_core::Payload| Ok(payload.clone()),
    );
    match migration.execute(&registry, &record, target_revision, recorded) {
        Ok(_) => Err("fixture requires the migration to fail".to_owned()),
        Err(failure) => {
            rejects_with(case, &failure.diagnostics)?;
            if failure.source_revision != record.revision_id {
                return Err("migration failure does not identify the source revision".to_owned());
            }
            Ok(())
        }
    }
}

fn time_unknown_validity(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let json = crate::suites::required(case.value.as_ref(), "value", case)?;
    let value = crate::suites::decode_tagged(json)?;
    let valid_time = mneme_core::ValidTime::from_value(&value, &mneme_core::Path::root())
        .map_err(|diagnostic| crate::suites::render(&[diagnostic]))?;
    if valid_time != mneme_core::ValidTime::Unknown {
        return Err("unknown validity did not decode as unknown".to_owned());
    }
    if mneme_core::encode_value(&value) != *json {
        return Err("unknown validity did not roundtrip losslessly".to_owned());
    }
    Ok(())
}

fn time_distinct_validity(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let outcome = outcome(case)?;
    let should_be_distinct = required(outcome.validity_distinct, "validityDistinct", case)?;
    let left =
        crate::suites::resolve_value(root, case.left.as_ref(), case.left_file.as_ref(), "left")?;
    let right =
        crate::suites::resolve_value(root, case.right.as_ref(), case.right_file.as_ref(), "right")?;
    let left_time = mneme_core::ValidTime::from_value(&left, &mneme_core::Path::root())
        .map_err(|diagnostic| crate::suites::render(&[diagnostic]))?;
    let right_time = mneme_core::ValidTime::from_value(&right, &mneme_core::Path::root())
        .map_err(|diagnostic| crate::suites::render(&[diagnostic]))?;
    let is_distinct = left_time != right_time;
    if is_distinct != should_be_distinct {
        return Err(format!(
            "fixture expects validityDistinct {should_be_distinct}, production reports {is_distinct}"
        ));
    }
    Ok(())
}

fn time_invalid(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let value =
        crate::suites::resolve_value(root, case.value.as_ref(), case.value_file.as_ref(), "value")?;
    match mneme_core::validate_batch(&[value], &mneme_core::SchemaRegistry::v1(), None) {
        Ok(_) => Err("fixture requires the record batch to be rejected".to_owned()),
        Err(diagnostics) => rejects_with(case, &diagnostics),
    }
}

fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
    suite: &str,
    capability: &str,
    scenarios: &[Scenario],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for fixture in fixtures {
        reject_unknown_case_keys(&fixture.path).map_err(|message| {
            crate::HarnessError::Fixture {
                path: fixture.path.clone(),
                message,
            }
        })?;
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len() + scenarios.len());
        for case in cases {
            let Some(scenario) = scenarios.iter().find(|scenario| scenario.id == case.id) else {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!("no scenario is declared for case id {:?}", case.id),
                ));
                continue;
            };
            if case.expect != scenario.expect {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!(
                        "fixture declares expectation {:?} but this case implements {:?}",
                        case.expect, scenario.expect
                    ),
                ));
                continue;
            }
            seen.insert(scenario.id);
            outcomes.push(crate::suites::finish(&case, (scenario.run)(root, &case)));
        }
    }
    // One failure row per declared scenario at most: reserve before the loop so
    // the collection cannot grow past the declared scenario count.
    outcomes.reserve(scenarios.len());
    for scenario in scenarios {
        if !seen.contains(scenario.id) {
            outcomes.push(crate::summary::CaseOutcome::failed(
                scenario.id,
                "no fixture case implements this declared scenario".to_owned(),
            ));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}

/// Schema and transport fixtures.
pub fn transport(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "typed-records/transport",
        "typed-records",
        TRANSPORT,
    )
}

/// Record schema fixtures.
pub fn schema(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "typed-records/schema",
        "typed-records",
        SCHEMA,
    )
}

/// Stable identity fixtures.
pub fn identity(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "typed-records/identity",
        "typed-records",
        IDENTITY,
    )
}

/// Canonical encoding and digest fixtures.
pub fn canonical(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "typed-records/canonical",
        "typed-records",
        CANONICAL,
    )
}

/// Schema evolution fixtures.
pub fn evolution(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "typed-records/evolution",
        "typed-records",
        EVOLUTION,
    )
}

/// Time and scope fixtures.
pub fn time(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures, "typed-records/time", "typed-records", TIME)
}

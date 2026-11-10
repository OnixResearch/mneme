//! Suites for the `typed-records` capability.
//!
//! These suites cover schema envelopes, stable identity, tagged transport,
//! canonical content identity, explicit time/scope primitives, and schema
//! evolution. Each case records a concrete pass or a failure with a diagnostic;
//! a missing fixture or runner is reported as unimplemented, never as success.

use std::path::Path;

use mneme_core::editing::EditorView;
use mneme_core::{
    SchemaRegistry, ValidTime, decode_document_value, decode_value, encode, encode_document,
    encode_value, fixtures, validate_batch, validate_record_value,
};
use serde_json::Value as Json;

use crate::HarnessError;
use crate::fixture::{Case, ResolvedFixture};
use crate::report::SuiteOutcome;
use crate::suites::{
    decode_tagged, finish, load_cases, matches_expected, render, required, resolve_envelope,
    resolve_value, resolve_values,
};

fn load_and_run(
    root: &Path,
    fixtures: &[ResolvedFixture],
    suite: &str,
    capability: &str,
    run: fn(&Path, &Case) -> Result<(), String>,
) -> Result<SuiteOutcome, HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in load_cases(&fixture.path, &fixture.entry.suite)? {
            outcomes.push(finish(&case, run(root, &case)));
        }
    }
    Ok(SuiteOutcome::from_cases(suite, capability, outcomes))
}

/// Schema and transport fixtures.
pub fn transport(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "typed-records/transport",
        "typed-records",
        run_transport,
    )
}

fn run_transport(_root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "roundtrip" => {
            let json = required(case.value.as_ref(), "value", case)?;
            let value = decode_tagged(json)?;
            if encode_value(&value) != *json {
                return Err(format!(
                    "re-encoded tagged value differs: {}",
                    encode_value(&value)
                ));
            }
            let bytes = encode(&value);
            let decoded = mneme_core::decode_canonical(&bytes).map_err(|error| render(&[error]))?;
            if decoded != value {
                return Err("canonical binary roundtrip changed the value".to_owned());
            }
            Ok(())
        }
        "reject" => {
            let json = required(case.value.as_ref(), "value", case)?;
            match decode_value(json, &mneme_core::Path::root()) {
                Err(diagnostic) if matches_expected(std::slice::from_ref(&diagnostic), case) => {
                    Ok(())
                }
                Err(diagnostic) => Err(format!(
                    "expected an error matching this case, got {}",
                    render(&[diagnostic])
                )),
                Ok(value) => Err(format!(
                    "decoder accepted a value that must be rejected: {}",
                    value.to_text()
                )),
            }
        }
        "document-roundtrip" => {
            let document = required(case.document.as_ref(), "document", case)?;
            let value =
                decode_document_value(document).map_err(|diagnostic| render(&[diagnostic]))?;
            if encode_document(&value) != *document {
                return Err("document roundtrip changed the transport document".to_owned());
            }
            Ok(())
        }
        "document-reject" => {
            let document = required(case.document.as_ref(), "document", case)?;
            match decode_document_value(document) {
                Err(diagnostic) if matches_expected(std::slice::from_ref(&diagnostic), case) => {
                    Ok(())
                }
                Err(diagnostic) => Err(format!(
                    "expected an error matching this case, got {}",
                    render(&[diagnostic])
                )),
                Ok(value) => Err(format!(
                    "document decoder accepted an invalid document for value {}",
                    value.to_text()
                )),
            }
        }
        other => Err(format!("unknown transport expectation {other:?}")),
    }
}

/// Record schema fixtures.
pub fn schema(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "typed-records/schema",
        "typed-records",
        run_schema,
    )
}

fn run_schema(root: &Path, case: &Case) -> Result<(), String> {
    let values = resolve_values(
        root,
        case.records.as_ref(),
        case.records_file.as_ref(),
        case.record_files.as_ref(),
        "records",
    )?;
    let registry = SchemaRegistry::v1();
    match case.expect.as_str() {
        "valid" => {
            let batch = validate_batch(&values, &registry, None).map_err(|diagnostics| {
                format!("expected a valid batch: {}", render(&diagnostics))
            })?;
            if let Some(expectation) = &case.lifecycle {
                let record = batch.records.get(expectation.index).ok_or_else(|| {
                    format!(
                        "lifecycle expectation index {} is outside the {} validated records",
                        expectation.index,
                        batch.records.len()
                    )
                })?;
                let actual = record.assertion_lifecycle().ok_or_else(|| {
                    format!(
                        "record {} is not an assertion with a lifecycle",
                        record.record_id
                    )
                })?;
                if actual.symbol() != expectation.value {
                    return Err(format!(
                        "expected lifecycle {}, found {}",
                        expectation.value,
                        actual.symbol()
                    ));
                }
            }
            Ok(())
        }
        "invalid" => match validate_batch(&values, &registry, None) {
            Ok(_) => Err("expected the batch to be rejected".to_owned()),
            Err(diagnostics) if matches_expected(&diagnostics, case) => Ok(()),
            Err(diagnostics) => Err(format!(
                "expected an error matching this case, got {}",
                render(&diagnostics)
            )),
        },
        other => Err(format!("unknown schema expectation {other:?}")),
    }
}

/// Stable identity fixtures.
pub fn identity(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "typed-records/identity",
        "typed-records",
        run_identity,
    )
}

fn run_identity(root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "distinct-identities" => {
            let left = resolve_envelope(root, case.left.as_ref(), case.left_file.as_ref(), "left")?;
            let right =
                resolve_envelope(root, case.right.as_ref(), case.right_file.as_ref(), "right")?;
            if left.payload_digest() != right.payload_digest() {
                return Err("fixture is invalid: the two payloads must be equal".to_owned());
            }
            if left.record_id == right.record_id {
                return Err("equal payloads were merged into one record identity".to_owned());
            }
            if left.full_digest() == right.full_digest() {
                return Err("distinct record identities produced the same full digest".to_owned());
            }
            Ok(())
        }
        "preserves-identity" => {
            let before_values = resolve_values(
                root,
                case.before.as_ref(),
                case.before_file.as_ref(),
                case.before_files.as_ref(),
                "before",
            )?;
            let prior = validate_batch(&before_values, &SchemaRegistry::v1(), None)
                .map_err(|diagnostics| render(&diagnostics))?;
            let after_values = resolve_values(
                root,
                case.after.as_ref(),
                case.after_file.as_ref(),
                case.after_files.as_ref(),
                "after",
            )?;
            let current = validate_batch(&after_values, &SchemaRegistry::v1(), Some(&prior.index))
                .map_err(|diagnostics| {
                    format!("replacement batch is invalid: {}", render(&diagnostics))
                })?;
            let record_id = mneme_core::RecordId::from_hex(
                case.record
                    .as_ref()
                    .and_then(Json::as_str)
                    .ok_or_else(|| "record id is missing".to_owned())?,
            )
            .map_err(str::to_owned)?;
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
            if renamed.predecessor != Some(previous.revision_id) {
                return Err("renamed record does not name its previous revision".to_owned());
            }
            if renamed.revision_id == previous.revision_id {
                return Err("rename reused the previous immutable revision".to_owned());
            }
            Ok(())
        }
        "invalid" => {
            let values = resolve_values(
                root,
                case.records.as_ref(),
                case.records_file.as_ref(),
                case.record_files.as_ref(),
                "records",
            )?;
            match validate_batch(&values, &SchemaRegistry::v1(), None) {
                Ok(_) => Err("expected the batch to be rejected".to_owned()),
                Err(diagnostics) if matches_expected(&diagnostics, case) => Ok(()),
                Err(diagnostics) => Err(format!(
                    "expected an error matching this case, got {}",
                    render(&diagnostics)
                )),
            }
        }
        other => Err(format!("unknown identity expectation {other:?}")),
    }
}

/// Canonical encoding and digest fixtures.
pub fn canonical(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "typed-records/canonical",
        "typed-records",
        run_canonical,
    )
}

fn run_canonical(root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "same-canonical-bytes" | "different-canonical-bytes" => {
            let left = resolve_value(root, case.left.as_ref(), case.left_file.as_ref(), "left")?;
            let right =
                resolve_value(root, case.right.as_ref(), case.right_file.as_ref(), "right")?;
            let equal = encode(&left) == encode(&right);
            if case.expect == "same-canonical-bytes" && !equal {
                return Err("equivalent values produced different canonical bytes".to_owned());
            }
            if case.expect == "different-canonical-bytes" && equal {
                return Err("distinct values produced identical canonical bytes".to_owned());
            }
            Ok(())
        }
        "same-full-digest" | "different-full-digest" => {
            let left = resolve_envelope(root, case.left.as_ref(), case.left_file.as_ref(), "left")?;
            let right =
                resolve_envelope(root, case.right.as_ref(), case.right_file.as_ref(), "right")?;
            validate_record_value(&left.to_value(), &SchemaRegistry::v1(), None)
                .map_err(|diagnostics| render(&diagnostics))?;
            validate_record_value(&right.to_value(), &SchemaRegistry::v1(), None)
                .map_err(|diagnostics| render(&diagnostics))?;
            let equal = left.full_digest() == right.full_digest();
            if case.expect == "same-full-digest" && !equal {
                return Err("equivalent full records produced different digests".to_owned());
            }
            if case.expect == "different-full-digest" && equal {
                return Err("distinct full records produced the same digest".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown canonical expectation {other:?}")),
    }
}

/// Schema evolution fixtures.
pub fn evolution(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "typed-records/evolution",
        "typed-records",
        run_evolution,
    )
}

fn run_evolution(root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "extension-retained" => {
            let record = resolve_envelope(
                root,
                case.record.as_ref(),
                case.record_file.as_ref(),
                "record",
            )?;
            let extension = case
                .extension
                .as_deref()
                .ok_or_else(|| "extension field name is missing".to_owned())?;
            let validated = validate_record_value(&record.to_value(), &SchemaRegistry::v1(), None)
                .map_err(|diagnostics| render(&diagnostics))?;
            if !validated.payload.contains(extension) {
                return Err(format!(
                    "extension {extension} was dropped during validation"
                ));
            }
            Ok(())
        }
        "editor-refuses" => {
            let record = resolve_envelope(
                root,
                case.record.as_ref(),
                case.record_file.as_ref(),
                "record",
            )?;
            let extension = case
                .extension
                .as_deref()
                .ok_or_else(|| "extension field name is missing".to_owned())?;
            let supported = case
                .supported
                .as_ref()
                .ok_or_else(|| "supported field list is missing".to_owned())?;
            let view = EditorView::new(
                record.kind,
                supported.iter().map(String::as_str).collect::<Vec<_>>(),
            );
            let mut replacement = record.payload.clone();
            replacement.remove(extension);
            match view.replace_payload(&record, replacement) {
                Ok(_) => Err("the older editor silently dropped a retained extension".to_owned()),
                Err(diagnostics) if matches_expected(&diagnostics, case) => Ok(()),
                Err(diagnostics) => Err(format!(
                    "expected an editor refusal matching this case, got {}",
                    render(&diagnostics)
                )),
            }
        }
        "migration-succeeds" => {
            let record = resolve_envelope(
                root,
                case.record.as_ref(),
                case.record_file.as_ref(),
                "record",
            )?;
            validate_record_value(&record.to_value(), &SchemaRegistry::v1(), None)
                .map_err(|diagnostics| render(&diagnostics))?;
            let target_revision = target_revision(case)?;
            let recorded = next_recorded(&record);
            let registry = fixtures::synthetic_v2_registry();
            let outcome = fixtures::synthetic_v1_to_v2_migration()
                .execute(&registry, &record, target_revision, recorded)
                .map_err(|failure| failure.to_string())?;
            if outcome.target.schema_version != 2 {
                return Err("migration did not produce version 2".to_owned());
            }
            if outcome.target.predecessor != Some(record.revision_id) {
                return Err("migration target does not name its source revision".to_owned());
            }
            validate_record_value(&outcome.target.to_value(), &registry, None)
                .map_err(|diagnostics| render(&diagnostics))?;
            if outcome.target.assertion_lifecycle() != record.assertion_lifecycle() {
                return Err("migration changed the assertion lifecycle".to_owned());
            }
            Ok(())
        }
        "migration-fails" => {
            let record = resolve_envelope(
                root,
                case.record.as_ref(),
                case.record_file.as_ref(),
                "record",
            )?;
            let target_revision = target_revision(case)?;
            let recorded = next_recorded(&record);
            let registry = fixtures::synthetic_v2_registry();
            let migration = mneme_core::migration::Migration::new(
                "fixture-migration",
                1,
                case.target_version,
                |payload: &mneme_core::Payload| Ok(payload.clone()),
            );
            match migration.execute(&registry, &record, target_revision, recorded) {
                Ok(_) => Err("expected the migration to fail".to_owned()),
                Err(failure) if matches_expected(&failure.diagnostics, case) => {
                    if failure.source_revision != record.revision_id {
                        return Err("failure does not identify the source revision".to_owned());
                    }
                    Ok(())
                }
                Err(failure) => Err(format!(
                    "expected a migration failure matching this case, got {}",
                    failure
                )),
            }
        }
        other => Err(format!("unknown evolution expectation {other:?}")),
    }
}

fn target_revision(case: &Case) -> Result<mneme_core::RevisionId, String> {
    case.target_revision
        .as_deref()
        .ok_or_else(|| "target revision is missing".to_owned())
        .and_then(|text| mneme_core::RevisionId::from_hex(text).map_err(str::to_owned))
}

fn next_recorded(record: &mneme_core::RecordEnvelope) -> mneme_core::RecordedTime {
    mneme_core::RecordedTime::new(
        mneme_core::Timestamp::from_nanos(record.recorded.at().nanos() + 1),
        record.recorded.revision_order() + 1,
    )
}

/// Time and scope fixtures.
pub fn time(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "typed-records/time",
        "typed-records",
        run_time,
    )
}

fn run_time(root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "unknown-validity-retained" => {
            let json = required(case.value.as_ref(), "value", case)?;
            let value = decode_tagged(json)?;
            let valid_time = ValidTime::from_value(&value, &mneme_core::Path::root())
                .map_err(|diagnostic| render(&[diagnostic]))?;
            if valid_time != ValidTime::Unknown {
                return Err("unknown validity did not decode as unknown".to_owned());
            }
            if encode_value(&value) != *json {
                return Err("unknown validity did not roundtrip losslessly".to_owned());
            }
            Ok(())
        }
        "distinct-validity" => {
            let left = resolve_value(root, case.left.as_ref(), case.left_file.as_ref(), "left")?;
            let right =
                resolve_value(root, case.right.as_ref(), case.right_file.as_ref(), "right")?;
            let left_time = ValidTime::from_value(&left, &mneme_core::Path::root())
                .map_err(|diagnostic| render(&[diagnostic]))?;
            let right_time = ValidTime::from_value(&right, &mneme_core::Path::root())
                .map_err(|diagnostic| render(&[diagnostic]))?;
            if left_time == right_time {
                return Err("two distinct validity states collapsed into one".to_owned());
            }
            Ok(())
        }
        "invalid" => {
            let value =
                resolve_value(root, case.value.as_ref(), case.value_file.as_ref(), "value")?;
            match validate_batch(&[value], &SchemaRegistry::v1(), None) {
                Ok(_) => Err("expected the record batch to be rejected".to_owned()),
                Err(diagnostics) if matches_expected(&diagnostics, case) => Ok(()),
                Err(diagnostics) => Err(format!(
                    "expected an error matching this case, got {}",
                    render(&diagnostics)
                )),
            }
        }
        other => Err(format!("unknown time expectation {other:?}")),
    }
}

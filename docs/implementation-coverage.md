# Implementation coverage

Status: 2026-11-10. Coverage is recorded capability by capability. A row names
the requirement or scenario, the implementation that owns it, and executable
evidence with its current result. "Not implemented" is a real result: the
acceptance harness reports those capabilities as unimplemented and strict
acceptance fails. This file is not a completion claim.

## Typed records (`add-preserves-record-model`)

Archived 2026-11-10 as
`openspec/changes/archive/2026-11-10-add-preserves-record-model`; the
implemented baseline is [`openspec/specs/typed-records/spec.md`](../openspec/specs/typed-records/spec.md).
Implemented in `crates/mneme-core` (envelope, schema, value, binary,
tagged_json, ids, time, scope, reference, digest, adapter, editing, migration)
with evaluation suites in `crates/mneme-eval` and CLI paths in
`crates/mneme-cli`.

### Requirement: Versioned durable record envelopes

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Every durable record names schema version, kind, record ID, immutable revision, scope, and typed payload; unsupported interpretations are refused; storage does not promote lifecycle | `envelope::RecordEnvelope`, `schema::SchemaRegistry`, `schema::RecordKind` | `envelope::tests::valid_batch_resolves_references_and_keeps_proposed_lifecycle`; evaluation `typed-records/schema` case `complete-batch-keeps-assertion-proposed` | passed |
| Scenario: proposed record is stored without becoming accepted belief | `envelope::RecordEnvelope::assertion_lifecycle`; validation is pure | `envelope::tests::accepted_lifecycle_is_preserved_but_never_inferred`; `fixtures::tests::proposed_and_accepted_differ_only_in_explicit_lifecycle_and_lineage`; CLI `record digest` test asserts `lifecycle: proposed` | passed |
| Scenario: unknown schema version is encountered | `envelope::validate_record` (schema-version lookup) | `envelope::tests::unknown_schema_version_is_refused_at_the_version_field`; evaluation `unsupported-schema-version-is-field-addressed`; CLI test checks `$[0].schema-version` and exit 2 | passed |
| Unknown record kinds are field-addressed | `schema::RecordKind::from_value` | `envelope::tests::unknown_kind_is_refused_at_the_kind_field`; evaluation `unknown-record-kind-is-field-addressed` | passed |

### Requirement: Stable identity and explicit references

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Record IDs are independent of path, name, and content; references name target, kind and optional revision | `ids`; `reference::Reference`, `SnapshotIndex` | `ids::tests::identifier_roundtrips_through_preserves`; `reference::tests::all_reference_forms_roundtrip`; digest scenario below | passed |
| Local unresolved or mismatched references fail unless the schema permits a typed state | `schema::validate_field`; `reference::Reference::validate` | `reference::tests::local_reference_requires_a_present_target_of_the_declared_kind`; evaluation `unresolved-local-reference-is-rejected`, `reference-kind-mismatch-is-rejected` | passed |
| Scenario: document move preserves identity | `reference`; workspace fixture scenario | `tests/scenarios.rs::document_move_preserves_identity_and_incoming_references`; evaluation `rename-preserves-identity-and-incoming-references`, `equal-content-records-remain-distinct` | passed |

### Requirement: Typed value fidelity

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Preserves kinds and equality distinctions survive parsing and serialization; no coercion or truncation | `value::Value` total order; `binary`; `tagged_json` | `value::tests::*`; `binary::tests::roundtrips_every_kind`; `tagged_json::tests::rich_values_survive_the_json_boundary`; evaluation `typed-records/transport` | passed |
| Durable records exclude live embedded objects | `envelope::RecordEnvelope::from_value` | `envelope::tests::embedded_values_are_refused_in_durable_records` | passed |
| Scenario: an adapter cannot represent a large integer | `adapter::project_value`, `AdapterCapabilities` | `adapter::tests::large_integers_fail_explicitly_without_coercion`; `adapter::tests::unsupported_kinds_fail_without_partial_output` | passed |

### Requirement: Authoritative metadata is ordinary data

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Identity, provenance, lifecycle, scope, and references are ordinary payload/envelope fields, never annotations | `envelope`; annotation-free `binary` profile | `binary::tests::skips_annotations`; evaluation `typed-records/schema` lifecycle check | passed |
| Scenario: annotation stripping leaves semantics unchanged | `binary::decode` skips annotation representations; encoder omits them | `tests/scenarios.rs::annotation_omitting_codec_preserves_authoritative_fields` compares decoded value, lifecycle, identity and full digest | passed |

### Requirement: Canonical content identity

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Digests name algorithm, encoding profile and boundary; canonical encoding is order-independent; raw source bytes hash separately | `digest::ContentDigest`; `binary::encode` | `digest::tests::*`; `tests/scenarios.rs::raw_source_digest_is_separate_from_semantic_payload_digest` | passed |
| Scenario: equivalent unordered collections have equal digests | `binary::encode` canonical ordering | `digest::tests::equivalent_unordered_collections_have_equal_digests`; evaluation `collection-order-does-not-change-full-digest` | passed |
| Scenario: authoritative provenance changes | `ContentDigest::of_full_record` / `of_payload` | `envelope::tests::full_record_digest_covers_identity_and_provenance`; `envelope::tests::provenance_changes_alter_the_digest_while_the_claim_text_stays_equal`; evaluation `equal-payloads-do-not-merge-identities` | passed |

### Requirement: Explicit lossless JSON interchange

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Versioned, type-tagged JSON roundtrips symbols, strings, large integers, exact floats, bytes, records, sets and non-string dictionary keys; malformed or unsupported payloads fail before mutation | `tagged_json`; `cli transport` | `tagged_json::tests::rich_values_survive_the_json_boundary`; evaluation `typed-records/transport`; CLI `transport_encode_decode_and_check_roundtrip` | passed |
| Scenario: rich values cross a JSON-only boundary | `tagged_json::encode_document` / `decode_document` | `tagged_json::tests::user_data_cannot_impersonate_codec_control_members`; transport reject cases (`invalid-integer-text`, `invalid-base64`, `unsupported-value-kind`, unversioned document) | passed |

### Requirement: Safe schema evolution

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Declared compatible unknown fields are retained; an editor that cannot preserve one refuses instead of discarding | `schema::ExtensionPolicy::Retain`; `editing::EditorView` | `envelope::tests::extension_fields_are_retained_by_version_one`; `editing::tests::older_editor_refuses_to_drop_an_extension`, `editing::tests::editor_that_preserves_the_extension_roundtrips_it`; evaluation `retained-extension-is-preserved`, `older-editor-refuses-to-drop-extension` | passed |
| Migrations are explicit, versioned, validated and lineage-preserving; failure leaves the source readable | `migration::Migration`; `schema::RecordSchema::synthetic_v2` (fixtures only) | `migration::tests::successful_migration_records_lineage_and_leaves_source_intact`, `migration::tests::failing_transformation_leaves_source_and_reports_identity`, `migration::tests::target_validation_failure_commits_nothing`; evaluation `migration-records-lineage-and-preserves-lifecycle`, `migration-missing-target-field-commits-nothing`, `migration-to-unregistered-version-is-refused` | passed |
| Shared codec/domain fixtures separate proposed from accepted assertions without fabricating runtime modules | `mneme_core::fixtures` | `fixtures::tests::fixture_batch_validates_and_keeps_the_assertion_proposed`, `fixtures::tests::proposed_and_accepted_differ_only_in_explicit_lifecycle_and_lineage`, `fixtures::tests::synthetic_migration_fixture_produces_a_valid_version_two_record` | passed |

### Requirement: Explicit temporal and scope primitives

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Valid and recorded time are distinct; unknown/open bounds remain explicit; invalid intervals are rejected; a scope alone is not authorization | `time::ValidTime`, `RecordedTime`; `scope::ScopeId` | `time::tests::valid_time_states_remain_distinct`, `time::tests::recorded_time_keeps_wall_clock_and_order_separate`, `time::tests::invalid_interval_is_rejected_at_its_field_path`; `scope::tests::*`; `tests/scenarios.rs::future_valid_time_remains_distinct_from_unknown` | passed |
| Scenario: unknown validity is retained | `ValidTime::Unknown` | `time::tests::parses_and_formats_rfc3339`; evaluation `unknown-validity-is-not-the-epoch`, `unknown-and-always-valid-remain-distinct` | passed |
| Scenario: invalid temporal interval is rejected | `ValidTime::validate` | evaluation `inverted-valid-time-is-rejected`, `inverted-validity-is-field-addressed` | passed |
| Scope does not grant access | `scope` documentation and type boundary; no read API exists yet | No authorization read path exists to exercise; the observable check activates with the recall/API capability. Recorded as an open obligation, not a pass. | not yet exercisable |

## Memory evaluation scaffold (`add-memory-evaluation`)

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Versioned fixture/report schemas; passed, failed, skipped, and unimplemented are distinct; absent adapters are not passes | `mneme-eval::{fixture, report}`, `run` | `crates/mneme-eval/tests/harness.rs` (missing runner, failed/skipped cases, missing fixtures) | passed for the scaffold |
| Existing cores assessed before duplication | [implementation decisions](implementation-decisions.md#reuse-assessment) | Written assessment; no memory-ir source access or compatibility claim | passed for this capability's assessment task |
| Additional versioned backend-adapter descriptor | Not yet implemented | Required by the workspace adapter phase; acceptance reports `evaluation/harness` unimplemented | not implemented |
| Independently authored synthetic histories with expected evidence and unknown/unscored labels | Partially: fixture support records carry exact IDs, scopes, time and provenance; expected-evidence labels and unscored labels are not implemented | Future evidence/retrieval suites | not implemented |
| Extraction/retrieval/reading separation, baselines, lifecycle adversaries, task outcomes, budgets, external benchmark provenance | Not implemented | Required suites in `acceptance/required-capabilities.json` report unimplemented | not implemented |

## Capabilities not yet implemented

The remaining capabilities are not mapped scenario by scenario because no
implementation or executable acceptance evidence exists for them. Their required
suites are listed in [`acceptance/required-capabilities.json`](../acceptance/required-capabilities.json)
and the harness reports each as `unimplemented`, which makes strict acceptance
fail. This explicitly does not claim partial coverage by count.

| Change | Capability | Required suites | Status |
| --- | --- | --- | --- |
| add-canonical-workspace | workspace-transactions | `workspace/commit`, `workspace/idempotency`, `workspace/recovery`, `workspace/publication`, `workspace/barriers` | unimplemented |
| add-evidence-memory | evidence-memory | `evidence/sources`, `evidence/lifecycle`, `evidence/time`, `evidence/support`, `evidence/explanation` | unimplemented |
| add-retention-and-retraction | memory-retention | `retention/pruning`, `retention/retraction`, `retention/forget`, `retention/replay` | unimplemented |
| add-datalog-views | datalog-views | `datalog/rules`, `datalog/completeness`, `datalog/limits` | unimplemented |
| add-hybrid-recall | memory-retrieval | `recall/lexical`, `recall/fusion`, `recall/budget`, `recall/scope` | unimplemented |
| add-memory-consolidation | memory-consolidation | `consolidation/summary`, `consolidation/promotion`, `consolidation/invalidation` | unimplemented |
| add-prolog-reasoning | prolog-reasoning | `prolog/bounds`, `prolog/cancellation`, `prolog/proposals` | unimplemented |
| add-asciidoc-documents | document-authoring | `documents/import`, `documents/anchors`, `documents/preview`, `documents/conflicts` | unimplemented |
| add-agent-memory-api | agent-memory-api | `api/cli`, `api/mcp`, `api/errors` | unimplemented |
| add-workspace-ui | workspace-interface | `ui/snapshot`, `ui/edit`, `ui/evidence`, `ui/render` | unimplemented |
| add-memory-evaluation | memory-evaluation | `evaluation/harness`, `evaluation/baselines`, `evaluation/reporting` | scaffold only |

## Verification log (2026-11-10)

| Command | Observed result |
| --- | --- |
| `cargo fmt --all -- --check` | passed |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | passed |
| `cargo test --workspace --all-targets --all-features` | passed: 94 tests across core unit, core scenarios, evaluation unit/harness, CLI unit/subprocess |
| `just acceptance-dev` | typed-records: passed (36 cases across six suites); all other capabilities: unimplemented; report written to `target/acceptance/report.json`; exit 0 by explicit development flag |
| `just acceptance` (strict) | exit 1: typed-records suites passed, required capabilities without runners remain unimplemented. Failing here is the intended honest state until the remaining capabilities exist. |
| `nix build --no-link .#default` | passed; built `mneme-0.1.0` with the release binary. Invoked with `--option min-free 0 --option max-free 0 --option auto-optimise-store false` because this host's Nix `min-free` is 100 GiB, which otherwise deadlocks auto-GC before any build starts. The configured remote builder produced the output. |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, `rust-format`, and `rust-checks` (locked Clippy plus the 94-test workspace run inside the Nix build). Same auto-GC overrides and remote-builder note as above. |

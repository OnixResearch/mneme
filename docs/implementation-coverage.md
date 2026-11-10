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

## Workspace transactions (`add-canonical-workspace`)

Archived 2026-11-10 as
`openspec/changes/archive/2026-11-10-add-canonical-workspace`; the implemented
baseline is [`openspec/specs/workspace-transactions/spec.md`](../openspec/specs/workspace-transactions/spec.md).
Implemented in `crates/mneme-store` (SQLite ledger, manifest, content-addressed
blobs, coordinator, publication, recovery, projection registry) with workspace
suites in `crates/mneme-eval` and `mneme workspace` CLI commands.

### Requirement: Complete immutable committed revisions

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| A revision identifies record revisions, source bindings, payload hashes, becomes visible only when required blobs exist, and reads resolve from one pinned revision | `workspace::Manifest`, `Workspace::commit`, `Workspace::load_snapshot` | `tests/workspace.rs::commit_advances_one_revision_and_reads_a_complete_snapshot`, `missing_or_corrupt_record_blob_is_an_explicit_integrity_failure`, `historical_snapshot_is_pinned_while_a_new_revision_commits`; evaluation `workspace/commit` | passed |
| Scenario: reader remains consistent during a commit | `snapshot_at` loads one manifest and verifies its blobs | `historical_snapshot_is_pinned_while_a_new_revision_commits`; evaluation `projection-boundaries-are-explicit` | passed |

### Requirement: Serialized conditional mutation

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Every mutation carries actor/scope/base; the coordinator serializes and validates the batch before compare-and-swap; stale or invalid commands commit nothing | `Workspace::commit` (`&mut self`, `BEGIN IMMEDIATE`), `StoreError::StaleBase` | `stale_base_cannot_replace_the_winner`, `invalid_commands_are_refused_without_mutation`; evaluation `stale-base-is-rejected-without-mutation` | passed |
| Scenario: two edits share the same base | base compare-and-swap inside the ledger transaction | `stale_base_cannot_replace_the_winner` | passed |

### Requirement: Scoped idempotent mutation retries

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Keys are bound to actor, scope, and normalized content; identical retries return the recorded outcome after restart; changed content conflicts | `commands` table, `CommitCommand::request_digest`, `Workspace::outcome_for_stored` | `idempotent_retry_returns_the_original_revision_and_conflicts_on_changed_content`, `lost_commit_response_retries_to_the_same_revision_after_restart`; evaluation `workspace/idempotency` | passed |
| Scenario: response is lost after commitment | commit row and intents are durable before response | `lost_commit_response_retries_to_the_same_revision_after_restart`; evaluation `identical-retry-returns-the-original-revision` | passed |
| Scenario: key reused with changed content | request digest comparison | `idempotent_retry_returns_the_original_revision_and_conflicts_on_changed_content`; evaluation `same-key-changed-payload-is-rejected` | passed |

### Requirement: Recoverable source-file publication

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Blobs are durably staged; commitment and publication are separate observable states; recovery distinguishes pre-commit staging from post-commit intents | `blob::stage`, publication intent table, `Workspace::publish_pending`, `Workspace::recover` | `fault_before_commit_leaves_the_previous_revision_and_recovery_cleans_orphans`, `fault_after_commit_leaves_a_pending_publication_for_recovery`, `fault_before_file_replace_leaves_the_intent_pending_and_no_file`, `fault_after_file_replace_recovers_without_rewriting`; evaluation `workspace/recovery` | passed |
| Scenario: crash before manifest commitment | no revision visible; staging cleaned | fault-before-commit test; evaluation `crash-before-commit-keeps-prior-revision` | passed |
| Scenario: crash after commitment before file publication | committed revision queryable; recovery publishes | fault-after-commit test; evaluation `crash-after-commit-resumes-publication` | passed |

### Requirement: External edits cannot be silently overwritten

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Publication verifies the expected previous file digest; divergence preserves bytes and committed payload; invalid import candidates leave the prior snapshot | `blob::publish_working_file`, `publish_intent`, `CommitCommand.import_candidates` | `external_edit_during_pending_publication_is_preserved_and_reported`, `external_import_candidate_must_match_existing_bytes_and_bindings`, `malformed_import_candidate_is_refused_and_keeps_the_prior_snapshot`; evaluation `workspace/publication` | passed |
| Scenario: user edits while publication is pending | expected digest mismatch → `Diverged` | external-edit test; evaluation `external-edit-during-publication-diverges` | passed |
| Scenario: external import candidate is invalid | candidate must match current bytes, record digest/length, and entity binding | `malformed_import_candidate_is_refused_and_keeps_the_prior_snapshot`, `external_import_candidate_must_match_existing_bytes_and_bindings` | passed |

### Requirement: Structured metadata has one authority

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Entity metadata is authoritative in records; conflicting source bindings fail; metadata-only edits do not rewrite source bytes | `validate_bindings`, `validate_snapshot_bindings`, record-only commits | `conflicting_source_binding_is_rejected_before_commit`, `metadata_only_update_preserves_exact_source_bytes` | passed |
| Scenario: source binding conflicts with an existing binding | binding map over `path-hint` → entity | `conflicting_source_binding_is_rejected_before_commit` | passed |
| Scenario: property edit preserves prose | metadata replacement with no publication, then external edit check | `metadata_only_update_preserves_exact_source_bytes` (comments, include, noncanonical spacing, external edit, source blob digest) | passed |

### Requirement: Versioned rebuildable projection boundaries

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Projections declare revision, schema/rule/index versions, scope, and generation; consumers reject incompatible projections; canonical reads need no index | `ProjectionRegistration`, `ProjectionResolution` | `projections_are_revision_scope_and_generation_fenced`; evaluation `projection-boundaries-are-explicit` | passed |
| Scenario: available index is behind the requested revision | explicit `Behind` resolution | projection test; evaluation `projection-boundaries-are-explicit` | passed |

### Requirement: Current eligibility applies to pinned snapshots

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Reads and background writes recheck the current eligibility generation; a newer barrier suppresses stale output | `eligibility_generation`, `snapshot_at`, `recheck`, publication generation check, commit recheck | `barrier_advance_suppresses_publication_and_pinned_reads`, `commit_rechecks_the_generation_before_committing`; evaluation `workspace/barriers` | passed |
| Scenario: forget barrier arrives during a historical read | pinned generation mismatch → `BarrierAdvanced` | `barrier_advance_suppresses_publication_and_pinned_reads`; evaluation `pinned-read-rejected-after-barrier` | passed |

### Requirement: Corrupt retained payloads fail explicitly

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Missing or hash-invalid required blobs cause an explicit integrity failure, never empty content | `blob::read`, `Workspace::load_snapshot`, `Workspace::recover` | `missing_or_corrupt_record_blob_is_an_explicit_integrity_failure`, `corrupt_blob_content_is_an_explicit_integrity_failure` | passed |
| Scenario: a committed source blob is corrupted | integrity failure before success | corrupt-blob test | passed |

## Evidence memory (`add-evidence-memory`)

Archived 2026-11-10 as
`openspec/changes/archive/2026-11-10-add-evidence-memory`; the implemented
baseline is [`openspec/specs/evidence-memory/spec.md`](../openspec/specs/evidence-memory/spec.md).
Implemented in `crates/mneme-memory` (schema v2 decision/extraction/completeness
fields, span/source validation, belief views, conflicts, derivation eligibility,
ancestry/corroboration, explanations, action/checkpoint checks) with evidence
suites in `crates/mneme-eval` and `mneme memory` CLI inspection commands.
Retention task 2.4 is satisfied at its conservative boundary: no policy entry
asserts reversal, and the untouched-history baseline is described explicitly.
The retention change still owns retention policy, barriers, erasure generations,
and replay suppression; evidence memory does not claim those are implemented.

### Requirement: Evidence anchors to exact source revisions

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Evidence names exact source revision, origin, scope, and span/selector; spans validate; unavailable content is not fabricated | evidence builders, `MemoryView::validate_evidence`, `source_status` | `invalid_span_rejects_the_whole_batch`, `source_change_after_extraction_keeps_the_pinned_citation`; evaluation `evidence/sources` | passed |
| Scenario: source changes after extraction | pinned revision resolution over retained history | source-change test and evaluation case | passed |
| Scenario: evidence span is invalid | inclusive span bound check before commit | invalid-span test and evaluation case | passed |

### Requirement: Assertions preserve origin and epistemic lifecycle

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Origin, typed claim, stance, lifecycle, attribution; extraction lineage; decisions required for promotion | schema v2 fields, `build_proposed_assertion`, `build_decision`, `lifecycle_decision_valid` | `acceptance_requires_a_matching_decision`, `accepted_absence_requires_an_explicit_completeness_basis`; evaluation `evidence/lifecycle` | passed |
| Scenario: model extraction is recorded | model-extraction origin requires extraction model/prompt | evaluation `model-extraction-needs-lineage` | passed |
| Scenario: stored proposed assertion is repeatedly summarized | retrieval/explanation never mutates lifecycle | `proposed_assertion_is_not_promoted_by_retrieval_or_explanation`; evaluation proposal case | passed |

### Requirement: Claims are qualified by context and time

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Scope and valid/recorded time qualify claims; unknown/open bounds explicit; hypotheses isolated; current view pins revision/time | `BeliefView`, `current_beliefs`, store recorded time | `future_and_unknown_validity_do_not_answer_the_current_view`, `hypothesis_scope_is_isolated_and_promotion_is_explicit`, retroactive correction test; evaluation `evidence/time` | passed |
| Scenario: future change learned early / hypothesis useful to planner | valid-time filter and explicit promotion decision | future and hypothesis tests/evaluation | passed |

### Requirement: Disagreement and unknown remain explicit

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Incompatible claims retained; explicit resolution; no accepted absence from partial evidence | `conflicts`, conflict-resolution decisions, completeness check | `conflicts_remain_visible_and_resolution_is_recorded`, `disjoint_validity_does_not_create_a_conflict`, `accepted_absence_requires_an_explicit_completeness_basis`; evaluation conflicts | passed |

### Requirement: Derivations capture complete alternative supports

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Complete per-derivation premises, rule/version, evaluation revision/scope, alternatives; cycle-safe eligibility | `derivation_alternatives`, `assertion_eligible`, committed revision ancestry | `derivations_offer_independent_alternatives_and_survive_one_withdrawal`, `cyclic_derivations_are_never_eligible`; evaluation derivations/cycles | passed |

### Requirement: Corroboration respects evidence ancestry

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Ancestry retained; copies do not imply independence; roots identified; cycles rejected | evidence ancestry, `evidence_roots`, `corroboration` | `corroboration_counts_distinct_sources_not_record_copies`, `cyclic_evidence_ancestry_is_rejected`; evaluation corroboration | passed |

### Requirement: Revision and withdrawal preserve meaning

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Supersession/retraction attributed; dependent eligibility updates; prior revisions retained; no opposite claim | lifecycle decision validation, `record_revisions`, eligibility recomputation | `correction_retraction_and_history_do_not_assert_the_opposite`, `supersession_is_explicit_and_preserves_the_prior_revision` | passed |

### Requirement: Explanations expose support availability

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Bounded explanation identifies assertion/source/decision/derivation/rule/scope/revision; retained vs pruned/erased/inaccessible/corrupt; no fabricated quote | `Explanation`, `SourceStatus`, `Policy` bounds | `pruned_source_is_reported_without_inventing_an_excerpt`, `erased_and_inaccessible_sources_are_labelled_without_text`, corrupt integrity failure; evaluation `evidence/explanation` | passed |

### Requirement: Action memories distinguish intent from outcome

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Intent/attempt/observation/outcome distinct; completed action needs observed outcome; checkpoints name episodes/revision | episode builders, `has_observed_outcome`, checkpoint validation | `action_intent_without_an_observed_outcome_cannot_be_completed` | passed |

## Memory evaluation scaffold (`add-memory-evaluation`)

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Versioned fixture/report schemas; passed, failed, skipped, and unimplemented are distinct; absent adapters are not passes | `mneme-eval::{fixture, report}`, `run` | `crates/mneme-eval/tests/harness.rs` (missing runner, failed/skipped cases, missing fixtures) | passed for the scaffold |
| Existing cores assessed before duplication | [implementation decisions](implementation-decisions.md#reuse-assessment) | Written assessment; no memory-ir source access or compatibility claim | passed for this capability's assessment task |
| Additional versioned backend-adapter descriptor | Not yet implemented | Evaluation task 1.2 remains open; acceptance reports `evaluation/harness` unimplemented | not implemented |
| Independently authored synthetic histories with expected evidence and unknown/unscored labels | Partially: fixture support records carry exact IDs, scopes, time and provenance; expected-evidence labels and unscored labels are not implemented | Future evidence/retrieval suites | not implemented |
| Extraction/retrieval/reading separation, baselines, lifecycle adversaries, task outcomes, budgets, external benchmark provenance | Not implemented; the workspace suites now provide real transaction/recovery evidence | Remaining evaluation suites report unimplemented | not implemented |

## Capabilities not yet implemented

The remaining capabilities are not mapped scenario by scenario because no
implementation or executable acceptance evidence exists for them. Their required
suites are listed in [`acceptance/required-capabilities.json`](../acceptance/required-capabilities.json)
and the harness reports each as `unimplemented`, which makes strict acceptance
fail. This explicitly does not claim partial coverage by count. The
typed-records and workspace-transactions capabilities are archived;
evidence-memory is implemented and will leave this table when archived.

| Change | Capability | Required suites | Status |
| --- | --- | --- | --- |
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
| `cargo test --workspace --all-targets --all-features` | passed: 144 tests across core unit, core scenarios, store unit/integration, memory integration, evaluation unit/harness, CLI unit/subprocess |
| `just acceptance-dev` | typed-records: passed (36 cases); workspace-transactions: passed (11 cases); evidence-memory: passed (15 cases); remaining capabilities: unimplemented; exit 0 by explicit development flag |
| `just acceptance` (strict) | exit 1: three implemented capabilities passed, required capabilities without runners remain unimplemented. Failing here is the intended honest state until the remaining capabilities exist. |
| `nix build --no-link .#default` | passed on the committed evidence-slice source with the CLI, SQLite-backed store, and evidence policy. Invoked with `--option min-free 0 --option max-free 0 --option auto-optimise-store false`; the configured remote builder produced the output. |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, `rust-format`, and `rust-checks` (locked Clippy plus the 144-test workspace run inside the Nix build). Same auto-GC overrides and remote-builder note as above. |

# Implementation coverage

Status: 2026-11-14. Coverage is recorded capability by capability. A row names
the requirement or scenario, the implementation that owns it, and executable
evidence with its current result. Module and test names are the ones in the tree
at this commit. `limitation` means the behavior is narrower than the requirement
or the cited instrument does not force the condition; a row may also say
`passed with documented limits`. This file is a coverage record, not a benchmark
or a completion claim; the open items are listed in
[Open items and limits](#open-items-and-limits).

Backend source/test paths and `proofs/kernel` in this map refer to the exact
selected [mneme-core](https://github.com/OnixResearch/mneme-core) revision.
The desktop, CLI and evaluation-harness paths remain in this repository.
Historical verification logs retain their original repository layout; the
extraction does not alter the behavior or evidence obligations they describe.

## Typed records (`add-preserves-record-model`)

Archived 2026-11-10 as
`openspec/changes/archive/2026-11-10-add-preserves-record-model`; the
implemented baseline is [`openspec/specs/typed-records/spec.md`](../openspec/specs/typed-records/spec.md).
Implemented in `crates/mneme-core` (envelope, schema, value, binary,
ids, time, scope, reference, digest, adapter, editing and migration). The module
files are `wire` (envelopes), `fields` (schemas and kinds), `typed` (values),
`binary`, `transport` (tagged JSON), `ids`, `clock` (time), `tenancy` (scope),
`pointer` (references), `hashing` (digests), `projection` (adapter capability),
`editing` and `upgrade` (migration). Evaluation suites live in
`crates/mneme-eval` and CLI paths in `crates/mneme-cli`.

### Requirement: Versioned durable record envelopes

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Every durable record names schema version, kind, record ID, immutable revision, scope, and typed payload; unsupported interpretations are refused; storage does not promote lifecycle | `wire::RecordEnvelope`, `fields::SchemaRegistry`, `fields::RecordKind` | `wire::tests::valid_batch_resolves_references_and_keeps_proposed_lifecycle`; evaluation `typed-records/schema` case `complete-batch-keeps-assertion-proposed` | passed |
| Scenario: proposed record is stored without becoming accepted belief | `wire::RecordEnvelope::assertion_lifecycle`; validation is pure | `wire::tests::accepted_lifecycle_is_preserved_but_never_inferred`; `fixtures::tests::proposed_and_accepted_differ_only_in_explicit_lifecycle_and_lineage`; CLI `record digest` test asserts `lifecycle: proposed` | passed |
| Scenario: unknown schema version is encountered | `wire::validate_record` (schema-version lookup) | `wire::tests::unknown_schema_version_is_refused_at_the_version_field`; evaluation `unsupported-schema-version-is-field-addressed`; CLI test checks `$[0].schema-version` and exit 2 | passed |
| Unknown record kinds are field-addressed | `fields::RecordKind::from_value` | `wire::tests::unknown_kind_is_refused_at_the_kind_field`; evaluation `unknown-record-kind-is-field-addressed` | passed |

### Requirement: Stable identity and explicit references

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Record IDs are independent of path, name, and content; references name target, kind and optional revision | `ids`; `pointer::Reference`, `SnapshotIndex` | `ids::tests::identifier_roundtrips_through_preserves`; `pointer::tests::all_reference_forms_roundtrip`; digest scenario below | passed |
| Local unresolved or mismatched references fail unless the schema permits a typed state | `fields::validate_field`; `pointer::Reference::validate` | `pointer::tests::local_reference_requires_a_present_target_of_the_declared_kind`; evaluation `unresolved-local-reference-is-rejected`, `reference-kind-mismatch-is-rejected` | passed |
| Scenario: document move preserves identity | `pointer`; workspace fixture scenario | `tests/scenarios.rs::document_move_preserves_identity_and_incoming_references`; evaluation `rename-preserves-identity-and-incoming-references`, `equal-content-records-remain-distinct` | passed |

### Requirement: Typed value fidelity

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Preserves kinds and equality distinctions survive parsing and serialization; no coercion or truncation | `typed::Value` total order; `binary`; `transport` | `typed::tests::*`; `binary::tests::roundtrips_every_kind`; `transport::tests::rich_values_survive_the_json_boundary`; evaluation `typed-records/transport` | passed |
| Durable records exclude live embedded objects | `wire::RecordEnvelope::from_value` | `wire::tests::embedded_values_are_refused_in_durable_records` | passed |
| Scenario: an adapter cannot represent a large integer | `projection::project_value`, `AdapterCapabilities` | `projection::tests::large_integers_fail_explicitly_without_coercion`; `projection::tests::unsupported_kinds_fail_without_partial_output` | passed |

### Requirement: Authoritative metadata is ordinary data

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Identity, provenance, lifecycle, scope, and references are ordinary payload/envelope fields, never annotations | `wire`; annotation-free `binary` profile | `binary::tests::skips_annotations`; evaluation `typed-records/schema` lifecycle check | passed |
| Scenario: annotation stripping leaves semantics unchanged | `binary::decode` skips annotation representations; encoder omits them | `tests/scenarios.rs::annotation_omitting_codec_preserves_authoritative_fields` compares decoded value, lifecycle, identity and full digest | passed |

### Requirement: Canonical content identity

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Digests name algorithm, encoding profile and boundary; canonical encoding is order-independent; raw source bytes hash separately | `hashing::ContentDigest`; `binary::encode` | `hashing::tests::*`; `tests/scenarios.rs::raw_source_digest_is_separate_from_semantic_payload_digest` | passed |
| Scenario: equivalent unordered collections have equal digests | `binary::encode` canonical ordering | `hashing::tests::equivalent_unordered_collections_have_equal_digests`; evaluation `collection-order-does-not-change-full-digest` | passed |
| Scenario: authoritative provenance changes | `ContentDigest::of_full_record` / `of_payload` | `wire::tests::full_record_digest_covers_identity_and_provenance`; `wire::tests::provenance_changes_alter_the_digest_while_the_claim_text_stays_equal`; evaluation `equal-payloads-do-not-merge-identities` | passed |

### Requirement: Explicit lossless JSON interchange

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Versioned, type-tagged JSON roundtrips symbols, strings, large integers, exact floats, bytes, records, sets and non-string dictionary keys; malformed or unsupported payloads fail before mutation | `transport`; `cli transport` | `transport::tests::rich_values_survive_the_json_boundary`; evaluation `typed-records/transport`; CLI `transport_encode_decode_and_check_roundtrip` | passed |
| Scenario: rich values cross a JSON-only boundary | `transport::encode_document` / `decode_document` | `transport::tests::user_data_cannot_impersonate_codec_control_members`; transport reject cases (`invalid-integer-text`, `invalid-base64`, `unsupported-value-kind`, unversioned document) | passed |

### Requirement: Safe schema evolution

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Declared compatible unknown fields are retained; an editor that cannot preserve one refuses instead of discarding | `fields::ExtensionPolicy::Retain`; `editing::EditorView` | `wire::tests::extension_fields_are_retained_by_version_one`; `editing::tests::older_editor_refuses_to_drop_an_extension`, `editing::tests::editor_that_preserves_the_extension_roundtrips_it`; evaluation `retained-extension-is-preserved`, `older-editor-refuses-to-drop-extension` | passed |
| Migrations are explicit, versioned, validated and lineage-preserving; failure leaves the source readable | `upgrade::Migration`; `fields::RecordSchema::synthetic_v2` (fixtures only) | `upgrade::tests::successful_migration_records_lineage_and_leaves_source_intact`, `upgrade::tests::failing_transformation_leaves_source_and_reports_identity`, `upgrade::tests::target_validation_failure_commits_nothing`; evaluation `migration-records-lineage-and-preserves-lifecycle`, `migration-missing-target-field-commits-nothing`, `migration-to-unregistered-version-is-refused` | passed |
| Shared codec/domain fixtures separate proposed from accepted assertions without fabricating runtime modules | `mneme_core::fixtures` | `fixtures::tests::fixture_batch_validates_and_keeps_the_assertion_proposed`, `fixtures::tests::proposed_and_accepted_differ_only_in_explicit_lifecycle_and_lineage`, `fixtures::tests::synthetic_migration_fixture_produces_a_valid_version_two_record` | passed |

### Requirement: Explicit temporal and scope primitives

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Valid and recorded time are distinct; unknown/open bounds remain explicit; invalid intervals are rejected; a scope alone is not authorization | `clock::ValidTime`, `RecordedTime`; `tenancy::ScopeId` | `clock::tests::valid_time_states_remain_distinct`, `clock::tests::recorded_time_keeps_wall_and_order_separate`, `clock::tests::invalid_interval_is_rejected_at_its_field_path`; `tenancy::tests::*`; `tests/scenarios.rs::future_valid_time_remains_distinct_from_unknown` | passed |
| Scenario: unknown validity is retained | `ValidTime::Unknown` | `clock::tests::parses_and_formats_rfc3339`; evaluation `unknown-validity-is-not-the-epoch`, `unknown-and-always-valid-remain-distinct` | passed |
| Scenario: invalid temporal interval is rejected | `ValidTime::validate` | evaluation `inverted-valid-time-is-rejected`, `inverted-validity-is-field-addressed` | passed |
| Scope does not grant access | `tenancy` type boundary; `mneme_api` session allowlist; `mneme_memory::Access` in views | `crates/mneme-api/tests/api.rs::scope_is_authorized_before_content_or_receipt_lookup` sends a cross-scope recall, explain, resume, forget and proposal inspection through the service and requires `denied` with no context and no revision change; `crates/mneme-memory` view tests cover `Access` filtering | passed for the API session and memory views; the eval suites' cross-scope case exercises only a record write |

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
| A process shares verified record and source facts across handles, bound to the workspace genesis revision | `mneme_store::SharedRecordCache`, `Workspace::open_with_cache`; a fact is served only while the blob identity (length, modification time, device, inode) matches | `a_shared_cache_serves_a_second_handle_without_a_content_read`, `a_shared_cache_detects_a_removed_and_a_rewritten_record_blob`, `a_shared_cache_refuses_a_second_workspace`, `a_forget_through_one_handle_stops_the_other_serving_a_shared_fact`, `a_verified_source_is_served_from_its_identity_without_a_content_read` | passed |
| A snapshot or pinned-view load reads its history and revision data with set-based statements, one transaction per lookup, instead of one query per record | `Workspace::record_histories`, `Workspace::revision_sequences_for`, `Workspace::revision_at_sequence`, `mneme_memory::view_context` | `record_histories_matches_record_revisions_for_every_snapshot_record`, `record_histories_serves_verified_blobs_without_a_content_read`, `revision_sequences_for_reads_only_the_named_revisions`, `revision_at_sequence_answers_every_committed_sequence`, `read_side_view_context_reads_only_the_history_and_revisions_a_view_uses` | passed |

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
| Blobs are durably staged; commitment and publication are separate observable states; recovery distinguishes pre-commit staging from post-commit intents | `payload::stage`, publication intent table, `Workspace::publish_pending`, `Workspace::recover` | `fault_before_commit_leaves_the_previous_revision_and_recovery_cleans_orphans`, `fault_after_commit_leaves_a_pending_publication_for_recovery`, `fault_before_file_replace_leaves_the_intent_pending_and_no_file`, `fault_after_file_replace_recovers_without_rewriting`; evaluation `workspace/recovery` | passed |
| Scenario: crash before manifest commitment | no revision visible; staging cleaned | `fault_before_commit_leaves_the_previous_revision_and_recovery_cleans_orphans`; evaluation `crash-before-commit-keeps-prior-revision` | passed |
| Scenario: crash after commitment before file publication | committed revision queryable; recovery publishes | `fault_after_commit_leaves_a_pending_publication_for_recovery`; evaluation `crash-after-commit-resumes-publication` | passed |

### Requirement: External edits cannot be silently overwritten

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Publication verifies the expected previous file digest; divergence preserves bytes and committed payload; invalid import candidates leave the prior snapshot | `payload::publish_working_file`, `publish_intent`, `CommitCommand.import_candidates`; a quarantine rename decides with `mneme_kernel::publish` and installs with a hard link | `external_edit_during_pending_publication_is_preserved_and_reported`, `external_import_candidate_must_match_existing_bytes_and_bindings`, `malformed_import_candidate_is_refused_and_keeps_the_prior_snapshot`; evaluation `workspace/publication` | passed |
| Scenario: user edits while publication is pending | expected digest mismatch → `Diverged` | `external_edit_during_pending_publication_is_preserved_and_reported`; evaluation `external-edit-during-publication-diverges` | passed |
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
| Scenario: available index is behind the requested revision | explicit `Behind` resolution | `projections_are_revision_scope_and_generation_fenced`; evaluation `projection-boundaries-are-explicit` | passed |

### Requirement: Current eligibility applies to pinned snapshots

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Reads and background writes recheck the current eligibility generation; a newer barrier suppresses stale output | `eligibility_generation`, `snapshot_at`, `recheck`, publication generation check, commit recheck | `barrier_advance_suppresses_publication_and_pinned_reads`, `commit_rechecks_the_generation_before_committing`; evaluation `workspace/barriers` | passed |
| Scenario: forget barrier arrives during a historical read | pinned generation mismatch → `BarrierAdvanced` | `barrier_advance_suppresses_publication_and_pinned_reads`; evaluation `pinned-read-rejected-after-barrier` | passed |

### Requirement: Corrupt retained payloads fail explicitly

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Missing or hash-invalid required blobs cause an explicit integrity failure, never empty content | `payload::read`, `Workspace::load_snapshot`, `Workspace::recover` | `missing_or_corrupt_record_blob_is_an_explicit_integrity_failure`, `corrupt_blob_content_is_an_explicit_integrity_failure` | passed |
| Scenario: a committed source blob is corrupted | integrity failure before success | `corrupt_blob_content_is_an_explicit_integrity_failure` | passed |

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
| Scenario: source changes after extraction | pinned revision resolution over retained history | `source_change_after_extraction_keeps_the_pinned_citation`; evaluation `evidence/sources` case `source-change-keeps-pinned-citation` | passed |
| Scenario: evidence span is invalid | inclusive span bound check before commit | `invalid_span_rejects_the_whole_batch`; evaluation `evidence/sources` case `out-of-range-span-is-rejected` | passed |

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
| Scenario: future change learned early / hypothesis useful to planner | valid-time filter and explicit promotion decision | `future_and_unknown_validity_do_not_answer_the_current_view`, `hypothesis_scope_is_isolated_and_promotion_is_explicit`; evaluation cases `future-effective-claim-absent-today`, `hypothesis-stays-out-of-project-memory` | passed |

### Requirement: Disagreement and unknown remain explicit

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Incompatible claims retained; explicit resolution; no accepted absence from partial evidence | `conflicts`, conflict-resolution decisions, completeness check | `conflicts_remain_visible_and_resolution_is_recorded`, `disjoint_validity_does_not_create_a_conflict`, `accepted_absence_requires_an_explicit_completeness_basis`; evaluation conflicts | passed |
| Conflicts honour the requested instant with the same inclusive-bound rule as beliefs | `View::conflicts`, `mneme memory conflicts --at` | `read_side_conflicts_honour_the_view_instant`; evaluation `evidence/support` case `incompatible-claims-remain-visible` | passed |

### Requirement: Derivations capture complete alternative supports

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Complete per-derivation premises, rule/version, evaluation revision/scope, alternatives; cycle-safe eligibility | `derivation_alternatives`, `assertion_eligible`, committed revision ancestry | `derivations_offer_independent_alternatives_and_survive_one_withdrawal`, `cyclic_derivations_are_never_eligible`; evaluation derivations/cycles | passed |

### Requirement: Corroboration respects evidence ancestry

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Ancestry retained; copies do not imply independence; roots identified; cycles rejected; evidence declares roots at its ancestors' roots only and unresolvable ancestry is ineligible and truncates the explanation | evidence ancestry, `evidence_roots`, `corroboration` | `read_side_declared_ancestry_roots_follow_the_ancestors`, `corroboration_counts_distinct_sources_not_record_copies`, `cyclic_evidence_ancestry_is_rejected`; evaluation `evidence/support` case `copied-evidence-shares-one-root` | passed |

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

## Memory retention (`add-retention-and-retraction`)

Archived 2026-11-10 as
`openspec/changes/archive/2026-11-10-add-retention-and-retraction`; the
implemented baseline is
[`openspec/specs/memory-retention/spec.md`](../openspec/specs/memory-retention/spec.md).
Implemented in `crates/mneme-retention` over the SQLite/blob workspace,
`mneme-memory` eligibility policy, and managed publication intents. Plans are
read-only; execution commits the barrier and lifecycle records atomically and
then runs resumable cleanup.

### Requirement: Distinct scoped retention operations

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Expiry, retraction, pruning, and forget have separate selectors, policies, and effects; ambiguous/unauthorized requests fail before mutation | `OperationKind`, `Selector`, `RetentionPolicy`, `validate_request`, `authorize*` | `ambiguous_operation_and_selector_combinations_are_rejected_before_mutation`, `out_of_scope_selector_is_reported_like_an_unknown_target`; evaluation `retention/contracts` case `unauthorized-scope-refused` | passed |
| Scenario: pruning preserves only policy-permitted memory | `plan_pruning`, unavailable source revision with prior digest | `pruning_keeps_a_permitted_assertion_and_reports_pruned_bytes`, `policy_can_refuse_pruning_when_it_would_hide_required_support`; evaluation pruning case | passed |
| Scenario: selector exceeds caller scope | scope preflight before impact construction | `out_of_scope_selector_is_reported_like_an_unknown_target`; evaluation `retention/contracts` case `unauthorized-scope-refused` | passed |

### Requirement: Atomic current eligibility barrier

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Suppressions, lifecycle records, operation, and generation commit in one SQLite transaction; every read path filters current suppression | `Workspace::commit` retention branch, `load_snapshot`, `record_revisions`, `MemoryView::with_retention` | `fault_before_barrier_commit_leaves_source_and_generation_unchanged`, `forget_hides_dependents_and_purges_payload_blobs`, `cleanup_resumes_after_a_fault_and_keeps_the_barrier` | passed |
| Scenario: historical snapshot predates forgetting | historical snapshot filtered by current forgotten set | `forget_hides_dependents_and_purges_payload_blobs` historical assertion; evaluation forget case | passed |

### Requirement: In-flight and cached output revalidation

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Service queries reacquire current generation; pending publication is suppressed at barrier | `Memory::view_at`, `snapshot_at` generation check, transaction `publication_intents` suppression | `memory_explanation_rechecks_the_current_eligibility_generation`, `barrier_advance_suppresses_publication_and_pinned_reads`; evaluation `workspace/barriers` | passed for the current direct path |
| Scenario: pending file publication contains forgotten content | barrier transaction marks earlier pending intents suppressed | `barrier_advance_suppresses_publication_and_pinned_reads`; evaluation `workspace/barriers` case `barrier-suppresses-pending-publication` | passed |

### Requirement: Dependency-aware support withdrawal

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Withdraw every proof alternative containing a withdrawn premise; retain independent grounded proof; copies/cycles are not independent; retraction asserts no opposite | `plan_support_retraction`, `dependencies_for_sources`, `dependent_derivations`, `build_assertion_revision` | `support_retraction_keeps_an_independent_proof`, `support_retraction_without_independent_proof_removes_current_belief`, `retraction_records_lifecycle_and_invalidates_dependent_derivation`; evaluation retraction cases | passed |
| Scenario: one independent proof survives | suppression overlay excludes withdrawn evidence from grounding/corroboration | `support_retraction_keeps_an_independent_proof` | passed |
| Scenario: summary repeats the only forgotten evidence | checkpoint reference closure suppression; revised assertions drop forgotten citations | `forget_preserves_an_independent_assertion_without_its_forgotten_citation`, `forgetting_a_source_suppresses_dependent_checkpoint`; evaluation forget/retraction cases | passed |

### Requirement: Accountable managed physical cleanup

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Inventory each managed location; verify purge/absence; distinguish logical, physical, shared, and unavailable | `retention_locations`, `purge_retention_blob`, `purge_retention_working_file`, `retention_required_digests`, `Workspace::retention_participants`, `Workspace::unregistered_payload_entries`, `CleanupSummary`; a location counts as absent only after inspection (`mneme_kernel::cleanup`) | `pruning_keeps_a_permitted_assertion_and_reports_pruned_bytes`, `pruning_removes_only_an_exact_managed_working_copy`, `external_working_edit_is_preserved_and_reported_unavailable`, `shared_content_address_retains_bytes_and_reports_without_owner_detail`, `cleanup_resumes_after_a_fault_and_keeps_the_barrier`; evaluation forget cases | passed for the registered stores and participant directories; unregistered top-level entries are reported `unregistered-store`/`Unavailable` |
| Scenario: managed cache fails to purge | failed location remains terminal-incomplete while barrier stays; retry/resume preserves barrier | `failed_managed_cache_keeps_barrier_and_reports_incomplete_cleanup`, `cleanup_resumes_after_a_fault_and_keeps_the_barrier` | passed |
| Scenario: backup unavailable to application | inventory report distinguishes unavailable/external from purged | `working-file` and shared-location result paths report unavailable/retained; an unregistered top-level directory is inventoried as `unregistered-store`; no backup adapter exists | limitation recorded |

### Requirement: Shared payload and scope safety

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Count permitted untargeted references before delete; retain shared bytes; no scope escalation or owner disclosure | `retention_required_digests`, `BlobPurgeOutcome::RetainedShared`, safe result locators | `shared_content_address_retains_bytes_and_reports_without_owner_detail`; evaluation `retention/forget` case `shared-blob-retained` | passed |
| Scenario: two scoped sources share a blob | required-digest set spans unsuppressed records | `shared_content_address_retains_bytes_and_reports_without_owner_detail`; evaluation `retention/forget` case `shared-blob-retained` | passed |

### Requirement: Durable replay and restore suppression

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Minimal suppression ledger; reject forgotten identity/content on new writes; restore applies ledger before reads/publication | `ensure_not_suppressed`, `export_suppression_ledger`, `open_restored`, `apply_restore_suppression_ledger`, `MissingRetentionState` | `forgotten_content_cannot_be_replayed_under_a_new_identity`, `restore_without_current_suppression_state_fails_closed_until_applied`; evaluation `retention/replay` cases `replay-under-new-identity-blocked`, `publication-of-forgotten-bytes-is-suppressed`, `import-candidate-of-forgotten-bytes-is-suppressed` | passed |
| Scenario: old snapshot rebuilt after forgetting | current snapshot/history filters forgotten identities/revisions; `Workspace::require_replay_eligible` refuses a pre-forget snapshot and is called by the production rebuild path `Retention::rebuild_view` (`crates/mneme-retention/src/lib.rs`) | historical assertion in `forget_hides_dependents_and_purges_payload_blobs`, `rebuild_from_a_pre_forget_snapshot_is_refused`; evaluation `retention/replay` case `replay-under-new-identity-blocked` | passed |
| Scenario: restore cannot obtain suppression ledger | `open_restored` fails closed until ledger applied | `restore_without_current_suppression_state_fails_closed_until_applied` | passed |

### Requirement: Resumable idempotent retention execution

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Persist operation identity, barrier, per-location progress; retry/idempotent resume; failures/cancellation never lift barrier | `retention_operations`, `retention_locations`, `Retention::cleanup`, `resume`, command idempotency | `repeated_command_returns_the_same_operation_and_generation`, `cleanup_resumes_after_a_fault_and_keeps_the_barrier`, `fault_before_barrier_commit_leaves_source_and_generation_unchanged` | passed |
| Scenario: cleanup restarts after interruption | pending locations resumed; completed skipped | `cleanup_resumes_after_a_fault_and_keeps_the_barrier` | passed |

### Requirement: Minimal safe retention audit

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Retain only policy audit/suppression metadata; no text or raw adapter errors in progress/audit | suppression record encoding, safe location detail codes, `RetentionAudit` | `shared_content_address_retains_bytes_and_reports_without_owner_detail`, audit CLI path; plan/result JSON fields | passed |
| Scenario: purge error includes an excerpt | store returns typed errors; service maps to fixed detail code, never stores error text | cleanup fault path records `payload-removal-failed`/pending only | passed |

## Document authoring (`add-asciidoc-documents`)

Implemented in `crates/mneme-doc` (schema v3 Document/DocumentBinding/
DocumentAnchor records, source-first imports, include closure, restricted
preview, anchors, and extraction candidates) with CLI commands and evaluation
suites.

### Requirement: Stable document identity and explicit entity binding

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Stable document ID independent of path/title/hash; literal header binding to an existing authorized entity; duplicate/conflicting/conditional/substituted/invalid bindings reject without changing the committed document | `DocumentView`, `parse_header`, `prepare_source`, `DocumentBinding`, `patch_entity_header` | `import_move_and_property_edit_preserve_identity_and_source_bytes`, `conflicting_and_conditional_bindings_are_rejected_without_commit`, `substituted_binding_and_invalid_utf8_are_rejected`, `binding_patch_changes_only_the_header_attribute`; evaluation `documents/import`, `documents/conflicts` | passed |
| Scenario: rename a bound document | `move_document` preserves ID/source | `import_move_and_property_edit_preserve_identity_and_source_bytes`; evaluation `documents/import` case `exact-source-and-stable-identity` | passed |
| Scenario: conflicting binding import | header conflict diagnostics before commit | `conflicting_and_conditional_bindings_are_rejected_without_commit`; evaluation `documents/conflicts` case `binding-conflict-and-stale-base-refused` | passed |

### Requirement: Exact source revisions and explicit draft state

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Exact UTF-8 bytes/hash retained; external edits become candidates; draft identifies candidate/base; failed validation leaves prior source | raw SourceRevision blob, `validate_working_file`, `ValidatedDocument`, canonical working-file check | `invalid_external_edit_leaves_prior_revision_authoritative`, `draft_validation_reports_candidate_without_mutating`, `substituted_binding_and_invalid_utf8_are_rejected`; evaluation `documents/import` | passed |
| Scenario: invalid external edit | validation diagnostics; prior source bytes unchanged | `invalid_external_edit_leaves_prior_revision_authoritative`; evaluation `documents/import` case `invalid-external-edit-keeps-prior-source` | passed |

### Requirement: Single authority for entity metadata

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Entity property edits commit structured records and preserve source bytes; metadata display is a labelled projection; binding/prose changes are explicit source mutations | `edit_entity_property`, source bytes untouched, preview metadata `data-projection="entity-metadata"` | `import_move_and_property_edit_preserve_identity_and_source_bytes`, `binding_patch_changes_only_the_header_attribute`, `preview_does_not_render_header_attribute_entries_as_prose` | passed |
| Scenario: change a property from the document view | Entity revision changes; document source hash/bytes unchanged | `import_move_and_property_edit_preserve_identity_and_source_bytes` | passed |

### Requirement: Bounded and revisioned include resolution

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Local allowlists; depth/input/byte/time limits; reject remote/traversal/cycles/missing; preview pins dependency revisions and obeys current source availability | `resolve_import_includes`, `DocumentPolicy`, include dictionary, `include-unavailable` diagnostics | `include_traversal_remote_cycle_and_limits_fail_closed`, `unavailable_root_and_include_sources_are_reported_without_substitution`, `includes_pin_dependencies_and_historical_preview_uses_the_old_closure`; evaluation `documents/preview` | passed |
| Scenario: include escapes workspace | path normalization and symlink-safe working-file read | `include_traversal_remote_cycle_and_limits_fail_closed`, `symlinked_working_file_cannot_escape_the_workspace` | passed |
| Scenario: historical include preview | pinned closure + current availability overlay | `includes_pin_dependencies_and_historical_preview_uses_the_old_closure`; evaluation `documents/preview` case `historical-include-uses-pinned-source` | passed |

### Requirement: Restricted and sanitized preview

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| No network/executable extensions; escape active HTML/unsafe URLs/asset references; identify source revision/config/processor | `mneme-doc::preview`, fixed-tag renderer, `RenderConfig`, `PreviewArtifact` | `preview_escapes_active_content_and_unregistered_constructs`, `preview_cache_keys_cover_configuration_processor_dependencies_and_generation`; evaluation `documents/preview` case `sanitized-active-content` | passed |
| Scenario: active content in prose | escaped text and diagnostics | `preview_escapes_active_content_and_unregistered_constructs`; evaluation `documents/preview` case `sanitized-active-content` | passed |
| Scenario: unregistered custom macro | no execution; unsupported-macro diagnostic | `preview_escapes_active_content_and_unregistered_constructs` | passed |

### Requirement: Evidence refers to exact source revisions

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Evidence locations use document/source revision and validated byte span; included excerpts refer to origin; missing mappings are explicit | DocumentAnchor records, SourceRevision pins, exact spans | `anchors_are_scoped_to_the_current_document_source_revision`, `evidence_keeps_a_pinned_document_span_after_the_document_changes`, `repeated_includes_share_extraction_provenance`; evaluation `documents/anchors` | passed |
| Scenario: heading/body change after citation | old source revision retained and resolved by pin | `evidence_keeps_a_pinned_document_span_after_the_document_changes` | passed |
| Scenario: source revision unavailable | preview reports unavailable and omits substitute text | `unavailable_root_and_include_sources_are_reported_without_substitution` | passed |

### Requirement: Extraction preserves provenance and claim status

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Distinguish observations, proposals, and accepted assertions; extraction records source ancestry/configuration; generated/repeated copies do not become independent evidence | `ExtractionCandidate`, deduplicated spans, metadata excluded | `repeated_includes_share_extraction_provenance`, `preview_does_not_render_header_attribute_entries_as_prose`; evaluation `documents/anchors` case `repeated-include-single-provenance` | passed |
| Scenario: repeated included statement | one candidate with multiple occurrences and shared source pin | `repeated_includes_share_extraction_provenance`; evaluation `documents/anchors` case `repeated-include-single-provenance` | passed |

### Requirement: Document mutations use recoverable commits

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Base revision/idempotency; stale pre-commit conflict; post-commit recovery no duplicate revision; publication expected-bytes divergence | workspace coordinator; `replay_outcome` with a request fingerprint and `commit_bound`; publication drafts | `stale_candidate_conflicts_and_preserves_newer_document`, `repeated_save_with_the_same_key_returns_the_same_revision`, `publication_recovery_does_not_overwrite_an_external_edit`; evaluation `documents/conflicts` | passed |
| Scenario: interrupted staging before commitment | stale base preserves newer revision | `stale_candidate_conflicts_and_preserves_newer_document`; evaluation `documents/conflicts` case `binding-conflict-and-stale-base-refused` | passed |
| Scenario: interrupted publication after commitment | committed revision preserved; external edit diverges, no overwrite | `publication_recovery_does_not_overwrite_an_external_edit` | passed |

## Memory evaluation (`add-memory-evaluation`, archived)

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Versioned fixture/report schemas; passed, failed, skipped, and unimplemented are distinct; absent adapters are not passes | `cases` (fixture manifest and file), `summary::{Report, Status}`, `run` | `crates/mneme-eval/tests/harness.rs` (missing runner, failed/skipped cases, missing fixtures) | passed |
| Existing cores assessed before duplication | [implementation decisions](implementation-decisions.md#reuse-assessment) | Written assessment; no memory-ir source access or compatibility claim | passed for this capability's assessment task |
| Versioned backend-adapter and run-manifest descriptors | `runmanifest::{BackendAdapterDescriptor, RunManifest}` validation and round trips | `runmanifest::tests::*`; evaluation coverage row 1.2 | passed |
| Independently authored synthetic histories with expected evidence and unknown/unscored labels | `receipts::SyntheticHistory` validated base64 bytes, digests, spans, quotes, times, scopes, and explicit unknown/unscored reasons | `receipts::tests::*`; `fixtures/evaluation/histories/*.json` | passed |
| Extraction/retrieval/reading stage separation and oracle-evidence attribution | `interpretation::{StageStatus, evaluate_case}`; exact citation-span/byte checks; retrieval misses block reading attribution; unknown labels unscored | `evaluation/harness` cases `scorer-self-test-retrieval-miss-attribution`, `scorer-self-test-reader-failure-attribution`, `scorer-self-test-citation-span-failure`, `scorer-self-test-citation-byte-failure`, `scorer-self-test-unknown-label-unscored`, `scorer-self-test-extraction-evidence-failure`, `scorer-self-test-long-distractor-within-context-budget` | passed |
| Task-checkpoint resume and independent postconditions | `work::{evaluate_task, TaskEvaluation}`; read-only resume context; uncertainty for unobserved/unverified attempts; simulated action counter; independent postcondition gate | `evaluation/continuation` 5 cases | passed |
| Controlled baseline/ablation groups and optional external adapters | `comparisons::{compare_baselines, BaselineRun, ExternalBenchmarkAdapter}`; held-out splits; condition keys; explicit missing-baseline reasons; pinned data-use descriptors; `execution::check_baselines` validates measured runs | `evaluation/baselines` 10 cases including `executed-baseline-measured-comparison`; the `comparator-self-test-*` cases are fixture-level self-tests, the executed case measures production recall | passed |
| Report gates, per-case failures, quality metrics, budgets/costs, and sampled latency | `summary::{GateResult, QualityMetric, BudgetUsage, LatencySummary}`; budget overruns fail gates; sampled percentiles withheld below two samples | `evaluation/reporting` 8 cases | passed |
| The harness executes the system under test for `executed-history-*` cases | `mneme_eval::execution::run` commits a synthetic history through the production store and memory APIs, runs production recall per mode, answers with `mneme_eval::reader`, scores the result, replays the reader on oracle evidence, and writes measured runs | `evaluation/harness` cases `executed-history-measured-accuracy`, `executed-history-scope-confinement`; `execution::tests::run_manifest_names_the_history_mode_and_revision` | passed |
| Required case sets are pinned | `acceptance/required-capabilities.json` `cases` member; the harness fails a required suite on a missing declared case or an undeclared fixture case, and `scripts/loop-state.mjs` validates the member | `dropping_a_declared_case_from_a_pinned_fixture_fails_the_suite`, `dropping_a_declared_case_from_an_unpinned_fixture_fails_the_suite`, `an_undeclared_fixture_case_fails_the_suite` | passed |

## External retrieval benchmarks (`add-external-retrieval-benchmarks`, archived)

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Benchmark corpora are served by the production path | `mneme_eval::benchmark::recall::Scene`: one scratch workspace per question or scene, one `CommitCommand` of `SourceRevision` records built by `mneme_memory::build_source` (no path hint or entity), one `mneme_recall::Service` per scene | `recall::tests::rankings_resolve_to_document_positions`, `a_refused_query_is_a_failed_ranking`; `tests/benchmark.rs` `longmemeval_ranks_every_question_and_averages_the_answerable_ones`, `lmeb_ranks_only_the_scene_candidates` | passed |
| Runs pin their inputs and protocol | `benchmark::Report` embeds a retrieval-protocol `ExternalBenchmarkAdapter`, every input's size and SHA-256, binary version, retriever configurations with recall index and fusion versions | `longmemeval_ranks_every_question_and_averages_the_answerable_ones` (input digest), `identical_inputs_give_identical_rankings_and_metrics`; [reproduction commands](benchmarks.md#reproduce) | passed |
| Metrics follow the reference definitions | `benchmark::metrics`: literal ports of LongMemEval `eval_utils.py` and of the `pytrec_eval`/LMEB measures | `metrics::tests::*`; every per-query metric of the eight [recorded runs](benchmarks.md#agreement-with-the-reference-code) recomputed with the reference code | passed |
| A same-harness baseline sees identical inputs | `benchmark::bm25`: port of `rank_bm25` 0.2.2 `BM25Okapi` with the paper's and Mneme's tokens | `bm25::tests::*`; the reference `flat-bm25` aggregates reproduced on LongMemEval_S ([agreement](benchmarks.md#agreement-with-the-reference-code)) | passed |
| Failures and partial runs stay visible | per-query `status`/`reason`; `incompleteReasons`; `--limit` marks a run incomplete; `exclusions` keep excluded rows | `a_limited_run_is_incomplete`, `lmeb_queries_without_a_relevant_label_are_kept_but_not_averaged`, `a_candidate_missing_from_the_corpus_is_refused` | passed |
| Retrieval declarations carry no reader | `comparisons::{BenchmarkProtocol, ExternalBenchmarkAdapter::validate}` | `external_adapters_pin_a_reader_exactly_for_answer_runs` | passed |

## Lexical relevance (`add-weighted-lexical-ranking`, archived)

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Query terms are weighted by rarity | `engine::lexical_rank` and `bm25`: normalised BM25 sum (k1 1.2, b 0.25) over distinct query stems; `model::LexicalStatistics::idf` | `recall/ranking` case `rare-term-outranks-common-terms`; `model::lexical_statistics_tests::rarer_terms_weigh_more_and_every_weight_is_positive` | passed |
| Inflected forms match | `lookup::lexical_terms` (English Snowball stems via `rust-stemmers` 1.2.0) for documents and queries | `recall/ranking` case `inflected-forms-match`; `lookup::lexical_term_tests::terms_are_lowercase_stems_in_order_with_repeats` | passed |
| Ranking statistics come only from readable documents | `CachedIndex::new` computes `LexicalStatistics` from the index's own documents, which are scope-, authorization- and availability-filtered and cached under the index key | `recall/ranking` cases `other-scope-does-not-change-scores`, `forgotten-source-does-not-change-scores` (each with a control that must differ) | passed |
| An exact phrase still ranks first | weighted part below 1, plus 1 for a full-query phrase; `sort_rank` keeps identifier order for ties | `recall/ranking` case `exact-phrase-ranks-first` | passed |
| The index version names the weighting | `LEXICAL_INDEX_VERSION = "mneme-lexical-bm25-v2"` in every lexical mode report | reported in every [benchmark report](benchmarks.md) retriever configuration | passed |
| Same-term benchmark baseline (modified `external-retrieval-benchmarks`) | `benchmark::bm25::Tokenizer::MnemeTerms` reads `mneme_recall::lexical_terms`; retriever `bm25-mneme-terms` | `longmemeval_turns_are_scored_at_turn_and_session_level` | passed |

The `recall/ranking` cases were checked against three mutants of the scoring
(no rarity weighting, no stemming, no phrase bonus); each mutant failed exactly
the case written for it.

## Auxiliary rank fusion (`add-weighted-rank-fusion`, archived)

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Approximate matches have bounded influence | `mneme-recall` weighted reciprocal-rank contributions, k=60, version `weighted-rrf-k60-lex4-vector1-v2`; raw scores retained | required `recall/auxiliary` case `lexical-dominates-fuzzy`; production LongMemEval session/turn runs and SciFact against independent rank replay | passed; lexical-only remains better |
| Auxiliary retrieval remains usable without lexical matches | trigram weight 1 when no nonempty lexical ranking participates, otherwise 0.25 | required `recall/auxiliary` case `zero-lexical-vector-rescue`; existing `recall/fusion` cases unchanged | passed |

The frozen SciFact comparison passed its stated acceptance rule, with 22,500
per-query metrics checked independently. Means, paired intervals and the
shuffled-vector control are recorded in [Retrieval benchmarks](benchmarks.md#weighted-auxiliary-fusion).

## BEIR retrieval benchmarks (`add-beir-retrieval-benchmarks`, archived)

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Shared corpus is independent of relevance labels | `benchmark::beir` loads all documents once and uses qrels only in scoring | `ranks_the_full_shared_corpus_in_query_order_and_scores_graded_qrels`; actual `mneme eval benchmark beir` over all 5,183 SciFact abstracts | passed |
| Identity and judgments fail closed | corpus/query identity and qrel validation | `duplicate_corpus_and_query_ids_are_rejected`, `malformed_files_and_missing_qrels_references_are_rejected`, `conflicting_qrels_and_empty_relevant_sets_are_rejected`, `negative_relevance_scores_are_rejected` | passed |
| Reproducible graded retrieval evidence; partial runs remain incomplete | input digests, configuration, per-query rankings, metrics and status in the existing report | `a_limited_run_keeps_its_subset_and_is_incomplete`; CLI limited-run refusal and explicit `--allow-incomplete`; full SciFact test/reference comparison | passed |

## Image attachments (`add-image-attachments`, archived)

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Exact bounded source bytes; malformed input does not commit | `mneme-doc::images` validation, canonical import, request fingerprint and retained read | required `images/attachments` case `malformed-image-no-commit`; image module bounds, decode and idempotency regressions | passed |
| Pinned revision independent of external files | retained source pin and original blob bytes in HTML/native preview | required `retained-image-preview`; CLI/HTML and actual desktop reopen after the external PNG was renamed | passed |
| Caller scope precedes image disclosure | `ApiCommand::ImageRead`, CLI and MCP `mneme_image` share authorized retained access | required `scoped-agent-image-read`; real MCP subprocess returned exact PNG image content for the allowed pin | passed |
| Native/HTML previews are passive and current barriers invalidate pixels | bounded image loader, generation-fenced native cache, final read-generation check, unavailable marker | required `forgotten-image-withheld`; actual desktop forget cleared one cached image while independent shared bytes remained visible; historical CLI/MCP withheld the forgotten pin | passed |
| Descriptions remain attributed searchable text | captions remain authored AsciiDoc; image MIME bodies excluded from text indexing and completeness claims | required `caption-recall-is-text`; escaped caption rendered and typing during native import preserved through save/reopen | passed; no OCR or semantic visual retrieval |

The native proof used the release application at 1200×900 and 720×867 under
Xvfb; [UI evaluation](ui-evaluation.md#pinned-image-attachments) records its
scope. Source pins in prose are not typed evidence-ancestry edges. Forgetting
an image leaves the note/caption intact, and an independently live image source
may retain shared physical bytes; the retention receipt reports that limit.

## Datalog views (`add-datalog-views`)

Archived 2026-11-10 as
`openspec/changes/archive/2026-11-10-add-datalog-views`; the implemented
baseline is [`openspec/specs/datalog-views/spec.md`](../openspec/specs/datalog-views/spec.md).
Implemented in `crates/mneme-datalog` over committed workspace snapshots, with
the [engine evaluation](datalog-evaluation.md) recording the native profile and
the Cozo and memory-ir boundary decisions.

### Requirement: Pinned authorized evaluation context

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Build/query context pins revision, scope, schema, rule version, build identity, limits, and eligibility generation; current barriers apply | `BuildContext`, bound build identity, `DatalogService::build`, `query_loaded` | `positive_recursive_paths_are_scoped_to_the_pinned_revision`, `stale_builds_require_explicit_permission_and_publication_is_registered`, `build_identity_binds_limits_incomplete_extents_and_time`; evaluation `positive-recursive-and-scoped` checks status and scope only, so the pinned-field assertions rest on the crate tests | passed |
| Excluded scope cannot change rows or absence | scoped snapshot load before rule evaluation | `positive_recursive_paths_are_scoped_to_the_pinned_revision`; evaluation `datalog/rules` case `positive-recursive-and-scoped` | passed |

### Requirement: Validated versioned rule profiles

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Reject unsafe variables, forbidden operations, non-stratified negation, and schema mismatch before execution | `RuleBundle::validate`, `rules::validate` | `unsafe_forbidden_non_stratified_and_schema_rules_are_rejected` covers every rejection; the evaluation cases `generative-head-rejected` and `computed-body-recursion-refused` exercise only `unsafe-head-variable` | passed, with the eval cases narrower than their names |

### Requirement: Explicit relation completeness

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Negation and aggregates require declared-complete dependencies; incomplete, unknown, or truncated coverage yields explicit incomplete output | `Evaluation::coverage_status`, `build`/`evaluate_rule`, `update_derived_coverage` | `completeness_gates_negation_and_absent_results`, `aggregates_require_complete_inputs_and_return_counts`; evaluation `negative-requires-complete-extent` | passed |

### Requirement: Bounded execution and partial results

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Work, time, recursion-depth, row, and support bounds; cancellation; no exhaustive empty result after a bound | `Limits`, `Evaluation::charge`, fixpoint depth check, query row cap | `cancellation_timeout_and_row_caps_never_establish_absence`, `recursion_depth_exhaustion_is_partial_and_non_exhaustive`, `support_budget_truncation_is_explicit`, `terminal_failures_are_recomputed_and_never_published`; evaluation `datalog/limits` (3 cases) | passed for the crate paths; query-time cancellation is exercised only by the crate tests, not by an eval case |

### Requirement: Coherent versioned publication

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Publish only one snapshot after barrier validation; failed or stale builds cannot replace the registered projection | `DatalogService::publish`, `publish_build`, workspace projection registry | `invalid_or_stale_publication_never_replaces_the_registered_projection`, `explicit_forget_invalidates_builds_and_prevents_replay_rows`; evaluation `publication-recheck-rejects-stale-and-invalid` | passed |

### Requirement: Conditional derivation provenance

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Derivation names rule version, premises, revision/scope, and source availability; ancestry is deduplicated; support truncation is labelled | `Derivation`, `Premise`, `premises_for_binding`, `QueryRow::support_truncated`, `QueryResult::summary_value` | `positive_recursive_paths_are_scoped_to_the_pinned_revision`, `support_budget_truncation_is_explicit`, `query_summary_serialization_distinguishes_complete_incomplete_and_truncated`; evaluation `datalog/completeness` serialization case | passed |

### Requirement: Retraction preserves only eligible support

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Rule/retention changes invalidate projections; independent support survives; last support and explicit forget remove rows and block replay | `SourceSupport` evaluation, retention snapshot filtering, barrier checks in `publish`/`query_loaded` | `retraction_pruning_and_forget_update_datalog_support`, `explicit_forget_invalidates_builds_and_prevents_replay_rows`; evaluation forget case | passed |

### Requirement: One-way engine boundary

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Consume only canonical snapshot facts; reject Prolog callbacks, transient facts, and inferred commits | closed `Term`/`Literal` profile; `Literal::Forbidden`; no canonical writes in the service | `unsafe_forbidden_non_stratified_and_schema_rules_are_rejected`; engine evaluation boundary | passed for the supported profile |

### Requirement: Engine conformance before activation

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Selected profile passes snapshot, scope, bounds, completeness, provenance, and retraction suites; unsupported features fail explicitly | native profile documented in `docs/datalog-evaluation.md` | `datalog/rules` 4 cases, `datalog/completeness` 3, `datalog/limits` 3, all registered in `crates/mneme-eval/src/suites/mod.rs` | passed |

## Memory retrieval (`add-hybrid-recall`)

Archived 2026-11-10 as
`openspec/changes/archive/2026-11-10-add-hybrid-recall`; the implemented baseline
is [`openspec/specs/memory-retrieval/spec.md`](../openspec/specs/memory-retrieval/spec.md).
Implemented in `crates/mneme-recall` over committed scoped snapshots. The
[recall evaluation](recall-evaluation.md) records the selected lexical plan,
local token-vector comparison, fusion policy, and memory-ir boundary.

### Requirement: Authorized coherent recall context

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Serve one authorized revision/scope/generation; disclose requested and served revisions and index versions | `RecallService`, `RecallContext`, generation-fenced `IndexKey` | `scope_and_empty_search_do_not_claim_absence`, `stale_revision_disclosure_is_explicit`; evaluation `recall/scope` | passed |
| Excluded sources cannot enter candidates or ranking | scoped index over snapshot records | `scope_and_empty_search_do_not_claim_absence`; evaluation `excluded-scope-is-not-ranked` | passed |

### Requirement: Usable lexical baseline and optional modes

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Lexical/raw-episode recall works without embeddings | `crates/mneme-recall/src/lookup.rs::build_index`, `lexical_rank` | `lexical_source_quote_and_claim_keep_exact_provenance`; evaluation `recall/lexical` | passed |
| Structured/vector use and unavailability are explicit; fallback follows caller options | mode reports, `allow_fallback`, `allow_partial`, structured degradation | `structured_unavailable_uses_declared_lexical_fallback`; evaluation fallback case | passed |

### Requirement: Versioned index coverage and freshness

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Index declares revision/version/coverage; revisions are never mixed; stale serving needs permission | index version constants, `IndexCoverage`, one-snapshot service, stale check | `stale_revision_disclosure_is_explicit`; evaluation `recall/scope` | passed |

### Requirement: Search omission is not factual absence

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Execution, coverage, and exhaustiveness remain separate; empty top-k is not absence | `RecallExecution`, `ModeReport`, always-false recall absence | `scope_and_empty_search_do_not_claim_absence`, `cancellation_never_looks_successful`; evaluation `recall/lexical` case `empty-task-is-not-factual-absence` and `recall/budget` case `cancelled-or-timed-out-is-not-success` | passed |

### Requirement: Inspectable ranking and independent evidence

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Record origins/policy/versions, stable ties, and deduplicate shared ancestry | `FUSION_POLICY_VERSION` RRF k60, candidate ID ties, `independent_support` packing | `shared_ancestry_is_not_counted_as_independent_claims`, `independent_contradiction_survives_copied_descendants`; evaluation fusion cases | passed |

### Requirement: Bounded attributed context packing

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Enforce context/item/quote budgets; preserve exact source references; mark truncation/omission | `pack`, `source_excerpt`, span adjustment | `budget_truncation_keeps_source_span_and_reports_omissions`; evaluation budget case | passed |

### Requirement: Preserve assertion and temporal status

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Current/historical/inspection semantics retain lifecycle and separate time fields | `TemporalMode`, `ClaimStatus`, `selected_assertions` | `historical_inspection_preserves_superseded_unknown_time`; evaluation historical case | passed |

### Requirement: Explicit interruption and mode failure

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Time/result budgets, cancellation, and qualified partial results without absence | `max_time_ms`, cancellation flag, packing omissions, partial status | `cancellation_never_looks_successful` and `a_spent_time_budget_is_an_explicit_timeout`; evaluation `recall/budget` case `cancelled-or-timed-out-is-not-success` | passed |

### Requirement: Erasure-aware serving and rebuilds

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Recheck generation before delivery; clear warm caches; forget blocks replay; pruning removes quotes but retains eligible claims | generation retry and cache clear (`Service::recall` clears the index cache when the generation changes and retries once on a barrier error), snapshot rebuild, evidence availability | `forget_invalidates_warm_index_and_removes_source_candidates`, `source_pruning_keeps_claim_envelope_without_a_quote`, `the_barrier_retry_is_bounded`; evaluation scope cases | passed for forget, pruning and the retry bound; no test forces a mid-query barrier, so the pre-delivery recheck remains a documented limit |

### Requirement: Retrieved material remains data

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Retrieved text cannot change scope, tools, execution, or rule registration | `DataBoundary`, no execution path | `instruction-text-remains-data` retrieves the instruction-like episode and requires the response context (scope, requested and served revision) to be unchanged, no other-scope content in the candidates, exact quoted bytes, and the constant boundary flags | passed; there is no execution path to change tools or rule registration |

## Agent memory API (`add-agent-memory-api`)

Archived 2026-11-10 as
`openspec/changes/archive/2026-11-10-add-agent-memory-api`; the baseline is
[`openspec/specs/agent-memory-api/spec.md`](../openspec/specs/agent-memory-api/spec.md).
The [API evaluation](api-evaluation.md) documents session authorization,
transport, reuse, and operation limits.

| Requirement | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| One core API across CLI and stdio MCP | `ApiService`, `ApiCommand`, CLI/MCP adapters | API integration tests; `api/cli`, `api/mcp` | passed |
| Typed transport fidelity and protocol-clean stdout | tagged command/result documents; structured parse errors with diagnostics | `unsupported_schema_and_tag_failures_keep_their_codes_and_diagnostics`, `malformed_and_unknown_members_are_refused`; evaluation `api/errors` case `unsupported-version-no-mutation`, `api/mcp` case `mcp-unsupported-tag-is-structured` | passed |
| Authorization before reads, receipts, or mutation | `LocalSession` scope allowlist checked before dispatch; `mneme_memory::Access` in views; generation rechecks | `crates/mneme-api/tests/api.rs::scope_is_authorized_before_content_or_receipt_lookup` sends cross-scope recall, explain, resume, forget and proposal inspection and requires `denied` with no context and no mutation; evaluation `api/errors` case `cross-scope-denied-before-content` sends recall, explain, resume, proposal inspection and a record write | passed |
| Persistent idempotency and revision conflicts | `Memory::commit_at_base` and coordinator | `record_retries_are_idempotent_and_conflicts_are_structural`, `accept_retries_replay_and_a_stale_base_is_a_conflict`; evaluation `api/errors` case `idempotent-retry-and-changed-key-conflict` | passed |
| Recording preserves proposal status and data boundaries | record/accept/proposal.inspect | `record_refuses_decisions_and_lifecycle_revisions`, `proposal_inspection_reports_status_at_the_read_revision` | passed |
| Bounded recall with coverage/status/provenance, `context.at` and `budget` | recall handler over `RecallService`; result document members `context.at`, `budget` (`items`, `context-bytes`, `quote-bytes`, `work`, `time-ms`), candidate `support-limited`, evidence `eligible`; no measured duration in a document | `recall_reports_budget_use_and_the_evaluation_instant`; API recall tests; CLI/MCP suites | passed |
| Explain returns traceable support | explain over `MemoryView` | `explain_reports_spans_truncation_and_derivations`, `explain_returns_the_revision_it_evaluated` | passed |
| Revise preserves explicit transitions and history | decision + assertion revisions | `dispute_through_the_api_changes_lifecycle_and_preserves_history`, `accept_and_revise_check_the_from_state` | passed |
| Resume is read-only and separates attempts/outcomes | checkpoint view | `resume_reports_plan_uncertainty_and_pinned_revision` | passed |
| Forget reports logical and physical progress honestly | retention delegation and receipt | `forget_receipt_reports_replay_prevention_and_barrier` | passed |

## Workspace interface (`add-workspace-ui`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-workspace-ui`; the baseline is
[`openspec/specs/workspace-interface/spec.md`](../openspec/specs/workspace-interface/spec.md).
The local editing slice (tasks 1.1–1.5), shared
revision/scope/erasure state (task 2.1), bounded entity table (task 2.2),
bounded entity graph (task 2.3), claim/evidence inspection (task 2.4),
proposal decisions (task 3.1), checkpoint/resume context (task 3.2), recall
execution/cancellation feedback (task 3.3), and keyboard accessibility
(task 3.4) are implemented. The
[desktop UI evaluation](ui-evaluation.md) records the Rats
foundation, Nix source pin, native smoke, draft storage, and limitations.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Source editor and preview distinguish drafts from commits | drafts persisted under `.mneme-ui/drafts/<document id hex>.json` (outside committed content and registered as a `document-keyed-files` retention participant), revision/generation status, plain-text preview, rebase/discard/save-as-copy when the base moved | `draft_survives_restart_without_becoming_committed_source`, `invalid_draft_keeps_diagnostics_and_committed_state`, `a_draft_behind_an_unrelated_commit_rebases_instead_of_stranding`, `a_draft_that_conflicts_can_be_discarded_or_saved_as_a_copy`, `forget_drops_the_retained_draft_and_every_snippet` | passed with documented limits |
| Properties have explicit editing authority | typed edit/remove controls; unsupported values read-only | `property_edit_preserves_source_and_revalidates_stale_selection`, `unsupported_values_are_read_only_and_render_as_typed_data` | passed with documented limits |
| Mutations preserve intent and surface conflicts | persistent idempotency keys, external-edit refusal, post-commit outcome recovery | `save_is_idempotent_for_the_same_draft_intent_and_conflicts_on_external_edit`, `accepted_revision_survives_post_commit_fault` | passed with documented limits |
| UI intents revalidate canonical authority | canonical/component IDs remain distinct; stale revision/generation rejected before intents | `generation_change_invalidates_a_live_projection_selection`, `binding_change_is_an_explicit_source_edit_not_a_property_edit` | passed with documented limits |
| Views respect revision and current access policy | revision/scope/schema/rule/index/generation metadata; scoped document/source loading; preview/row/snippet invalidation and unavailable state | `opening_a_document_outside_the_view_scope_is_denied`, `erasure_invalidates_cached_preview_rows_and_snippets`, `view_metadata` assertions | passed with documented limits |
| Tables distinguish authored and derived values | bounded typed table with stable IDs, filter/sort/paging, explicit property mappings, computed read-only column, page-local ordering label | `table_pages_sort_the_full_result_and_label_that_coverage`, `table_computed_cells_are_read_only_and_authored_cells_use_explicit_mapping`, `table_panel_renders_bounded_rows_and_computed_cells` | passed with documented limits |
| Graphs are bounded provenance views | BFS entity graph with node/edge/depth bounds, stable IDs, relation provenance, node documents/assertions/evidence, truncation flags, non-existence disclaimer | `graph_bounds_nodes_and_depth_without_claiming_absent_edges`, `graph_panel_renders_nodes_edges_and_coverage` | passed with documented limits |
| Evidence and claim status remain inspectable | claim lifecycle/stance/origin, valid vs recorded time, decisions, exact source revision/span, retained excerpts, unavailable source states, deduplicated ancestry, corroboration, derivations, scope checks, explicit forgotten state | `claim_inspector_reports_times_spans_and_deduplicated_ancestry`, `claim_inspector_distinguishes_source_pruning_and_explicit_forget`, `claim_inspector_shows_retraction_separately_from_missing_source`, `inspector_panel_renders_times_status_and_corroboration` | passed with documented limits |
| Proposals and task checkpoints are not completed work | read-only proposal view with proposed change, evidence/base revision/affected entity/validation; explicit deterministic accept or retract; stale inspection conflicts without mutation | `proposal_inspection_does_not_mutate_and_accept_is_explicit`, `proposal_reject_is_explicit_and_retains_the_retracted_claim`, `stale_proposal_inspection_returns_an_actionable_conflict_without_mutation` | passed with documented limits |
| Checkpoint and resume context | read-only checkpoint list with goal/state/revisions; planned, attempted, observed, outcome, other and verified separation; unresolved-attempt warning; no execution path | `checkpoint_resume_separates_states_and_never_executes_an_attempt`, `checkpoint_panel_renders_uncertain_attempts_without_execution` | passed with documented limits |
| Execution status separate from result coverage | async lexical recall runner; explicit running/complete/partial/timeout/cancelled/failed status; served revision, exhaustive, absence, truncation, omissions, modes, top-k candidates; cancel token; superseded responses retained with own labels | `recall_session_suppresses_stale_responses_and_cancels_active_work`, `recall_panel_renders_timeout_and_coverage_separately` | passed with documented limits |
| Core interactions are keyboard operable without color or pointer | stable focus IDs and shortcuts, textual focus/status cues, labeled controls, graph/table keyboard selection, evidence return focus | `keyboard_shortcuts_cover_focus_save_recall_and_return`, `return_to_result_clears_evidence_and_sets_focus_target`, panel render tests | passed by crate tests; no `ui/*` acceptance case exercises keyboard operation |
| Workspace reads and commands run off the UI thread; results are matched by generation and one command runs at a time | `reads.rs` (`begin_read`, `apply_read`, one generation per panel) for the note listing, search, the revalidation probe, the claim/evidence and checkpoint inspectors and draft link resolution; `commands.rs` (`begin_command`, `cancel_work`, `apply_command`) for saves, refresh, draft reconciliation, property, binding, table-cell and proposal commits and note create/rename/archive/restore, each on a detached copy of the controller; a newer read, another note, Escape or a cache invalidation supersedes a read; a dispatched page fetch and a running transcription stop at their worker, while a command past its one commit transition or without a stop point is named as uncancellable; a second command is refused until the running one answers, and a late result never clears a newer command; outcomes are reported in the panel that started them; a controller adopted at another erasure generation clears the cached panes; tests and `--render-shell` run the same functions inline | `background_note_load_stages_the_screen_until_its_result_arrives`, `stale_background_result_keeps_the_newer_note_and_its_draft`, `background_save_stages_the_pending_state_then_applies_the_new_revision`, `text_typed_during_a_background_save_stays_a_draft`, `a_second_command_is_refused_while_one_is_in_flight`, `stopping_a_dispatched_fetch_kills_and_reaps_its_worker`, `a_stop_request_keeps_the_slot_until_the_command_answers`, `a_clip_past_its_commit_transition_cannot_be_cancelled`, `a_running_commit_cannot_be_cancelled_and_keeps_the_lock`, `a_late_result_does_not_end_a_newer_command`, `cancelling_with_nothing_running_says_so`, `save_result_for_another_note_does_not_replace_the_open_note`, `background_search_supersedes_an_older_query_and_escape_drops_a_pending_one`, `an_evidence_read_supersedes_a_pending_claim_read`, `erased_open_note_leaves_the_screen_in_the_background`, `a_read_in_flight_does_not_repopulate_a_pane_after_an_erasure_generation_change`, `a_command_that_crosses_an_erasure_generation_clears_cached_content`, `a_failed_refresh_clears_the_cached_panels_and_keeps_the_note`, `a_failed_table_cell_commit_is_reported_in_the_table_panel` | passed |

Native screen-reader support remains unsupported by the pinned Iced release.
The archived `ui/*` suites pass. Workspace reads and commands run in background
tasks; what stays on the UI thread is listed in the
[desktop evaluation](ui-evaluation.md#background-loading).

## Notes vault (`add-notes-vault`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-notes-vault`; the baseline is
[`openspec/specs/notes-vault/spec.md`](../openspec/specs/notes-vault/spec.md).
The [desktop UI evaluation](ui-evaluation.md) records the shell and rendering
limits.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Scoped vault inventory | `Documents::list_documents` (stable identity/revision/scope/title/path/entity, deterministic order); `Vault::notes` from the vault index under its 100,000-note bound, draft markers | `document_listing_is_deterministic_and_carries_scope`; `vault_lists_created_notes_deterministically_and_marks_drafts`, `vault_filters_by_scope`; `ui/notes` case `vault-lists-created-notes`; `ui/vault-index` case `backlinks-cover-a-large-vault` | passed |
| Note creation through the coordinator | validated title/slug; collision refusal; exact working file; `import_working_file` with deterministic key; idempotent recovery lookup | `note_creation_refuses_collisions_and_invalid_titles_without_committing`; `ui/notes` case `note-creation-refuses-collision`; `shell_creates_and_opens_a_note`, `shell_refuses_empty_and_duplicate_titles` | passed |
| Derived wiki links and backlinks | `mneme-notes::linking` parser skipping anchors, listing blocks, comments, monospace; normalized title/path resolution; unresolved/ambiguous labels; committed-source backlinks over every indexed note under the 512 KiB per-note bound | `wiki_links_skip_anchors_code_and_comments`; `links_and_backlinks_come_from_committed_sources_only`, `ambiguous_targets_are_reported_not_guessed`, `oversized_sources_are_skipped_and_labeled`; `ui/notes` cases `wiki-links-resolve`, `backlinks-are-committed-only` | passed |
| Rendered AsciiDoc-subset preview | `mneme-desktop::preview` blocks/spans for headings, paragraphs, lists with checklist boxes, code, quote, admonition, rule, tables with header rows, inline emphasis/monospace/links; line comments hidden; 512 KiB bound with explicit disable | `parses_headings_paragraphs_lists_and_code`, `parses_quotes_admonitions_and_rules`, `parses_inline_spans_and_wiki_links`, `comment_blocks_and_unsupported_macros_do_not_leak_content`, `a_table_takes_its_columns_from_the_first_row_and_an_implicit_header`, `checklist_items_carry_their_state_and_source_line`, `line_comments_are_hidden_and_keep_the_paragraph_together`; `ui/notes` cases `preview-parses-subset`, `preview-inline-spans`; `ui/editor` case `tables-preview-with-headers` | passed |
| Three-pane notes shell | persistent sidebar/editor/preview/context layout; note switching keeps vault; unavailable note clears dependent panes; `--document` optional | `notes_shell_renders_sidebar_editor_and_context`; `shell_creates_and_opens_a_note`; `save_conflict_keeps_the_draft_and_rendered_preview` | passed; the recorded Xvfb review with link navigation was a manual observation and left no artifact |
| Vault interaction and failure states | Ctrl+P/Ctrl+N/Ctrl+E/Ctrl+S; draft conflict retention; unresolved/ambiguous/incomplete labels; scope denial keeps the previous authorized view | `preview_link_opens_the_resolved_note`, `save_conflict_keeps_the_draft_and_rendered_preview`, `out_of_scope_documents_are_denied`; `ui/notes` case `out-of-scope-note-denied` | passed with documented limits |

## Note management (`add-note-management`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-note-management`; the baseline is
[`openspec/specs/note-management/spec.md`](../openspec/specs/note-management/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Rename preserves document identity and source | optional `MoveRequest.title` committed with the path; empty title and path collision refused; working file relocated | `move_can_rename_title_without_changing_identity_or_source`, `move_refuses_an_empty_title_without_a_commit`; `rename_preserves_identity_source_and_working_file`; `ui/note-management` cases `rename-preserves-identity-source`, `rename-collision-refused`; shell `shell_rename_updates_title_path_and_identity`, `shell_refuses_rename_or_archive_with_a_draft` | passed |
| Reversible archive and restore | `archive/` path moves with identity/source preserved; archived hidden by default with count and toggle; destination collision refused | `archive_and_restore_are_reversible_path_moves`, `archive_collision_is_refused_without_overwriting`; `ui/note-management` cases `archive-restore-reversible`, `archive-collision-refused`; shell `shell_archive_and_restore_move_the_note_path` | passed |
| Bounded committed-source search | `mneme-notes::search` over every indexed note: title/path/source substring matching, strongest-field hit, match count, bounded snippet, 200-char query/20-result/512 KiB bounds, skipped and non-exhaustive labels, submit-only | `search_matches_title_path_and_committed_source_with_snippets`, `search_bounds_are_labeled_and_oversized_sources_are_skipped`; `ui/note-management` cases `search-title-path-source`, `search-bounds-labeled`, `search-scope-isolated`; `ui/vault-index` case `search-examines-every-note`; shell `shell_content_search_opens_a_hit` | passed with documented limits |

## Vault index (`add-vault-index`, archived)

Archived 2026-11-14 as
`openspec/changes/archive/2026-11-14-add-vault-index`; the baseline is
[`openspec/specs/vault-index/spec.md`](../openspec/specs/vault-index/spec.md).
The measurements are in the change's design.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| One catalog read per revision | engine `DocumentReads` session (`current_reads`, `list_sources_in`, targeted pinned-source history); `VaultCatalog` adapter over `ports::CatalogSource`; `NoteIndex` labelled by revision, generation and scope | engine `document_reads_answer_exactly_as_the_full_retained_history`, `a_scoped_source_listing_reads_only_its_scope`; `ui/vault-index` case `index-applies-scope-and-erasure` | passed |
| Exhaustive, labelled backlinks and search | backlinks and search over every indexed note; 100,000-note, 512 KiB and 20-hit bounds with truncated, skipped and exhaustive labels | `mneme-notes` index and search unit tests; `ui/vault-index` cases `backlinks-cover-a-large-vault`, `search-examines-every-note`, `skipped-source-labels-backlinks`; a 500-note index cap fails both large-vault cases | passed |
| Index currency | shell index refreshed after commits and observed revisions, dropped on an erasure-generation change; a superseded catalog read is discarded | `an_index_read_in_flight_does_not_repopulate_after_an_erasure_generation_change`; `ui/vault-index` case `commit-refreshes-backlinks` | passed |
| Functional core behind a port | `crates/mneme-notes` with no I/O; `core_source_scopes` in both Octet profiles | strict Octet clean; full-catalog Octet with the core scope declared, every finding in an accepted family | passed |
| Uncapped, virtualized vault list | `listing::window` over fixed-height rows with spacers; sidebar viewport tracking | `mneme-notes` window tests; `ui/vault-index` case `list-window-covers-viewport`; Xvfb scroll to the last of 1,000 notes | passed |
| Note opens without repeated startup recovery | `OpenRecovery::Publications` for notes opened through a vault whose startup recovery succeeded | `startup_recovery_runs_when_the_controller_opens_the_workspace`; `ui/vault-index` case `note-open-skips-repeated-startup-recovery` | passed |

## Note editing (`add-editor-essentials`, archived)

Archived 2026-11-14 as
`openspec/changes/archive/2026-11-14-add-editor-essentials`; the baseline is
[`openspec/specs/note-editing/spec.md`](../openspec/specs/note-editing/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Undo and redo | `mneme_notes::editing::undo::Stack` (word, delete, break, paste and shell steps; 500 steps, 16 MiB); shell Ctrl+Z, Ctrl+Shift+Z, Ctrl+Y persisting restored text as the draft | `undo` unit tests; `undo_and_redo_step_through_words_and_persist_each_step_as_the_draft`; `ui/editor` case `undo-groups-words-and-restores-exact-text` | passed |
| Find and replace | `editing::find` (case modes, no overlap, one-line queries, 10,000-match label, line endings kept); Ctrl+F bar with navigation, replace one and replace all as one undo step | `find` unit tests; `find_selects_matches_in_order_and_replace_all_is_one_undo_step`; `ui/editor` case `find-counts-and-replaces-by-case` | passed |
| Source highlighting | `editing::highlight::scan` with block state; shell `SourceHighlighter` and theme formats | `highlight` unit tests; `the_source_highlighter_resumes_block_state_from_a_changed_line`; `ui/editor` case `highlight-labels-asciidoc-constructs`; Xvfb review | passed |
| Link completion | `editing::completion` context and ranking over the vault index; Tab, Enter, Up, Down, Escape bindings | `completion` unit tests; `link_completion_offers_vault_titles_and_inserts_the_chosen_one`; `ui/editor` case `link-completion-uses-the-vault-index` | passed |
| Autosave | `editing::autosave::decide`; shell tick counting while a draft exists | `autosave` unit tests; `autosave_commits_a_draft_only_after_typing_pauses`, `autosave_holds_a_draft_based_on_an_older_revision`; `ui/editor` case `autosave-waits-for-a-pause-and-holds`; Xvfb autosaved commit | passed |
| Checklist toggles | `editing::tasks::toggle` rewriting one byte; preview boxes toggling their line | `tasks` unit tests; `a_preview_checkbox_toggles_its_source_line_as_an_undoable_draft_edit`; `ui/editor` case `checklist-toggle-commits-only-the-box` | passed |

## Markdown notes (`add-markdown-notes`, archived)

Archived 2026-11-14 as
`openspec/changes/archive/2026-11-14-add-markdown-notes`; the baseline is
[`openspec/specs/markdown-notes/spec.md`](../openspec/specs/markdown-notes/spec.md).
The engine half is `mneme_doc::markdown` at `OnixResearch/mneme-core`
`ea7e6726d55ad569d67b52948226f0222f1701f1`.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| The path chooses the note format | `mneme_doc::markdown::is_note_path`; `mneme_notes::Format::of_path` | engine `note_paths_are_recognized_by_extension`; `the_extension_chooses_the_format_like_the_engine`; `ui/markdown` case `the-path-extension-chooses-the-format` | passed |
| Markdown titles and bindings come from front matter | `markdown::parse_header` routed from the engine's source header | engine `front_matter_supplies_title_and_binding_before_the_first_heading`, `invalid_and_repeated_bindings_are_refused`; `ui/markdown` case `the-engine-titles-notes-and-keeps-literal-lines` | passed |
| Markdown sources have no includes or anchors | include resolution, anchor scanning and extraction routed by path; `text/markdown` media type | engine `markdown_notes_bind_through_front_matter_and_keep_links_as_text`, `paragraphs_skip_front_matter_code_headings_tables_and_rules` | passed |
| Markdown binding patches only front matter | `markdown::patch_entity` verified by re-parsing | engine `the_binding_patch_inserts_replaces_and_removes_only_its_line` and the import binding test | passed |
| Restricted Markdown preview in the engine | `markdown::render` within the preview budget; processor `mneme-doc/0.3` | engine `the_preview_renders_blocks_and_escapes_everything_else`, `unmatched_markers_render_literally_and_output_is_bounded` | passed |
| Wiki links follow the note's syntax | `linking::wiki_links(source, format)`; the index parses each note in its format | `markdown_links_skip_fences_but_not_rules_or_commas`, `each_note_links_in_its_own_format_and_the_majority_format_is_preferred`, `markdown_notes_are_created_linked_and_renamed_within_their_format`; `ui/markdown` case `wiki-links-follow-the-note-syntax` | passed |
| Markdown reading view | `preview::parse_in` and the `preview::markdown` reader | `blocks_cover_headings_lists_tasks_code_quotes_tables_and_rules`, `inline_markup_links_and_escapes`, `unmatched_markers_scan_linearly`, `a_lone_image_line_keeps_its_pinned_target_and_escaped_caption`; `ui/markdown` cases `the-reading-view-renders-blocks`, `checklist-toggle-commits-only-the-box`; Xvfb review | passed |
| Notes are created and renamed within a format | format picker defaulting to `NoteIndex::preferred_format`; `Vault::create_note(title, format)`; rename refusal; image lines in the note's syntax | `markdown_notes_are_created_linked_and_renamed_within_their_format`; `ui/markdown` cases `rename-keeps-the-note-format`, `new-notes-follow-the-majority-format`; Xvfb creation from the picker | passed |
| Source highlighting (modified) | `highlight::LineState::start(format)`; the shell highlighter's format setting | `markdown_lines_follow_markdown_syntax`, `a_markdown_fence_closes_only_with_its_own_character_at_least_as_long`, `the_source_highlighter_resumes_block_state_from_a_changed_line`; `ui/markdown` case `highlighting-labels-constructs` | passed |

## Folder vaults (`add-folder-vaults`, archived)

Archived 2026-11-14 as
`openspec/changes/archive/2026-11-14-add-folder-vaults`; the baseline is
[`openspec/specs/folder-vaults/spec.md`](../openspec/specs/folder-vaults/spec.md).
The engine half is `mneme_store::payload::WorkingTree` and
`Workspace::create_for_folder` at `OnixResearch/mneme-core`
`df14bc41b8fe0a50c409367b23c6f49772281acb`.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| A folder opens in place | `Vault::ensure_folder`, `--folder`; the folder walk lists `.md`, `.markdown` and `.adoc` files outside hidden directories | `a_folder_vault_imports_files_in_place_and_follows_external_edits`; `ui/folder-vault` case `a-folder-opens-in-place`; Xvfb review | passed |
| Hidden paths are never working files | `WorkingTree::admits` on every working path; walks skip hidden directories | engine `a_folder_workspace_keeps_notes_in_place_and_never_touches_hidden_paths` | passed |
| Edits made elsewhere are imported | `mneme_notes::vault::scan::plan` over the walk and the index's source digests; `Vault::sync_folder` in batches with per-file fallback; sync at open and every third revalidation tick | `a_walk_sorts_files_into_added_changed_missing_and_unreadable`, `an_unchanged_file_keeps_its_digest_and_a_changed_one_is_read_again`; `ui/folder-vault` case `external-edits-are-imported`; Xvfb external edit and new file | passed |
| Mneme's own writes are not read back | pending publications resumed before the walk; paths with a pending or failed newest publication skipped | `ui/folder-vault` case `own-writes-are-not-imported-again`; the save step of the desktop integration test | passed |
| Refused files are reported until they change | `Scan::refusing` remembers the refused digest | `ui/folder-vault` case `a-refused-file-is-reported-until-it-changes` | passed |
| Links may name a note by its file name | the resolver's file-name fallback | `a_file_name_resolves_only_when_no_title_or_path_matches`; `ui/folder-vault` case `obsidian-links-resolve-by-file-name`; Xvfb review | passed |

## Note navigation (`add-note-navigation`, archived)

Archived 2026-11-14 as
`openspec/changes/archive/2026-11-14-add-note-navigation`; the baseline is
[`openspec/specs/note-navigation/spec.md`](../openspec/specs/note-navigation/spec.md).
The engine half is `Documents::move_with_updates` at `OnixResearch/mneme-core`
`12386de34ea01b950569384aa358c5bb43f87e62`.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Notes open from a quick switcher | `mneme_notes::listing::ranking::{score, summaries}`; the navigation picker (Ctrl+O) | `summaries_rank_titles_above_paths_and_archived_last`, `the_switcher_opens_the_best_match_and_the_palette_runs_a_command`; `ui/navigation` case `the-switcher-ranks-titles-then-paths`; Xvfb review | passed |
| Commands run from a palette | `navigation::commands` ranked by `ranking::labels` (Ctrl+K, Ctrl+Shift+P); arrows claimed while a picker is open | `the_switcher_opens_the_best_match_and_the_palette_runs_a_command`; Xvfb review with arrow selection | passed |
| Back, forward and tabs follow the notes opened | `mneme_notes::listing::history::{Trail, Tabs}`; Ctrl+Alt+Left/Right, Ctrl+W and the tab strip; closing the only tab releases the editor without discarding its draft | `back_forward_and_tabs_follow_the_notes_opened`, `closing_the_only_tab_fences_delivery_and_preserves_the_draft`; `ui/navigation` case `back-forward-and-tabs-follow-visits`; [Xvfb last-tab close and reopen](live-dictation.md#native-editor-target-changes) | passed |
| Folders and tags organize the list | `mneme_notes::listing::tree::rows` cached by the shell; `linking::tags::of_source` recorded per note; `NoteIndex::{tags, tagged}` | `folders_come_first_by_name_then_titles_and_collapse_hides_rows`, `tags_are_counted_across_the_index_and_select_what_carries_them`, `folders_and_tags_narrow_the_sidebar`; `ui/navigation` cases `folders-come-before-notes-and-collapse`, `tags-are-counted-and-select-notes`; Xvfb review | passed |
| Headings outline a note and links name them | `mneme_notes::editing::outline::{headings, find}`; the Outline tab; heading targets kept by the Markdown preview | the `outline` unit tests, `embeds_show_the_named_section_and_heading_links_move_the_caret`; `ui/navigation` case `headings-outline-a-note-and-links-name-them`; Xvfb outline jump and heading link | passed |
| Embeds show a note in place | `Block::Embed`; `mneme_desktop::preview::transclusion::{of_blocks, resolve}` | `a_lone_embed_line_is_an_embed_and_wiki_links_keep_their_heading`, `embeds_show_the_named_section_and_heading_links_move_the_caret`; `ui/navigation` case `embeds-show-a-note-or-one-section`; Xvfb review | passed |
| A rename relinks in one revision | `linking::rewrite::retarget`; `Vault::link_updates` into `Documents::move_with_updates` | engine `a_move_and_the_link_updates_it_needs_commit_in_one_revision`; `renaming_a_note_points_every_link_at_its_new_title_in_one_revision`; `ui/navigation` case `a-rename-points-every-link-at-the-new-title`; Xvfb rename rewriting the files | passed |
| Deletion forgets a note after confirmation | `Vault::delete_note` (retention `Forget`); draft discarded first; the forgotten controller is cleared before loading the next note; incomplete cleanup reports its operation ID | `deleting_the_open_note_asks_first_then_opens_another`, `a_background_deletion_reloads_the_list_after_opening_the_next_note` (metadata delivery interleaving), `forgetting_with_a_divergent_working_copy_reports_incomplete_cleanup`; [Xvfb active-session cleanup](live-dictation.md#native-cancel-and-active-session-forgetting) | passed for observed managed locations |

## Notes-first surface (`add-notes-first-surface`, archived)

Archived 2026-11-14 as
`openspec/changes/archive/2026-11-14-add-notes-first-surface`; the baseline is
[`openspec/specs/notes-first-surface/spec.md`](../openspec/specs/notes-first-surface/spec.md).
The change is app-only.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| The note shows itself first | "Saved"/"Unsaved" badge; image form behind "Attach image…"; draft versions behind "Find draft versions…" or once they report; revision and generation in the note footer | `shell_renders_each_panel_content_the_acceptance_suite_credits` (each on-demand panel changes the render), `shell_views_identify_the_erasure_generation`; Xvfb review | passed |
| Links read as notes | link rows name the resolved note; coverage worded by exhaustiveness | `shell_renders_each_panel_content_the_acceptance_suite_credits` (the links panel); Xvfb review | passed |
| Proposals wait in an inbox | `ViewReader::inbox`, `Vault::inbox`; `listing::inbox::pending`; the Inbox button and pane | `the_inbox_lists_proposals_and_what_other_actors_recorded`, `proposals_come_newest_first_and_are_bounded`; `ui/inbox` cases `proposals-wait-in-the-inbox`, `long-lists-are-bounded`, `elapsed-time-reads-in-words`; Xvfb review | passed |
| A proposal is decided from the inbox | the review card over the claim inspector; `navigation::{before_decision, after_decision}` | `the_inbox_reviews_a_proposal_and_drops_it_once_decided`; `ui/inbox` case `a-decision-takes-a-proposal-out`; Xvfb accept and reject with a reason | passed |
| Other actors' activity is listed | `listing::inbox::{feed, sentence}`; decided claims reported by their decision | `the_feed_leaves_out_the_reader_and_words_each_event`, `the_inbox_lists_proposals_and_what_other_actors_recorded`; `ui/inbox` case `activity-leaves-out-the-reader`; Xvfb review | passed |
| The inbox follows the vault | `ReadKind::Inbox` kept across note switches, superseded on erasure; read at boot, when shown and after an outside change | `the_inbox_reviews_a_proposal_and_drops_it_once_decided` (startup read); Xvfb: agent commits while the window ran raised the count to 3 | passed |

## Paste and drop (`add-paste-and-drop`, archived)

Archived 2026-11-14 as
`openspec/changes/archive/2026-11-14-add-paste-and-drop`; the baseline is
[`openspec/specs/paste-and-drop/spec.md`](../openspec/specs/paste-and-drop/spec.md).
The change is app-only, adds the `arboard` clipboard crate, and closes
[#23](https://github.com/OnixResearch/mneme/issues/23).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Dropped images are attached | `notes::intake::transfer::classify`; the drop subscription; `handle_drop`; the queue and `start_queued_images`; the batched `ImageImport` | `files_are_sorted_by_extension_without_case`, `dropped_images_attach_in_order_after_the_open_part_as_one_edit`; `ui/attach` case `files-are-sorted-by-kind`; Xvfb drag-and-drop from a drag source | passed |
| Attached images follow the caret's part | `outline::insert_part`; `apply_image_import` through `replace_source` | `a_part_is_inserted_after_the_part_holding_the_line`, `dropped_images_attach_in_order_after_the_open_part_as_one_edit`, `image_import_appends_to_edits_made_in_flight_without_saving_the_note`; `ui/attach` case `images-go-after-the-part-holding-the-caret` | passed |
| Pasting takes images and copied files | the paste key binding; `paste_held`; `paste_text`; `notes::intake::transfer::read_clipboard` and `png` | `rgba_pixels_encode_as_png_within_the_bound`, `a_pasted_image_attaches_and_pasted_text_goes_into_the_open_part`; `ui/attach` case `clipboard-pixels-encode-as-png-within-the-bound`; Xvfb clipboard image, copied file and text | passed |
| Dropped note files are opened or imported | `open_dropped_note`; `NoteInstruction::ImportFile`; `Vault::import_note` | `a_dropped_note_file_from_elsewhere_becomes_a_new_note`; `ui/attach` case `a-note-file-from-elsewhere-becomes-a-note` | passed |

## Rendered editing (`add-rendered-editing`, archived)

Archived 2026-11-14 as
`openspec/changes/archive/2026-11-14-add-rendered-editing`; the baseline is
[`openspec/specs/rendered-editing/spec.md`](../openspec/specs/rendered-editing/spec.md).
The change is app-only and closes [#22](https://github.com/OnixResearch/mneme/issues/22).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| A note is read and written in one rendered view | `views::rendered_body`, `rendered_parts`, `part_editor`; `EditorMessage::EditPart` | `editing_a_rendered_part_changes_only_its_lines`, `native_preview_renders_decoded_rgba_through_iced_image_widget`, `shell_renders_each_panel_content_the_acceptance_suite_credits`; Xvfb Markdown and AsciiDoc notes | passed |
| Parts keep blocks whole | `outline::parts`; `preview::parse_parts` | `markdown_parts_keep_fences_front_matter_and_lists_whole`, `asciidoc_parts_keep_headers_blocks_and_their_leads_whole`; `ui/rendered` cases `markdown-parts-keep-blocks-whole`, `asciidoc-parts-keep-blocks-whole`, `parts-render-as-the-whole-note`, `checklist-boxes-toggle-their-own-line` | passed |
| Editing a part edits the note | `part_action` through `handle_edit`; `follow_caret` after every persisted change | `undo_restores_edits_in_two_parts_newest_first`, `finding_text_opens_the_part_that_holds_it`, `a_plain_character_is_still_typed_and_is_not_a_shortcut`, `a_control_digit_chord_is_a_shortcut_and_is_not_typed_into_the_editor`; Xvfb typing, autosave and a checkbox | passed |
| Moving between parts | `step_part`; Escape; `EditEnd` with `is_appending` | `arrows_leave_a_part_at_its_edges`, `a_blank_line_opens_on_its_own_and_writing_there_makes_a_new_part`, `writing_below_the_last_part_starts_a_new_part`; Xvfb arrows, Escape and writing below the note | passed |
| The whole source stays one step away | `toggle_source`; Ctrl+E; palette | `escape_closes_the_part_and_the_source_view_keeps_the_caret`, `the_switcher_opens_the_best_match_and_the_palette_runs_a_command`; Xvfb Ctrl+E both ways | passed |

## Vault sync (`add-vault-sync`, archived)

Archived 2026-11-14 as `openspec/changes/archive/2026-11-14-add-vault-sync`;
the baseline is
[`openspec/specs/vault-sync/spec.md`](../openspec/specs/vault-sync/spec.md).
The change is app-only; [sync](sync.md) holds the design and the later slices.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Copies a sync tool keeps are conflicts | `vault::sync::copy_of` and `compare`; the scan plan's `conflicts`; `Vault::review_folder_changes` | `copies_a_sync_tool_left_are_compared_and_settled`; `ui/sync` cases `copies-are-recognised-by-name`, `a-sync-reports-copies-instead-of-importing-them` include iCloud Drive and OneDrive names with same-folder originals | passed |
| A conflict is settled by one choice | `Vault::settle_conflict`; `NoteInstruction::Settle`; the Inbox's conflict cards | `copies_a_sync_tool_left_are_compared_and_settled`, `the_inbox_lists_and_settles_what_a_sync_tool_left`; `ui/sync` cases `a-conflict-is-settled-three-ways`, `unsaved-changes-and-other-files-are-not-settled`; Xvfb use-the-other and keep-both | passed |
| A conflict decision is bound to its comparison | `ConflictReview`, `Vault::settle_conflict` and the Inbox refresh | `an_updated_copy_cannot_be_discarded_from_an_old_comparison`, `accepting_the_other_version_refuses_changes_to_either_side`, `restoring_the_same_bytes_does_not_restore_the_reviewed_revision`, `a_copy_edited_during_publication_stays_after_the_reviewed_text_commits` | passed |
| Unfinished merges are listed | `vault::sync::has_merge_markers`; `NoteIndex::unmerged`; the Inbox section | `merge_markers_need_all_three_lines_outside_code`, `the_inbox_lists_and_settles_what_a_sync_tool_left`; `ui/sync` case `unfinished-merges-are-listed`; Xvfb open and resolve | passed |
| The workspace stays on its device | `Vault::ensure_folder`, `folder::protection`, `Vault::ignore_workspace` and the sidebar warning | `the_workspace_line_is_added_once`, `a_cloud_warning_survives_one_unwritable_ignore_path`, `ui/sync` case `the-workspace-is-kept-out-of-git-and-syncthing`, Xvfb Dropbox warning | passed |
| A missing working file has two explicit recovery choices | `MissingFile`, `Vault::restore_missing_file`, `Vault::forget_missing_file` and the Inbox | `a_missing_file_can_be_restored_without_a_revision_and_forgetting_blocks_replay`, `forgetting_a_missing_note_needs_its_own_confirmation`, `ui/sync` case `a-missing-file-can-be-restored-or-forgotten`, Xvfb Inbox restore with byte comparison | passed |

## Desktop reach (`add-desktop-reach`, archived)

Archived 2026-11-14 as `openspec/changes/archive/2026-11-14-add-desktop-reach`;
the baseline is
[`openspec/specs/desktop-reach/spec.md`](../openspec/specs/desktop-reach/spec.md).
The change is app-only; [packaging](packaging.md), [accessibility](accessibility.md)
and [mobile](mobile.md) hold the guide and the assessments.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| macOS has an application bundle | the Darwin `postInstall`; `packaging/macos/Info.plist`; the `macos-bundle` check | the `macos-bundle` flake check, which fails when the executable is renamed; `ui/reach` case `the-macos-bundle-runs-the-installed-binary`; on 2026-11-15 `nix build .#desktop` built the bundle on an Apple Silicon Mac and `open` started it with one window on screen ([packaging](packaging.md#macos)) | passed on Linux; built and run on a Mac by hand |
| The interface zooms | `design::Zoom`; `change_zoom`; the window-size subscription and startup read; shortcuts and palette commands | `keyboard_shortcuts_cover_tabs_notes_commit_and_cancel`; `ui/reach` case `zoom-steps-within-the-window`; Xvfb zoom to 150% and the refusal beyond | passed |
| Text is readable | the light palette; `badge_colors`; `check_palette` | `ui/visual` case `theme-tokens`; `ui/reach` case `every-text-color-is-readable-in-both-themes`; Xvfb light theme | passed |

## Structured views (`add-structured-views`, archived)

Archived 2026-11-14 as
`openspec/changes/archive/2026-11-14-add-structured-views`; the baseline is
[`openspec/specs/structured-views/spec.md`](../openspec/specs/structured-views/spec.md).
The change is app-only.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Notes carry properties | `vault::properties::of_source`; the index's per-note properties; the Properties tab | `front_matter_fields_lists_and_kinds_are_read`, `asciidoc_header_attributes_end_at_the_first_blank_line`; `ui/structured` case `properties-are-read-and-written`; Xvfb review | passed |
| Properties are edited as source | `vault::properties::{set, remove}`; `navigation::structured` through `editing::replace_source` | `writing_replaces_adds_creates_and_removes_entries`, `properties_are_edited_added_and_removed_as_source_edits`; Xvfb edit, add and remove | passed |
| Views show notes as tables and boards | `listing::query::{parse, run}`; `Block::View`; `preview::queries::of_blocks`; table and board rendering; palette templates | `a_table_filters_sorts_and_fills_its_columns`, `a_board_orders_named_lanes_then_others_then_unset`, `a_malformed_view_is_refused_with_its_line`, `a_lone_embed_line_is_an_embed_and_wiki_links_keep_their_heading`; `ui/structured` cases `a-table-view-filters-sorts-and-fills-columns`, `a-board-groups-notes-into-lanes`, `a-malformed-view-is-refused`, `view-fences-become-views`; Xvfb review | passed |
| A board card moves by its property | open note through the editor; other notes through `Vault::set_property` | `a_board_card_moves_another_note_to_the_next_lane`, `setting_another_notes_property_commits_it_unless_it_has_a_draft`; `ui/structured` case `a-card-moves-by-committing-its-property`; Xvfb move rewriting the note's file | passed |
| The link graph is drawn | `listing::graph::{around, whole}` and the layout; `notes::graph::Canvas` | `a_neighbourhood_grows_by_links_in_either_direction`, `the_whole_vault_puts_the_most_linked_first_and_lays_out_in_the_unit_square`, `a_view_block_is_inserted_and_the_graph_follows_the_open_note`; `ui/structured` case `the-graph-follows-links`; Xvfb both scopes, click and zoom | passed |

## Desktop visual system (`add-desktop-visual-system`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-desktop-visual-system`; the baseline is
[`openspec/specs/desktop-visual-system/spec.md`](../openspec/specs/desktop-visual-system/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Coherent application themes | custom dark/light palettes, derived canvas/card/raised surfaces, muted/faint text, runtime header switch; presentation-only | `both_themes_keep_primary_text_readable`; `ui/visual` case `theme-tokens`; `theme_toggle_preserves_note_draft_and_projection`; `notes_shell_renders_in_both_themes` | passed |
| Component style variants | primary/secondary/ghost/selectable buttons, input/editor focus borders, cards, badges, quotes, admonitions, rules, thin scrollbars; hover/pressed/disabled differ and selected rows keep a marker | `button_variants_have_distinct_states`, `selected_rows_use_the_accent_surface`, `inputs_and_editor_show_focus`; `ui/visual` case `theme-tokens` | passed with documented limits |
| Layered shell layout | header bar plus three rounded cards; Memory becomes a full-width workbench in the main pane; all controls/status/shortcut text retained | `notes_shell_renders_sidebar_editor_and_context` asserts the sidebar, editor and context regions of the real shell; `ui/visual` case `shell-render-both-themes` renders the shell in both themes | passed by the shell render test; the recorded dark/light Xvfb review was manual and left no artifact |
| Reading-view typography | type scale for title/headings/body, monospace listings on a raised surface, accent quote rule, warning admonition surface | `parses_headings_paragraphs_lists_and_code`; `parses_quotes_admonitions_and_rules` | passed by the parser tests; the typography review itself was a manual observation |

## Desktop launcher (`add-desktop-launcher`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-desktop-launcher`; the baseline is
[`openspec/specs/desktop-launcher/spec.md`](../openspec/specs/desktop-launcher/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Zero-configuration desktop startup | `Vault::ensure` bootstraps missing/empty roots and refuses non-empty non-workspaces; first-run empty state names the vault and prompts for a note | `ensure_creates_a_missing_workspace_and_refuses_a_non_empty_directory`; `ui/launcher` cases `ensure-creates-workspace`, `ensure-refuses-non-empty` | passed; the recorded zero-argument Xvfb first-run was manual and left no artifact |
| Deterministic default workspace and scope | ordered resolution (explicit, env, XDG, home, local) via `workspace_path_for`; `user:default` scope | `workspace_path_resolution_prefers_explicit_then_xdg_then_home`; `ui/launcher` case `workspace-path-order` | passed |
| Early CLI help and errors | `--help`, `--version`, `--flag=value`, early scope/document validation, unknown/incomplete arguments exit 2 before GUI, `--render-shell DIR` renders and exits | Nix `desktop-help` check (`--help`, `--version`); desktop launcher unit tests cover argument parsing and exit codes | passed |
| Flake app aliases | `apps.default`/`apps.desktop` -> desktop, `apps.cli` -> CLI; `packages.desktop` alias | `flake.nix` `apps` and `packages` outputs; `nix flake show --json` reports them | passed |

## Octet lint gate (`add-octet-lint-gate`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-octet-lint-gate`; the baseline is
[`openspec/specs/octet-lint-gate/spec.md`](../openspec/specs/octet-lint-gate/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Pinned Octet dependency | flake input pinned by revision; wrapped `cargo-octet` in the dev shell and `apps.octet`; lock records the closure | `flake.lock`; `nix run .#octet -- check`; dev-shell runner | passed |
| Workspace-wide consumer configuration | `[workspace.metadata.octet]` scopes `--workspace` with `--all-targets --all-features`; `dylint.toml` names every disabled lint with a rollout reason and keeps the high-signal families at deny; no baseline for this profile | configuration in `Cargo.toml` and `dylint.toml`; the gate runs as `cargo octet check` and as `checks.octet` | passed; the baseline requirement is `Workspace-wide consumer configuration` |
| Reproducible Nix check | `checks.octet` via `octet.lib.mkConsumerCheck` for the whole workspace with vendored locked deps and the Rats source materialized; included in `nix flake check` | `flake.nix` `checks.octet`; the check compiles the workspace with the pinned toolchain | passed |

## Octet workspace gate (`expand-octet-full-workspace`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-expand-octet-full-workspace`; the baseline
is [`openspec/specs/octet-workspace-gate/spec.md`](../openspec/specs/octet-workspace-gate/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Full-workspace required check | `--workspace --all-targets --all-features` scope; Nix `checks.octet` with Rats source and native UI inputs | local `cargo octet check` clean; `nix build .#checks.x86_64-linux.octet` clean; `nix flake check` | passed |
| Deny-level integer/API lints | `fallible_int_fallback` and `usize_in_public_api` enabled and denied; `StoreError::ValueOutOfRange` conversion helpers; document error propagation; narrow reasoned allowances | clean full-workspace Octet run; unit/clippy gates | passed |
| Typed boolean interfaces | `ReferenceValidation`, `RetentionLocationUpdate`, `BeliefFilter`, `ThemeMode`, `Selected`; public bool conversion helpers removed | full-workspace Octet clean (no `raw_bool_parameter`/`raw_bool_parameter_suppression`); tests | passed |
| Timing shells explicit | narrow `ambient_clock` allowances on named shell functions; clocks/limits injected elsewhere | full-workspace Octet clean; tests | passed with documented limits |
| Full lint catalog rollout boundary | the strict `dylint.toml` profile deliberately disables a named rollout set; the full-catalog ratchet is the profile that measures every lint | `dylint.toml` header and disabled entries; `dylint-all.toml` | documented debt |

## Octet all-lint ratchet (`add-octet-all-lint-ratchet`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-octet-all-lint-ratchet`; the baseline
is [`openspec/specs/octet-all-lint-ratchet/spec.md`](../openspec/specs/octet-all-lint-ratchet/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| All lints registered and checked | `dylint-all.toml` registers the full catalog (the pinned runner declares 77 lints; 18 allow-by-default lints are raised) and `octet-all` runs over `--workspace --all-targets --all-features` with crane-vendored offline deps; `excessive_file_length_max` is raised to 5000 | `flake.nix` `checks.octet-all`; `dylint-all.toml` | passed |
| New finding fails | `octet-baseline.json` records accepted findings by stable identity; a finding absent from the baseline fails the check. The baseline was empty before the 18 newly registered lints and is regenerated by the integration owner | `octet-baseline.json` schema/metadata; `flake.nix` passes `--baseline octet-baseline.json` | mechanism verified by inspection; the regenerated counts are recorded in the progress log |
| Baseline is explicit debt | accepted/stale counts reported; source-level `#[allow(...)]` waivers sit outside the baseline; the strict `octet` profile stays separate | `octet-baseline.json`; source waivers | documented debt |

## Verified decision kernel (`add-verified-decision-kernel`, archived)

Archived 2026-11-12 as
`openspec/changes/archive/2026-11-12-add-verified-decision-kernel`; the
baseline is
[`openspec/specs/verified-decision-kernel/spec.md`](../openspec/specs/verified-decision-kernel/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Pure `no_std` decision core with one module per decision family | `crates/mneme-kernel` modules `admission`, `budget`, `claim`, `cleanup`, `completeness`, `extent`, `hashing`, `isolation`, `publish`, `purge`, `restore`, `text`, `verdict`; shells convert their own enums and call it | `crates/mneme-kernel/tests/kernel.rs`; the consuming crates' tests; no kernel dependency | passed |
| Every public kernel function is covered by a Lean theorem over a byte-identical translation | Engine `proofs/kernel/MnemeKernel.lean` (generated), thirteen proof files under `MnemeKernelProofs/`, `proofs/kernel/inventory.json`; last gate result `KERNEL-PROOFS: 128 theorems over 47 kernel functions; translation identical; standard axioms only` | Mneme `just proofs` (`node scripts/verify-core-dependency.mjs proofs`) selects the compiled engine revision and runs its `scripts/verify-kernel-proofs.mjs`, which re-runs extraction, compares bytes, refuses escape hatches, rebuilds proofs and audits axioms | passed at the last recorded gate run |
| Trusted base and non-claims are documented | [README](../README.md#trusted-base-and-non-claims) names rustc, Charon/Aeneas, the Aeneas library, Lean, the Mathlib lemmas used, and the digest conversion | `proofs/kernel/inventory.json`, `proofs/kernel/lean-toolchain` | documented limit: the proofs cover the translation of the kernel only |

## Headless engine extraction (`extract-headless-engine`, archived)

Archived 2026-11-13 as
`openspec/changes/archive/2026-11-13-extract-headless-engine`; the baseline is
[`openspec/specs/headless-engine-extraction/spec.md`](../openspec/specs/headless-engine-extraction/spec.md).

| Requirement and scenario | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Independently owned engine; a headless consumer builds it | Private `OnixResearch/mneme-core` owns eleven libraries and proofs at `3a6096609c598c7031e7035878fef4daa41b7ee9`; 75 relevant source commits and 128 crate/proof file identities preserved | Campaign: 686 Rust tests, warnings-denied Clippy, strict Octet clean, full-catalog Octet with 1,474 accepted identities and 0 new/0 stale, and `just proofs`; no frontend dependencies | reported for the selected engine revision; final source-bound controller result is in the progress log |
| One immutable engine revision; application builds without a sibling | Cargo Git revisions, `flake.lock` NAR hash and Nix vendoring select the same source; old backend copies removed | `scripts/test-core-dependency.mjs` rejects divergent or local source pins; application Nix package builds in the sandbox; default consumer proof smoke used a writable locked-source copy, not a sibling | passed |
| Verification coverage survives extraction; consumer verifies the selected engine | Completion controller retains exact engine checks/proofs plus all application gates and twenty-six product capabilities | 128 theorems over 47 functions; 340 application Rust tests; 243 acceptance cases, every required capability satisfied; baseline split preserves all 2,327 identities | campaign results reported; final source-bound controller result is in the progress log |

## Memory evaluation (`add-memory-evaluation`)

Task 1.2 defines versioned backend-adapter and run-manifest contracts in
`mneme-eval::run_manifest`, alongside the existing fixture and report
envelopes. The contracts validate format/versions, adapter and reader
identities, source revisions, license, bounds, fixture-manifest digest, split,
seed, and time limit. `BackendAvailability::non_pass_status` maps an unavailable
adapter to `skipped` and an unlicensed adapter to `unimplemented`; availability
alone is never a pass. The [schema note](evaluation-schema.md) records JSON
shapes and boundaries.

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 1.2 | Versioned fixture/report envelopes plus backend-adapter and run-manifest schemas; explicit non-pass availability mapping; round-trip/validation tests | `runmanifest::tests::absent_or_unlicensed_backend_is_never_a_pass`; `runmanifest::tests::run_manifest_roundtrips_and_rejects_bad_bounds`; existing harness honesty tests | passed |
| 1.3 | Independently authored synthetic histories with exact source bytes, stable event IDs, recorded/valid time bounds, scopes, expected spans/quotes, and explicit unknown/unscored labels; deterministic normalization and rejection tests | `histories_load_deterministically_with_exact_bytes_and_labels` (`crates/mneme-eval/tests/history.rs`); `receipts::tests::*` | passed |
| 2.1 | Schema and tagged-transport conformance across core fixtures and CLI `transport check`; valid round trips and deterministic malformed/incompatible rejections | existing `typed-records/schema` and `typed-records/transport` suites; `api/cli` cases `transport-check-roundtrip`, `transport-check-malformed-is-rejected` | passed |
| 2.2 | Stale-writer rejection, idempotent retry/one logical commit, fault-injected pre/post-commit recovery, publication divergence, and a committed revision with a removed required blob remaining invisible | workspace suites `commit`, `idempotency`, `recovery`, `publication`, `barriers`; recovery case `missing-required-blob-is-not-visible` | passed |
| 2.3 | Exact source spans, repeated-include single provenance, pinned historical includes, labelled generated metadata, sanitized preview, copied-claim non-independence, and instruction text bounded as data | `evidence/sources` case `exact-span-returns-exact-bytes`; `documents/anchors` cases `explicit-anchor-exact-span`, `repeated-include-single-provenance`; `documents/preview` cases `sanitized-active-content`, `historical-include-uses-pinned-source`; `evidence/support` case `copied-evidence-shares-one-root`; `recall/fusion` case `shared-ancestry-is-not-independent`; `recall/budget` case `instruction-text-remains-data` | passed |
| 2.4 | Temporal correction with retained lineage, independent contradictions, same-name cross-scope isolation, source pruning without quote fabrication, independent-support retraction, explicit forget, historical views, warm-index invalidation, restart/rebuild, and persisted erasure-generation fencing | `evidence/lifecycle` case `temporal-correction-preserves-lineage`; `evidence/support` case `incompatible-claims-remain-visible`; `recall/fusion` case `independent-contradiction-survives-copies`; `recall/scope` cases `same-name-other-scope-is-isolated`, `historical-superseded-unknown-time`, `forget-invalidates-warm-index`, `forget-survives-restart-and-rebuild`, `source-pruning-keeps-claim-without-quote`; `retention/pruning`, `retention/retraction`, `retention/forget`, `retention/replay`, `retention/contracts` | passed |
| 2.5 | Complete-relation negative extents, row/top-k caps, work/depth timeouts, build and query cancellation, partial depth results, no absence from incomplete/terminal results, and truthful work/limit envelopes | `datalog/completeness` cases `negative-requires-complete-extent`, `serialization-distinguishes-empty-incomplete-truncated`; `datalog/limits` cases `timeout-and-row-cap-no-absence`, `cancellation-is-not-completion`, `recursion-depth-exhaustion-no-absence`; `recall/budget` cases `quote-truncation-and-explicit-omission`, `cancelled-or-timed-out-is-not-success`; `recall/lexical` case `empty-task-is-not-factual-absence` | passed |
| 3.1 | Separate extraction, retrieval, and reading stages; oracle-evidence replay; retrieval-miss attribution distinct from reader failure; exact supporting-span/byte citation checks; unknown labels unscored | `interpretation::{StageStatus, evaluate_case}`; `evaluation/harness` cases `scorer-self-test-retrieval-miss-attribution`, `scorer-self-test-reader-failure-attribution`, `scorer-self-test-citation-span-failure`, `scorer-self-test-citation-byte-failure`, `scorer-self-test-unknown-label-unscored`, `scorer-self-test-extraction-evidence-failure` | passed |
| 3.2 | Read-only checkpoint resume; plan and unknown attempts never count as success; resume changes no action invocation; independent postcondition required for completion; failed postcondition overrides self-report | `work::evaluate_task`; `evaluation/continuation` cases `plan-only-not-success`, `unobserved-attempt-not-success`, `postcondition-check-establishes-success`, `observed-attempt-without-postcondition-not-success`, `failed-postcondition-overrides-observation` | passed |
| 3.3 | Controlled baseline and ablation comparisons under identical reader/context conditions; held-out-only runs; explicit missing baselines; pinned optional LongMemEval/V2 adapter declarations with data-use constraints | `comparisons::compare_baselines`; `evaluation/baselines` cases `comparator-self-test-identical-condition`, `comparator-self-test-missing-baseline`, `comparator-self-test-reader-or-context-groups`, `comparator-self-test-ablation-condition`, `comparator-self-test-non-held-out-rejected`, the `comparator-self-test-external-*` cases, and `executed-baseline-measured-comparison` | passed; the comparator cases are self-tests over fixture-authored metrics, while the executed case measures production recall |
| 3.4 | Machine-readable and human reports retain correctness gates, per-case failures, quality metrics, budgets/costs, and sampled latency; exceeded budgets fail satisfaction; incomplete or unimplemented runs render incomplete and never a benchmark win | `summary::{Report::with_metrics, render_human, LatencySummary}`; `evaluation/reporting` cases `complete-run-satisfied`, `failing-case-is-incomplete`, `measured-budget-and-latency-reach-the-report`, `over-budget-measurement-blocks-satisfaction`, `latency-and-quality-rendering` | passed |

All `add-memory-evaluation` tasks are checked, the capability has four required
evaluation suites (`evaluation/harness`, `evaluation/continuation`,
`evaluation/baselines`, `evaluation/reporting`), and the change is archived as
`openspec/changes/archive/2026-11-11-add-memory-evaluation` with baseline
`openspec/specs/memory-evaluation/`. All eighty-two changes are archived.

## Hover preview (`add-hover-preview`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-hover-preview`; the baseline is
[`openspec/specs/hover-preview/spec.md`](../openspec/specs/hover-preview/spec.md).
The change is app-only, adds no crates, and closes
[#28](https://github.com/OnixResearch/mneme/issues/28).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Resting on a link shows the linked note | `preview::pointer::Watch`, `transclusion::{glimpse, glimpse_note, CARD_BLOCK_LIMIT}`, `navigation::{Glance, Glancing, glance, glance_tick, GLANCE_DELAY}`, `design::popover` | `a_link_card_opens_after_the_pointer_rests_and_closes_when_it_leaves`; `a_note_card_from_the_links_or_graph_shows_the_start_of_the_note`; `ui/glance` cases `a-link-card-shows-the-linked-section`, `a-card-shows-the-committed-start-of-the-note` | passed |
| Cards follow the pointer without reads | `navigation::{glance, glance_tick}`, `Glancing` | `moving_across_links_restarts_the_delay_and_a_late_leave_keeps_the_new_card`; `ui/glance` case `only-wiki-links-have-cards` | passed |
| A card without a note says why | `transclusion::glimpse`, `transclusion::Embedded::Missing`, `navigation::glance_tick` | `moving_across_links_restarts_the_delay_and_a_late_leave_keeps_the_new_card`; `ui/glance` case `a-card-without-a-note-says-why` | passed |

## Keyboard access (`add-keyboard-access`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-keyboard-access`; the baseline is
[`openspec/specs/keyboard-access/spec.md`](../openspec/specs/keyboard-access/spec.md).
The change is app-only, adds no crates, and closes
[#43](https://github.com/OnixResearch/mneme/issues/43).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Pointer-only actions have palette commands | `navigation::pointer_commands`, `board_commands`, `conflict_commands` | `board_moves_and_property_removal_run_from_the_palette` exercises board moves and property removal; conflict comparison/settlement and opening graph notes have no named shell test in this suite | limitation: no named executable evidence for conflict comparison/settlement or graph-note opening |
| The window remembers its settings | `notes::prefs::Store::window`, `design::Zoom::of_percent`, `recall_window`, `remember_window` | `the_window_remembers_zoom_theme_and_sidebar_between_runs`; `a_damaged_window_settings_file_leaves_the_defaults_and_says_so`; `ui/remember` cases `window-settings-survive-a-restart`, `a-damaged-settings-file-is-refused-and-kept`, `the-zoom-is-remembered-by-percent` | passed |

## Graph filters (`add-graph-filters`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-graph-filters`; the baseline is
[`openspec/specs/graph-filters/spec.md`](../openspec/specs/graph-filters/spec.md).
The change is app-only, adds no crates, and closes
[#34](https://github.com/OnixResearch/mneme/issues/34).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| A filter decides which notes the graph draws | `mneme_notes::listing::graph::Lens`, `Lens::admits`, `whole`, `around`, `DEPTH_LIMIT` | `mneme_eval::suites::lensing::filters`; `ui/lens` cases `a-filter-applies-to-both-scopes`, `orphans-and-archived-notes-are-drawn-on-request` | passed |
| Groups color notes without moving them | `mneme_notes::listing::graph::{Lens, Grouping}`, `mneme_desktop::notes::graph::group_color`, graph legend | `mneme_eval::suites::lensing::check_drawn`; `ui/lens` case `groups-follow-tags-or-folders-and-keep-the-layout` | passed |
| The local graph has a depth and settings are kept | `navigation::{Structured::GraphDepth, adjust_graph, GRAPH_SECTION, recall_graph}`, `DEPTH_LIMIT` | `graph_filters_groups_and_depth_apply_and_are_kept_per_vault`; `ui/lens` case `the-local-graph-reaches-one-to-three-links` | passed |

## Theme files (`add-theme-files`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-theme-files`; the baseline is
[`openspec/specs/theme-files/spec.md`](../openspec/specs/theme-files/spec.md).
The change is app-only, adds no crates, and closes
[#40](https://github.com/OnixResearch/mneme/issues/40).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| A theme file restyles the window | `design::Palettes`, `window_theme`, `scan_themes`, `use_theme`, `theme_commands` | `ui/themes` case `a-theme-file-restyles-its-mode-only` | passed |
| A theme that breaks contrast is refused | `check_theme`, `use_theme`, `window_theme` | `a_theme_file_restyles_the_shell_is_kept_per_vault_and_a_broken_one_is_refused`; `ui/themes` case `a-broken-theme-file-is-refused-with-the-reason` | passed |
| The theme is chosen per vault | `theme_commands`, `use_theme`, `recall_theme` | `a_theme_file_restyles_the_shell_is_kept_per_vault_and_a_broken_one_is_refused`; `ui/themes` case `a-theme-file-restyles-its-mode-only` | passed |

## Bookmarks (`add-bookmarks`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-bookmarks`; the baseline is
[`openspec/specs/bookmarks/spec.md`](../openspec/specs/bookmarks/spec.md).
The change is app-only, adds no crates, and closes
[#29](https://github.com/OnixResearch/mneme/issues/29).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Vault bookmarks retain navigation targets | `navigation::bookmark_commands`, `navigation::heading_at_caret`, `add_bookmark`; `notes::pins::{Target, SearchMode, inserted, moved, removed}` | `palette_bookmarks_open_the_note_heading_and_both_search_modes`; `reordering_and_removal_keep_the_requested_order`; `ui/bookmarks` case `bookmark-order-and-removal-are-stable` | passed |
| Sidebar bookmarks follow current note identity | `views::bookmarks_section`; `open_bookmark`, `move_bookmark`, `remove_bookmark`; `notes::pins::{label, resolve_document}`; `navigation::jump_to_bookmarked_heading` | `bookmarks_section_renders_notes_headings_and_searches`; `renamed_note_bookmark_uses_current_title_and_opens_stable_identity`; `archived_bookmark_is_missing_and_can_still_be_removed`; `ui/bookmarks` cases `renamed-note-keeps-bookmark-identity` and `forgotten-and-archived-notes-show-as-missing`; visual check on `:80` showed note, heading and search rows (`/tmp/mneme-bench/bookmarks-final.png`) | passed |
| Bookmark settings stay outside the workspace | `notes::prefs::Store`; `replace_bookmarks` | `note_bookmarks_persist_per_vault_without_workspace_files`; `bookmarks_without_a_store_last_only_for_the_session`; `ui/bookmarks` case `store-round-trip-uses-config-directory` | passed |

## Aliases and mentions (`add-aliases-and-mentions`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-aliases-and-mentions`; the baseline is
[`openspec/specs/aliases-and-mentions/spec.md`](../openspec/specs/aliases-and-mentions/spec.md).
The change is app-only and leaves the engine unchanged; it adds no crates and
closes
[#27](https://github.com/OnixResearch/mneme/issues/27).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Aliases identify notes without guessing | `mneme_notes::linking::Resolver::from_names_and_aliases`; `listing::ranking::summaries`; `editing::completion::candidates` | `alias_links_open_the_owner_and_appear_as_backlinks`; `ui/mentions` case `aliases-resolve-and-collisions-are-ambiguous` | passed |
| Links show bounded unlinked mentions | `NoteIndex::unlinked_occurrences`; `linking::mentions::scan_source`; Links-tab mention rows | `markdown_scans_skip_code_links_and_longer_words`, `asciidoc_scans_skip_link_macros_code_and_cross_references`, `scan_stops_at_the_requested_result_limit`; `ui/mentions` case `mentions-skip-code-links-and-longer-words`; Xvfb Links-tab review | passed |
| Linking a mention commits one guarded edit | `Vault::link_mention`; `ensure_no_note_draft`; `NoteInstruction::LinkMention` | `shell_linking_a_mention_commits_one_link_and_refreshes_backlinks`, `shell_refuses_to_link_a_mention_when_its_source_has_a_draft`; `ui/mentions` cases `linking-one-mention-commits-only-that-occurrence`, `changed-mentions-are-refused`, `linking-a-mention-refuses-a-note-with-a-draft`; Xvfb Link click and committed source view | passed |
| Renaming preserves links through aliases | `linking::rewrite::retarget`; `Vault::link_updates` | `retained_alias_links_stay_untouched_and_resolve_after_rename`; `ui/mentions` case `renaming-keeps-alias-links-untouched` | passed |

## Note templates (`add-note-templates`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-note-templates`; the baseline is
[`openspec/specs/note-templates/spec.md`](../openspec/specs/note-templates/spec.md).
The change is app-only, adds no crates, and closes
[#26](https://github.com/OnixResearch/mneme/issues/26).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Templates stay out of ordinary note projections | `templates::is_path`; `NoteIndex::is_template`; `navigation::visible_positions`; `listing::query::run`; `search::run`; `listing::graph::whole`; `notes::folder::compared` | `templates_stay_openable_but_leave_note_views_search_and_graph`; `ui/templates` case `templates-are-excluded-from-views-and-graph` | passed |
| New notes fill a selected template | `templates::fill`; `Vault::create_note_from_source`; `navigation::create_from_template`; `commands::create_from_template_command` | `palette_creates_a_note_from_a_template_with_front_matter`; `ui/templates` case `new-note-from-template-fills-variables-and-copies-front-matter`; Xvfb `:78` palette showed “New note from template…” | passed |
| Template insertion is one undoable body edit | `templates::body`; `editing::outline::insert_part`; `commands::insert_template`; `editing::replace_source` | `rendered_and_source_template_insertion_are_one_undoable_body_edit`; `ui/templates` case `insert-template-uses-only-the-body` | passed |

## Daily notes (`add-daily-notes`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-daily-notes`; the baseline is
[`openspec/specs/daily-notes/spec.md`](../openspec/specs/daily-notes/spec.md).
The change is app-only, adds no crates, and closes
[#25](https://github.com/OnixResearch/mneme/issues/25).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Open today's journal note idempotently | `navigation::open_today`; `daily::Settings::date_path`; `Vault::open_or_create_daily`; `commands::daily_command` | `opening_today_twice_creates_one_template_filled_daily_note`; `ui/daily` case `open-today-twice-opens-one-daily-note`; Xvfb `:78` opened `journal/2026-11-15.md` from `templates/Daily.md` | passed |
| Navigate among existing daily notes | `navigation::move_daily`; `daily::adjacent` | `daily_previous_and_next_skip_missing_dates`; `ui/daily` case `previous-and-next-skip-missing-days` | passed |
| Configure safe daily paths per vault | `daily::Settings::{is_valid,date_path,date_in_path}`; `notes::prefs::Store` section `daily` | `daily_settings_edit_in_the_palette_persist_per_vault`; `default_settings_resolve_iso_dates_under_journal`; `custom_nested_date_patterns_roundtrip_and_unsafe_settings_refuse`; `ui/daily` case `daily-settings-name-safe-vault-relative-paths` | passed |
| Decode the host's local civil date and time | `notes::daily::now`; `calendar::DateTime::from_tzif`; `calendar::offset_at` | `gregorian_dates_cover_epoch_leap_days_and_year_edges`; `version_two_table_selects_64_bit_transitions_and_footer_rules`; `malformed_tzif_is_not_treated_as_a_zone`; `utc_fallback_is_reported_only_once_per_window` | passed |
| Resolve date-only journal links | `NoteIndex::links`; date-only target resolution in the notes index | `date_only_wikilinks_resolve_to_nested_daily_note_paths`; `ui/daily` case `date-only-links-resolve-to-journal-notes` | passed |

## Vault tasks (`add-vault-tasks`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-vault-tasks`; the baseline is
[`openspec/specs/vault-tasks/spec.md`](../openspec/specs/vault-tasks/spec.md).
The change is app-only, adds no crates, and closes
[#32](https://github.com/OnixResearch/mneme/issues/32).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Task views list checklist items | `editing::tasks::items`; `listing::query::run`; `views::task_view`, `views::task_line` | `item_dates_are_parsed_and_verbatim_blocks_are_skipped`, `asciidoc_blocks_hide_checklist_lines`, `a_task_view_lists_items_and_groups_open_rows_by_date`; `ui/tasks` cases `code-blocks-are-ignored`, `view-lists-tasks-from-a-real-vault`; Xvfb `:83` task-view review | passed |
| Task dates use a documented subset | `editing::tasks::{parse_date, items}` recognizes `📅`, `⏳`, `🛫`, `✅` once each, with valid Gregorian dates | `dates_require_real_iso_calendar_days`, `item_dates_are_parsed_and_verbatim_blocks_are_skipped`; `ui/tasks` case `date-parsing` | passed |
| Task ticks preserve drafts | `navigation::toggle_task`; `Vault::toggle_task`; `EditorMessage::ToggleTask`; `commands::apply_note_updated` | `a_task_view_ticks_another_note_and_reloads_its_rows`, `a_task_view_tick_in_the_open_note_is_one_undo_step`, `a_task_view_refuses_to_commit_over_another_notes_draft`; `ui/tasks` cases `ticking-another-note-commits`, `a-draft-refuses-a-task-toggle` | passed |
| Agendas group open tasks by local date | `listing::query::{agenda, AgendaKind}`; `views::task_agenda`; `main.rs::local_today_from_system_clock` uses `notes::daily::now()` | `a_task_view_lists_items_and_groups_open_rows_by_date`; `ui/tasks` case `agenda-groups-against-a-fixed-today`; Xvfb `:83` agenda review | passed |

## Export and publish (`add-export-publish`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-export-publish`; the baseline is
[`openspec/specs/export-publish/spec.md`](../openspec/specs/export-publish/spec.md).
The change is app-only, adds no crates, and closes
[#36](https://github.com/OnixResearch/mneme/issues/36).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| HTML exports contain only selected committed notes | `preview::export::{select, site, image_pins}`; `commands::{write_html, load_export_images}` | `site_rewrites_inside_links_and_leaves_outside_links_as_text`, `site_copies_pinned_images_beside_its_pages`; `ui/export` cases `offline-folder-pages-link-relatively`, `outside-wiki-links-are-plain-text`, `pinned-images-are-copied`; Xvfb `:85` note HTML and static-site export, output read | passed |
| Static sites select folders or tags | `commands::site_selection`; `preview::export::Selection::{Folder, Tag}`; `preview::export::select` | `ui/export` cases `offline-folder-pages-link-relatively`, `tag-site-contains-only-tagged-notes`; Xvfb `:85` selected-folder site export | passed |
| PDF exports use a bounded PDF 1.4 subset | `preview::export::pdf`; `commands::write_pdf` | `pdf_is_valid_pdf_14_with_text_fonts_and_reported_substitutions`; `ui/export` case `pdf-is-valid-and-reports-limits`; Xvfb `:85` PDF export and extracted text | passed |
| Exporting respects scope and forgetting | `preview::export::committed_source`; `commands::write_export`; `preview::export::select` | `ui/export` case `forgotten-notes-are-absent`; `offline-folder-pages-link-relatively` | passed |

## Web clipping (`add-web-clipper`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-web-clipper`; the baseline is
[`openspec/specs/web-clipper/spec.md`](../openspec/specs/web-clipper/spec.md).
The change is app-only, reuses the pinned engine's bounded JSON worker seam
(revision `12386de`), adds no crates, and closes
[#45](https://github.com/OnixResearch/mneme/issues/45).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| A page fetch is explicit and bounded | `navigation::open_clip_form`; `main::handle_clip_submit`; `notes::workers::clip::{Settings::read, fetch}` | `absent_worker_configuration_has_no_side_effects`; `ui/clip` case `unconfigured-fetcher-does-nothing`; `ui/clip` case `article-keeps-headings-links-and-images` verifies the request bounds | Passed for explicit invocation, configured request bounds and missing-configuration refusal; the clip tests do not exercise the timeout path. |
| Invalid page responses are refused | `notes::workers::clip::validate_response` | `ui/clip` case `oversized-and-non-html-responses-are-refused`; `refuses_oversized_html_and_non_http_page_urls` | Passed for oversized and non-HTML refusal; non-2xx response and invalid final-URL rejection lack direct test evidence. |
| Captured HTML becomes readable Markdown | `mneme_notes::linking::web::extract`; `notes::workers::clip::import_html` | `extracts_article_markup_and_drops_chrome`; `handles_markdown_structures_and_entity_forms`; `ui/clip` cases `article-keeps-headings-links-and-images` and `navigation-and-script-are-dropped` | passed |
| A capture creates one new source note | `main::handle_clip_submit`; `notes::workers::clip::import_html`; `Vault::create_note_from_source` | `ui/clip` case `source-and-capture-time-are-recorded`; Xvfb `:90` fake-fetcher visual check (`/tmp/mneme-bench/clip-result.png`) | passed |
| HTML import is reusable | `notes::workers::clip::import_html`; `mneme_notes::linking::web::extract` | `import_path_keeps_metadata_and_readable_markup`; `ui/clip` case `article-keeps-headings-links-and-images` | passed |

## Note assistant (`add-note-assistant`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-note-assistant`; the baseline is
[`openspec/specs/note-assistant/spec.md`](../openspec/specs/note-assistant/spec.md).
The change is app-only, uses the pinned engine's existing bounded worker seam,
adds no crates, and closes
[#41](https://github.com/OnixResearch/mneme/issues/41).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Assistant calls are opt-in and bounded | `notes::workers::assistant::Settings::load`, `notes::workers::assistant::run`, `start_assistant_ask`, `start_assistant` | `opening_without_profile_shows_actionable_configuration_help`, `escape_cancels_the_active_worker`; `ui/assist` cases `unconfigured-assistant-does-not-dispatch`, `worker-timeout-is-reported`, `malformed-worker-output-is-reported` | passed |
| Answers disclose retrieved sources and citations | `notes::workers::assistant::prepare_ask`, `notes::workers::assistant::passages`, `start_assistant_ask` | `ui/assist` cases `answer-lists-and-cites-retrieved-note`, `answer-without-citation-says-so`, `empty-retrieval-says-so-without-worker`; Xvfb `:89` Ask with a configured fake worker showed the cited answer and source note | passed |
| Generated writing remains a proposal | `notes::workers::assistant::run`, `start_assistant_summary`, `start_assistant_draft` | `insertion_is_one_undoable_unsaved_proposal_edit`, `discarding_a_proposal_does_not_change_the_note`; `ui/assist` cases `draft-is-a-proposal-without-commit`, `summary-is-a-proposal-without-commit`; Xvfb `:89` showed Summary as a proposal and Insert as an unsaved editor draft | passed |

## Version history (`add-version-history`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-version-history`; the baseline is
[`openspec/specs/version-history/spec.md`](../openspec/specs/version-history/spec.md).
The change names engine revision `b690eda9bdececd17b32741a6496320f78be8deb`, adds no crates, and closes
[#31](https://github.com/OnixResearch/mneme/issues/31).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Committed note history is bounded and attributable | `notes::Vault::history_page`; `reads::begin_history_page`; `views::history_page` | `ui/history` case `versions-list-newest-first-with-engine-metadata-and-size`; Xvfb `:82` History list with actor, time and size | passed |
| Historical source can be compared | `mneme_notes::listing::revisions::compare`; `views::history_comparison` | `marks_unchanged_removed_and_added_lines_in_order`, `refuses_inputs_over_either_comparison_bound`; `ui/history` case `comparison-shows-removed-and-added-lines`; Xvfb `:82` comparison | passed |
| Restore creates a new committed version | `handle_history_restore`; `reads::begin_history_restore`; `WorkspaceController::save_draft` | `history_panel_compares_refuses_dirty_restore_and_restores_as_a_new_revision`; `ui/history` case `restoration-creates-a-new-revision-and-keeps-later-versions`; Xvfb `:82` restore with later revision preserved | passed |
| Forgotten source is absent | `notes::read_history_page`; `notes::read_history_source`; `notes::is_forgotten`; `notes::is_history_revision_forgotten` | `ui/history` case `forgotten-source-is-absent-from-history-and-comparison` | passed |

## Graph import (`add-graph-import`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-graph-import`; the baseline is
[`openspec/specs/graph-import/spec.md`](../openspec/specs/graph-import/spec.md).
The change is app-only, adds no crates, and closes
[#42](https://github.com/OnixResearch/mneme/issues/42).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Logseq page and journal destinations | `mneme_notes::vault::imports::logseq`; `NoteIndex` link resolution | `logseq_journals_use_daily_note_paths_and_invalid_dates_are_ignored`; `ui/import` case `logseq-pages-journal-links-properties-and-report` | passed |
| Logseq properties and retained syntax | `mneme_notes::vault::imports::logseq`; `Report::to_markdown` | `logseq_converts_page_and_block_properties_and_keeps_constructs`; `ui/import` case `logseq-pages-journal-links-properties-and-report` | passed |
| Notion page names and links | `mneme_notes::vault::imports::notion`; `NoteIndex` link resolution | `notion_removes_ids_rewrites_local_links_and_builds_csv_rows_and_view`; `ui/import` case `notion-pages-database-csv-view-and-report` | passed |
| Notion CSV databases | `mneme_notes::vault::imports::notion`; `mneme_notes::listing::query::parse` and `run` | `csv_supports_quotes_commas_embedded_newlines_and_rejects_malformed_input`, `csv_enforces_field_and_row_bounds`; `ui/import` case `notion-pages-database-csv-view-and-report` | passed |
| Import reports | `Report::to_markdown`; `notes::intake::import::Vault::ingest_graph`; `import_graph_command` | `graph_imports_are_offered_in_the_palette_and_open_the_folder_form`; both `ui/import` cases; visual check on `:84` showed the imported Logseq report note | passed |

## Canvas (`add-canvas`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-canvas`; the baseline is
[`openspec/specs/canvas/spec.md`](../openspec/specs/canvas/spec.md).
The change is app-only, adds no crates, and closes
[#35](https://github.com/OnixResearch/mneme/issues/35).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| JSON Canvas data is retained | `notes::canvas::Document::{parse,to_json}`; `views::spatial::CanvasProgram` | `spatial_view_draws_file_text_group_and_edge`; `ui/canvas` cases `obsidian-round-trip-keeps-unknown-fields` and `mneme-save-is-json-canvas` | passed |
| Canvas edits are saved | `CanvasAction`; `Document::{move_node,resize_node,connect,set_text}`; `save_canvas_candidate`; `undo_canvas`; `Store::{create,write}` | `palette_exposes_new_and_open_actions`, `edits_are_saved_and_one_undo_restores_previous_bytes`, `workspace_files_stay_outside_workspace`; `ui/canvas` case `mneme-save-is-json-canvas`; Xvfb `:86` visual check of file/text/group cards, an edge, move, resize, connect and undo | passed |
| Note cards follow note moves | `Vault::rename_note`/`move_note`; `Store::plan_rewrite` | `ui/canvas` case `folder-rename-rewrites-file-card` exercises a folder vault and note rename | passed |

## Search operators (`add-search-operators`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-search-operators`; the baseline is
[`openspec/specs/search-operators/spec.md`](../openspec/specs/search-operators/spec.md).
The change is app-only, uses pinned engine revision `12386de`, adds no crates, and closes
[#30](https://github.com/OnixResearch/mneme/issues/30).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Search queries combine terms and operators | `query::parse`, `query::matches_entry`, `mneme_notes::search::run` | `syntax_errors_are_refusals_not_panics`; `ui/search` cases `and-terms-match-together`, `quoted-phrase-is-contiguous`, `or-joins-clauses`, `negative-term-excludes-note` | passed |
| Metadata, line, and task operators filter search | `query::field_predicate`, `mneme_notes::search::run` | `ui/search` cases `tag-filters-notes`, `path-filters-notes`, `file-filters-by-file-name`, `line-terms-share-one-source-line`, `task-open-items`, `task-done-items` | passed |
| Regular-expression search is bounded | `regex::parse`, `regex::is_match`, `mneme_notes::search::run` | `bounded_patterns_match_literals_classes_anchors_and_quantifiers`, `unsupported_or_malformed_patterns_are_refused`, `regex_work_bound_is_reported_incomplete`; `ui/search` case `regex-matches-with-bounded-engine` | passed |
| Search pages expose all bounded results and lines | `mneme_notes::search::{run,lines_for}`, `open_search_line` | `note_results_and_source_lines_page_past_the_first_page`, `a_cut_result_set_or_skipped_source_is_never_exhaustive`; `ui/search` cases `search-pages-notes-and-lines-exhaustively`, `search-names-incomplete-sources`; visual check `:81` (`search-final-operators.png`) | passed |
| Vault-wide replacement is reviewed and atomic | `mneme_desktop::notes::Vault::{preview_replace,commit_replace}`, `ReplacementReviewBuilder`, `commit_replacement_batch` | `ui/search` cases `replace-review-commits-one-folder-revision`, `replace-refuses-unsaved-draft`; visual check `:81` (`search-final-replacement-review.png`); `replacing_all_of_a_one_line_source_reviews_and_publishes_empty_text`, `replacement_reviews_and_commits_every_changed_line_in_a_mixed_batch` | passed |
| Search results stay while their notes are opened | the Results pane kept across note loads, shown as belonging to an older revision once the vault moves on, and cleared when a load sees another erasure generation than the search's own | `search_results_stay_while_their_notes_are_opened`, `a_note_load_across_an_erasure_barrier_clears_search_results`, `a_deleted_notes_snippets_are_cleared_when_the_next_note_loads`; under Xvfb a search stayed listed after a recording made a new note | passed |

## Rich rendering (`add-rich-rendering`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-rich-rendering`; the baseline is
[`openspec/specs/rich-rendering/spec.md`](../openspec/specs/rich-rendering/spec.md).
The change is app-only, adds no crates, and closes
[#24](https://github.com/OnixResearch/mneme/issues/24).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Code blocks receive bounded lexical highlighting | `preview::rich::code::highlight`; `views::rich::code_color` | `highlights_common_lexical_families_and_leaves_unknown_plain`, `multiline_comments_keep_their_state_and_limits_refuse`; `ui/rich` cases `markdown-code-highlighting`, `asciidoc-code-highlighting`, `unknown-code-remains-plain`; Xvfb `:87` highlighted Rust block | passed with documented limits |
| Footnotes are numbered and linked | `preview::finalize_footnotes`; `views::rich::footnotes_block`; `jump_footnote` | `markdown_footnote_definitions_are_hidden_from_rendered_source_parts`, `unclosed_asciidoc_math_and_footnotes_keep_source_and_reason`; `ui/rich` cases `markdown-footnotes`, `asciidoc-footnotes`; Xvfb `:87` reference-to-note and note-to-reference navigation | passed |
| TeX formulas are laid out natively | `preview::rich::math::layout`; `views::rich::math_block`, `render_spans` | `lays_out_fraction_root_scripts_and_limit_operators`, `malformed_and_unsupported_formulas_keep_a_reason`; `ui/rich` cases `markdown-inline-math`, `asciidoc-inline-math`, `markdown-display-math`, `asciidoc-display-math`, `markdown-malformed-math`, `asciidoc-malformed-math`; Xvfb `:87` inline and display math | passed with documented limits |
| Supported Mermaid diagrams are drawn | `preview::rich::diagram::{parse, layout}`; `views::rich::diagram_block` | `parses_and_lays_out_flowchart_shapes_and_edge_labels`, `parses_sequence_messages_notes_and_rejects_unknown_kinds`; `ui/rich` cases `markdown-flowchart`, `asciidoc-flowchart`, `markdown-sequence-diagram`, `asciidoc-sequence-diagram`; Xvfb `:87` flowchart and sequence diagram | passed with documented limits |
| Rendering failures retain visible source | `preview::Block::Fallback`; `views::rich::{fallback_block, math_fallback}` | `malformed_and_unsupported_formulas_keep_a_reason`, `unclosed_asciidoc_math_and_footnotes_keep_source_and_reason`, `parses_sequence_messages_notes_and_rejects_unknown_kinds`; `ui/rich` cases `markdown-malformed-math`, `asciidoc-malformed-math`, `markdown-malformed-diagram`, `asciidoc-malformed-diagram`, `unsupported-diagram-kind-falls-back` | passed |
| Formula cost is measured | `preview::parse_reporting_in`; `ParseOutcome::steps`; `formula_cost` | `ui/rich` case `many-formulas-bounded-cost`: 9,600 measured steps for 96 formulas, below the 200,000-step ceiling | passed |

## Keys and spelling (`add-keys-and-spelling`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-keys-and-spelling`; the baseline is
[`openspec/specs/keys-and-spelling/spec.md`](../openspec/specs/keys-and-spelling/spec.md).
The change is app-only, adds no crates, and closes
[#44](https://github.com/OnixResearch/mneme/issues/44).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Dictionary-backed spelling | `mneme_notes::editing::Dictionary::parse_hunspell`, `Dictionary::suggestions`, `spellcheck_line`, `misspelled_word_at`; `editing::spelling_target_at_caret`, `navigation::spelling_commands`, `editing::add_dictionary_word` | `affixes_expand_and_suggestions_rank_deterministically`, `source_spellcheck_skips_code_links_and_urls`, `misspelling_palette_correction_edits_only_the_captured_word`, `unavailable_dictionary_keeps_spellchecking_disabled_after_reopening`; `ui/keys` cases `affixes-expand-and-suggestions-rank`, `protected-source-regions-are-skipped`; visual `keys-5-misspelling.png` marks `wurld`, `keys-6-correction-choice.png` offers `world`, and `keys-7-corrected.png` shows the applied correction | passed with documented limits |
| Optional Vim editor mode | `mneme_notes::editing::VimState::process`, `editing::vim_key`, `editing::apply_vim_action` | `vim_sequences_count_moves_and_leave_modes_on_escape`, `counted_motion_line_delete_and_insert_escape_update_the_source`; `ui/keys` case `vim-sequences-produce-editor-actions`; visual `keys-9-vim-normal.png`, `keys-10-vim-insert.png`, `keys-12-vim-edit-click.png` (inserted `notes`), and `keys-13-vim-normal-motion.png` show the modes and motion | passed with documented limits |
| Remappable application shortcuts | `mneme_desktop::keys::Keymap::resolve`, `main::claim_key`, `main::shortcut_hint`, `mneme_desktop::notes::prefs::Store::window` | `spelling_and_window_choices_reload_from_separate_settings_sections`; `ui/keys` cases `remaps-refuse-conflicts-and-retain-defaults`, `settings-survive-reopening`; visual `keys-1-initial.png` shows conflicting `Alt+P` refused and `keys-2-remapped.png` shows the accepted `Alt+Q commands` legend | passed |

## Richer views (`add-richer-views`, pending archive)

Archive handoff is pending integration; intended destination is
`openspec/changes/archive/2026-11-15-add-richer-views`; the baseline is
[`openspec/specs/richer-views/spec.md`](../openspec/specs/richer-views/spec.md).
The change is app-only, adds no crates, and closes
[#33](https://github.com/OnixResearch/mneme/issues/33).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Property cells are editable with type checks | `navigation::commit_view_cell`, `navigation::write_property`, `Vault::set_property`; per-vault `property-types` settings | `table_edit_updates_the_open_source_as_one_undo_step`, `another_note_cell_commit_refuses_a_persisted_draft`, `declared_number_type_is_kept_per_vault_and_rejects_bad_cell_text`; `ui/views` case `declared-kind-refusal-includes-the-reason` | passed |
| Views provide list, gallery and calendar layouts | `listing::query::Layout`, `listing::query::run`; `views::rich::{list,gallery,calendar}` and the pinned-image cache | `gallery_calendar_and_formula_blocks_render_in_the_note`; `ui/views` case `all-layouts-and-formulas-run-over-a-real-vault`; Xvfb display `:91`, `/tmp/mneme-bench/views-final-gallery.png` and `views-final-calendar.png` | passed |
| Formulas and relation rollups are bounded | `listing::query::formula::{compile,evaluate}`, `listing::query::rollup_cell`; `vault::properties::links` | `arithmetic_comparison_branching_and_property_functions_are_bounded`; `ui/views` case `all-layouts-and-formulas-run-over-a-real-vault` (arithmetic, conditional, string and date formulas; count/sum/min/max rollups); Xvfb display `:91`, `/tmp/mneme-bench/views-final-formula.png` shows a cell edit changing `Project.hours` from 9 to 12 and `total` from 19 to 25 | passed |
| View limits report incomplete coverage | `listing::query::{VIEW_SCAN_LIMIT,VIEW_ROW_LIMIT,run}`, `listing::query::formula::STEP_LIMIT`, `vault::properties::RELATION_LIMIT` | `ui/views` case `relation-rollups-and-incomplete-views-report-coverage`; Xvfb display `:91`, `/tmp/mneme-bench/views-final-calendar.png` shows the incomplete calendar statement | passed |

## Record exchange (`add-record-exchange`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-record-exchange`; the baseline is
[`openspec/specs/record-exchange/spec.md`](../openspec/specs/record-exchange/spec.md).
The app requires the `mneme-core` `record-exchange` revision (worktree commit
`67039884d32c816ff85f00109d20bd75a04ea5e5`, to be rebased onto `b690eda` before
landing), adds no crates, and closes
[#39](https://github.com/OnixResearch/mneme/issues/39).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Devices export signed authored records | `mneme_memory::exchange::export_workspace`, `mneme_cli::exchangecmd::export`, `read_or_create_secret` | `signed_import_is_trusted_reviewable_and_idempotent`; `ui/exchange` case `workspaces-converge-in-either-import-order` | passed |
| Imports require host-owned peer trust | `ExchangePolicy::new`, `authenticate_exchange_json`, `exchangecmd::trust`, `exchangecmd::import` | `exchange_authentication_rejects_untrusted_and_tampered_signers`; `ui/exchange` case `untrusted-device-bundle-is-refused` | passed |
| Exchange converges without bouncing imported records | `import_records`, `commit_scope`, `import_payload` | `signed_import_is_trusted_reviewable_and_idempotent`; `ui/exchange` cases `workspaces-converge-in-either-import-order` and `retraction-decision-travels-without-auto-applying` | passed |
| Forget barriers prevent replay | `ExchangeBarrier`, `Engine::apply_exchange_barrier`, `blocked_records` | `forgotten_barrier_blocks_a_delayed_bundle_when_target_is_absent`; `ui/exchange` case `forgotten-source-stays-removed-after-replay` | passed |
| Note references use shared content identity | `NoteReference`, `note_identity_map`, `rewrite_payload` | `ui/exchange` case `note-evidence-resolves-by-path-and-content` | passed |

## Android companion (`add-android-companion`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-android-companion`; the baseline is
[`openspec/specs/android-companion/spec.md`](../openspec/specs/android-companion/spec.md).
The change needs engine `b6d5cc4` (external working trees), adds the
`crates/mneme-android` app with its own lock file and the `iced` editor types to
`mneme-eval`, and closes
[#37](https://github.com/OnixResearch/mneme/issues/37).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Android and desktop run on one library | `shell::desktop` (the former binary shell), `shell::run_desktop`, `shell::mobile::State` over `notes::Vault` and `model::WorkspaceController` | `folder_shell_lists_searches_captures_and_navigates_back`; `ui/companion` case `capture-writes-a-note-file-into-the-synced-folder`; the desktop shell tests | passed |
| Android runs as a Gradle-free native app | `crates/mneme-android` (`android_main`, `render::run`), `tools/build-mneme-android.sh` | APK built with `aapt2`, `zipalign` and `apksigner`, installed and started on a Pixel 9 Pro Fold | passed |
| The phone shell is one-pane with Back | `mobile::Route`, `push_route`, `Message::Back`, the NativeActivity back handling | `ui/companion` case `back-returns-through-each-phone-route`; on the phone, note to details and back with the system gesture | passed |
| The workspace stays outside the synced folder | `WorkingTree::External`, `Workspace::create_for_external_folder`, `Vault::ensure_external_folder`, `mobile::State::workspace_path` | `an_external_folder_workspace_keeps_its_ledger_and_lock_out_of_the_notes`, `an_unknown_working_tree_marker_is_refused`; `ui/companion` case `workspace-stays-outside-the-synced-folder`; on the phone, `/sdcard/Sync/Mneme` held only notes and Syncthing files | passed |
| Folder access is granted by the user | `Route::Access`, `Effect::OpenAllFilesSettings`, `platform::open_all_files_access` | on the phone, the grant page opened for Mneme only; the vault opened once access was on | passed |
| The phone reads, searches and captures | `mobile::State` list, note, search and capture routes | `ui/companion` cases `capture-writes-a-note-file-into-the-synced-folder` and `search-and-inbox-work-in-the-phone-layout`; on the phone, a search for "Pixel" found the capture, and the capture reached the desktop's `~/Sync/Mneme` through Syncthing and the desktop app's note list | passed |
| The Inbox keeps its review decisions | `mobile::State::open_inbox`, `open_proposal`, `decide_proposal` | `inbox_proposal_uses_first_note_as_workspace_controller`; `ui/companion` case `search-and-inbox-work-in-the-phone-layout`; on the phone, the Inbox showed proposals, activity and conflict copies | passed |

## Block references and outliner editing (`add-block-references`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-block-references`; the baseline is
[`openspec/specs/block-references/spec.md`](../openspec/specs/block-references/spec.md).
The change is app-only, adds no crates, and closes
[#46](https://github.com/OnixResearch/mneme/issues/46).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Blocks are named in the note's own text | `mneme_notes::linking::blocks::{markers, name}`; Copy block link in the shell's `editing::outliner` | `markdown_ids_name_paragraphs_items_headings_and_logseq_bullets`, `asciidoc_ids_come_from_attribute_lines_and_leading_anchors`, `duplicates_keep_the_first_and_malformed_or_coded_markers_are_text`, `naming_adds_one_marker_only_where_none_names_the_block`, `copying_a_block_link_names_the_block_once_as_one_undo_step`; `ui/blocks` cases `markdown-blocks-are-named-in-their-text`, `asciidoc-blocks-are-named-by-anchors` and `copying-a-block-link-names-the-block-once`; under Xvfb Ctrl+Shift+C added `^b18d21` and the X clipboard held `[[Garden#^b18d21]]` | passed |
| Block links and embeds resolve through the index | `NoteIndex::{markers, find_block}`, `LinkReport::blocks`, `preview::transclusion::{resolve, labelled}`, `navigation::jump_to_heading` | `block_references_resolve_per_revision_and_report_what_is_missing`, `block_links_and_embeds_keep_their_block_id`, `block_links_open_their_note_at_the_block_and_uuids_show_its_text`; `ui/blocks` cases `block-links-resolve-through-the-index`, `an-embedded-list-item-shows-its-children` and `renaming-a-note-keeps-its-block-links`; under Xvfb a block link opened its note at the block, a `((uuid))` showed its block's text, an embed showed an item with its children and the Links tab listed a broken block link | passed |
| Markdown lists edit as outlines | `mneme_notes::editing::outline::lists::{shift, item_at, ancestors}`; `editing::outliner::{list, zoomed, breadcrumb}`; the vault settings section `outline` | `indenting_takes_the_children_along_and_needs_a_sibling_before`, `outdenting_and_moving_keep_every_other_byte`, `tab_indents_and_moves_carry_children_as_one_undo_step_each`, `collapsed_items_are_kept_per_vault_and_never_written_to_the_note`, `zoom_follows_the_caret_item_and_steps_out_through_its_parents`; `ui/blocks` case `outliner-edits-move-items-with-their-children`; under Xvfb Tab, Alt+Shift+Up, Ctrl+. and a collapse toggle | passed |

## Phone reading (`add-phone-reading`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-phone-reading`; the baseline is
[`openspec/specs/phone-reading/spec.md`](../openspec/specs/phone-reading/spec.md).
The change is app-only, adds no crates, and follows up
[#37](https://github.com/OnixResearch/mneme/issues/37).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| The phone renders notes | `preview::view::{block, Messages, ShellBlock}`; the phone shell's `rendered_view` and Source toggle | `a_rendered_link_opens_its_note_and_back_returns_through_the_trail`; `ui/reading` case `a-rendered-link-opens-its-note-and-back-returns`; on a Pixel 9 Pro Fold a synced note rendered headings, links, nested and numbered lists, checklist boxes, a table, highlighted code, a quote and a footnote reference | passed; formulas and diagrams do not draw at the phone's scale factor |
| Links open notes on the phone | the phone shell's `follow_link`, its note trail and Back | the same test and case; on the Pixel `[[Welcome]]` opened Welcome and the system Back returned | passed |
| Dragging scrolls on Android | the Android runner's `Gesture` in `crates/mneme-android/src/render.rs` | on the Pixel a swipe scrolled a long note, a drag that started on a list row opened nothing, and a tap on a row opened its note | passed on the device; no automated test |

## Plugin host (`add-plugin-host`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-plugin-host`; the baseline is
[`openspec/specs/plugin-host/spec.md`](../openspec/specs/plugin-host/spec.md).
The change is app-only, adds the wasmi 2.0 interpreter, and implements
[#40](https://github.com/OnixResearch/mneme/issues/40).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Plugins run sandboxed | `notes::workers::plugins::{load, run}`: wasmi with fuel and memory limits on a thread of its own, and only the three `mneme` imports | `a_looping_growing_or_trapping_plugin_is_stopped_and_reported`, which also traps an endlessly recursing plugin, `a_module_that_imports_anything_but_the_host_is_not_loaded`; `ui/plugins` case `limits-stop-a-plugin`; under Xvfb a module importing WASI was listed as not loaded | passed |
| Plugins reach only what the reader grants | `read_note` behind `notes.read`; `vault::plugins::Standing::is_allowed` | `a_refused_read_cannot_tell_a_missing_note_from_a_hidden_one`; `ui/plugins` case `a-refused-read-learns-nothing` | passed |
| Manifests and answers are checked | `vault::plugins::{check, answer}` | `a_manifest_lists_its_capabilities_in_order_and_ties_extensions_to_them`, `an_answer_carries_only_what_its_call_and_grant_allow` | passed |
| Plugin changes are proposals | `proposals`, `keep_pending`, `Vault::accept_proposed`, `Vault::commit_created`; the Inbox's plugin edits and the import review | `a_plugin_edit_waits_in_the_inbox_until_accepted_and_changed_code_asks_again`; `ui/plugins` cases `an-edit-waits-until-the-reader-accepts` and `an-import-waits-for-confirmation`; under Xvfb an edit waited in the Inbox until Accept and an import until "Create these notes" | passed |
| Grants follow the vault and the plugin's code | `vault::plugins::{grant, standing}`; `grants` and `keep_grant` in the vault's settings | `a_grant_holds_only_for_its_digest_and_only_what_was_asked`, `changed_code_does_not_run_on_its_old_grant`; `ui/plugins` case `changed-code-asks-again` | passed |
| Plugin views show the plugin's layout | `Layout::Plugin` in `listing::query`; the shell's `due` and `laid_view` | `ui/plugins` case `a-layout-returns-markdown`; under Xvfb a `layout: plugin` view showed the plugin's table and link | passed |
| Imports pass names and text | the shell's `picked` and `import_input` | `a_picked_file_that_is_not_text_is_left_out_and_named` | passed |

## Comment records (`add-comment-records`, archived)

Archived 2026-11-15 as
`openspec/changes/archive/2026-11-15-add-comment-records`; the baseline is
[`openspec/specs/comment-records/spec.md`](../openspec/specs/comment-records/spec.md).
The engine change is mneme-core `cfd7c548` (comment records, pinned sources,
the agent API's review rule and the scoped exchange), and the change
implements [#47](https://github.com/OnixResearch/mneme/issues/47).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Comments are records that never edit notes | engine `build_comment`/`CommentView` with a pinned `source-revision`; `linking::comments::{threads, is_resolved}`; `Vault::{add_comment, resolve_comment, comments}` | engine `build_comment_round_trips_through_comment_view`, `forget_removes_comment_with_its_note`; `replies_and_resolutions_fold_into_their_threads`, `a_reply_cycle_does_not_hang_or_show`, `mentions_name_each_actor_once_and_skip_mail_addresses`; `ui/comments` cases `a-comment-never-edits-the-note`, `a-reply-and-a-resolution-are-later-records`, `a-comment-about-an-earlier-text-is-marked`; under Xvfb a comment, a reply and a resolution left the note unchanged and an edit marked the comment as about an earlier version | passed |
| Comment text is bounded | `linking::comments::check_text`; the engine's comment domain check | `a_comment_needs_bounded_text`, engine `empty_text_is_refused`, `oversized_text_is_refused`; `ui/comments` case `blank-or-oversized-text-is-refused` | passed |
| Comments from others are reviewed first | the exchange's proposed comments; the agent API's `refuse_unreviewed_comment`; `Status::decided`; `Vault::decide_comment` and the Inbox's waiting comments | engine `signed_import_turns_open_comment_into_proposed`, `record_admits_only_proposed_comments_by_the_caller`; `only_an_accepted_resolution_resolves`; `ui/comments` cases `an-imported-comment-waits-for-the-reader`, `an-agent-comment-waits-for-the-reader`, `an-imported-resolution-resolves-only-when-accepted`; under Xvfb a comment written in an independent vault and carried by `mneme exchange` waited in the Inbox marked as mentioning the reader, and **Accept** showed it beside the receiving vault's copy of the note | passed |
| Scopes decide what is shared | engine `export_workspace` with scopes, `Peer::scopes` and `Error::ScopeNotAccepted`; `mneme exchange export --scope`, `trust --scope` and the version-two trust file | engine `a_bundle_in_a_scope_the_peer_is_not_trusted_for_is_refused_by_name`, `records_in_unshared_scopes_stay_on_the_device`; `ui/comments` case `a-bundle-from-an-unaccepted-scope-is-refused`; `mneme exchange import` refused a peer trusted only for `project:other` with the scope `user:default` named, and a version-one trust file with the instruction to trust peers again | passed |

## Recognized text review (`add-recognized-text-review`, archived)

Archived 2026-11-17 as
`openspec/changes/archive/2026-11-17-add-recognized-text-review`; the baseline
is [`openspec/specs/recognized-text-review/spec.md`](../openspec/specs/recognized-text-review/spec.md).
The engine change is mneme-core `5cd68ef` (recognized-text selection and the
part of a capture each run covers), and the change implements
[#50](https://github.com/OnixResearch/mneme/issues/50); media still
transferring is shown since [media exchange](#media-exchange-add-media-exchange-archived).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Notes reference media by pinned targets | `linking::media::{references, parse_target, target}`, with a reference bounded by link or macro syntax and each capture counted once; the preview's audio block and audio labels in hover cards and on the phone; `render_audio` and `append_audio` in the exports | `references_are_found_in_source_order_once_each`, `a_target_continued_by_another_hex_digit_is_not_a_reference`, `a_reference_is_bounded_by_link_or_macro_syntax`, `one_capture_counts_once_whatever_it_is_embedded_as`, `only_a_whole_canonical_target_names_a_medium`, `an_audio_memo_is_named_as_not_exported_rather_than_a_missing_image`; under Xvfb the memo's note showed an audio block that opened the Media tab | passed |
| Vault search finds recognized text at its location | `CatalogNote.recognized` read by `CatalogRecognition` from a full-history view at the catalog's revision; `search::passages`, whose line units match as note lines do and whose line passages hold matches no single segment holds; **Show more passages** pages them; a recall citation of a processed copy is placed on the capture a note references through the engine's `location_on_capture` (the application's search over a vault's captures has no test of its own), and an answer for an older or abandoned placement opens nothing | `a_recognized_passage_is_found_with_its_media_location`, `terms_of_one_clause_may_match_the_note_and_its_recognized_text`, `a_line_anchored_pattern_matches_an_unaligned_line`, `a_line_query_across_segments_yields_the_line`, `every_line_that_matches_counts_even_beside_a_matching_segment`, `unavailable_recognized_text_makes_a_report_incomplete`, `a_citation_placed_after_the_reader_moved_on_opens_nothing`, `a_newer_citation_is_not_lost_to_an_older_answer`; engine `searchable_recognition_quotes_return_typed_locations_under_scope`; `ui/recognized-text` cases `a-transcript-phrase-is-found-by-search-and-recall-at-one-interval`, `a-handwritten-page-phrase-locates-its-page-region`, `machine-text-is-searched-without-accepting-claims`; under Xvfb a search for a transcript phrase listed the passage at 0:01–0:04 and opened it in the Media tab | passed |
| The Media tab shows originals, texts and locations truthfully | `Vault::media_review`; `views::media` with the region canvas drawn through `preview::view::canvas_frame` | `an_invalidated_alignment_yields_passages_without_locations`; `ui/recognized-text` case `invalidated-alignment-and-unavailable-originals-are-reported-truthfully`; under Xvfb the focused page region was outlined (accent stroke at its edge, tinted interior, the rest of the page unchanged) | passed |
| Audio plays one passage | `model::audio::Player` seeks before queueing a duration-limited Rodio source | The archived Xvfb/PipeWire test held 3.0 s of the passage tone (1.0–4.0 s) and none of the following tone. After the decoder repair, `a_retained_slice_excludes_the_prefix_and_suffix` checked a nonzero start without a device, and the [packaged Linux replay](live-dictation.md#playback-of-a-recovered-passage) matched recovered audio at a virtual output. | passed for the observed intervals |
| Saved dictation plays without recovery | `editing::dictating` selects saved text without delivery or publication; `editing::media` shares the transport and rejects cancelled audio reads | `viewing_utterances_does_not_replay_an_unacknowledged_final`, `an_old_session_read_cannot_show_text_after_invalidation`, `stop_rejects_a_pending_original_read`; [packaged offline replay](live-dictation.md#offline-playback-from-saved-utterances) exercises individual Play, position and Stop and compares retained output and state | passed on Linux Xvfb with virtual audio; not physical-input qualification |
| Corrections become the selected text and keep the machine output | `linking::media::correct_segment`; `Vault::{correct_recognized_segment, choose_recognized_text}`, which refuse a changed passage, a replaced text or a changed selection as a conflict; `Text::machine_output`; the shell keeps a correction until it is committed, finds its passage again on every read, and shows why a save failed | `a_correction_moves_later_segments_by_the_edit_length`, `a_correction_refuses_spans_it_cannot_move_faithfully`, `a_correction_saved_while_another_command_runs_is_kept`, `a_failed_correction_is_kept_and_another_notes_failure_is_ignored`, `a_correction_being_typed_follows_its_text_into_a_new_revision`, `a_moved_passage_is_found_by_where_it_lies_on_the_original`, `a_correction_whose_passage_is_gone_is_kept_but_not_saved`, `text_typed_while_a_save_ran_stays_in_the_editor`; engine `a_corrected_text_stays_selected_until_a_reprocessed_result_is_chosen`, `recognition_and_correction_keep_exact_pins_and_shared_evidence_roots`; `ui/recognized-text` cases `a-correction-becomes-the-searched-text-and-old-citations-stay-pinned` (a correction naming another passage, and a second correction of the replaced text, are conflicts) and `a-late-result-never-replaces-a-correction-until-chosen` (a choice against a stale selection is a conflict); under Xvfb a correction typed with Alt+E was found by search, the replaced wording was not, **Show machine output** showed the replaced text, and **Use this recognition** made a later machine result the corrected text | passed |
| Late results never overwrite corrections or join another note | the engine's selection; `apply_review` keyed by document; the panel reset on note change; focus remapped to a corrected passage's new revision | `a_media_read_or_correction_for_another_note_never_reaches_the_open_one`, `the_focus_follows_a_corrected_passage_into_its_new_revision`; engine `choosing_a_partial_reprocess_selects_it_over_an_earlier_correction`; `ui/recognized-text` case `a-late-result-never-replaces-a-correction-until-chosen`; under Xvfb a later machine result was listed as an alternative while the correction stayed selected | passed |
| Scope, forgetting and partial recognition are explicit | the scope checks of `CatalogRecognition::texts`, `shown_text` and the capture in `medium`; forgotten captures' texts suppressed by the engine; coverage labels | `ui/recognized-text` case `scope-denial-forgetting-and-partial-recognition-are-explicit`, which runs with operator access, so only the application's checks keep the other scope's text out | passed |
| The review is usable from the keyboard | `media_*` commands in `keys.rs` and `navigation::chords`, which show the Media tab first when it is hidden; the segment editor focused when a correction opens | `the_keyboard_moves_to_a_passage_and_opens_its_correction`, `a_media_chord_with_the_tab_hidden_only_shows_the_tab`; under Xvfb Alt+7, Alt+., Alt+L and Alt+E opened, focused, played and corrected a passage without the pointer | passed |

## Voice notes (`add-voice-notes`, archived)

Archived 2026-11-17 as `openspec/changes/archive/2026-11-17-add-voice-notes`;
the baseline is [`openspec/specs/voice-notes/spec.md`](../openspec/specs/voice-notes/spec.md).
It implements [#51](https://github.com/OnixResearch/mneme/issues/51) on the
engine's durable recognition jobs, with units planned at given ends and
failed workers' diagnostics from mneme-core `98d533c`. Real-model
qualification is recorded separately from the fixture suite in
[voice notes](voice-notes.md#qualification).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Audio originals are admitted only when they decode within bounds | `model::audio::{sniff, probe}` with the 256 MiB, four-hour and eight-channel bounds; `MAX_AUDIO_FILE_BYTES` checked on a file's length before it is read | `formats_are_told_apart_by_their_first_bytes`; `ui/voice-notes` case `silence-failure-and-malformed-input-make-no-transcript`, whose malformed WAV commits nothing | passed |
| An import retains the original before any transcription | `Vault::import_audio` with `free_title` chosen before the commit, the original's drafts built once, and the original and its note retried on a stale base for up to two minutes, then refused with intake's own reason; `Vault::audio_bytes` reading admitted originals within the 256 MiB audio bound; `mneme audio import`; the Media tab's import field | `ui/voice-notes` case `an-imported-file-is-retained-before-transcription` (bytes, extent, no text, no job, a second memo titled `… 2`); under Xvfb a typed path became a note with its original; 23 imports of 2 MB and 3 of 8.4 MB made while a 13-unit real-whisper transcription committed all succeeded, where 41 of 70 had failed; in a debug build, 2 of 3 imports of 31.7 MB made during a 181-unit transcription succeeded and the third was refused after two minutes with its reason | passed |
| The desktop records voice notes | `model::audio::Recording` over rodio's `recording` feature, asking for mono at 16 kHz and writing 4,096 samples at a time; `editing::voice`; the section shown with no note open | under Xvfb, with the desktop's input linked only to a private PipeWire source fed the JFK excerpt, a 14 s recording held 225,280 samples (14.08 s at 16 kHz mono), Stop made a dated note, and its transcript read the excerpt word for word | passed |
| Interrupted recordings are recovered or discarded | `model::audio::recovered_wav`; the recordings directory listed at startup and after a recording fails to commit, never naming the recording being made or finished, with Recover and a confirmed Discard; the input's error chain; a bounded Stop off the interface's thread and a writer queue that reports lost audio | `a_recording_left_behind_is_recovered_as_its_whole_frames`, `a_recording_without_a_whole_frame_is_not_recovered`; under Xvfb a recording interrupted by SIGKILL was listed, recovered with its notice and transcribed | passed |
| Transcription waits for a configured recognizer | `recognizer::Settings::load` with bounded settings, absolute paths and a required VAD model; the unconfigured and unusable states in the Media tab | `a_configuration_needs_absolute_paths_a_vad_model_and_bounded_settings`; `ui/voice-notes` case `a-capture-made-without-a-recognizer-is-transcribed-later` | passed |
| A transcription job is identified by its recognizer definition | `Settings::recognizer` with the SHA-256 digests of the model, `whisper-cli`, `whisper-vad-speech-segments`, the VAD model and the worker; a job id over the definition and the plan; one actor, `RECOGNITION_ACTOR`, for the CLI and the desktop; `packages.voice-recognizer` | `a_job_runs_its_planned_spans_as_one_actor_and_names_its_definition`; `ui/voice-notes` case `corrections-survive-reprocessing-and-a-new-session`, where another prompt publishes new text beside the corrected text; an original whose text came from an earlier recognizer is shown so, with Transcribe again; `nix build .#voice-recognizer` transcribed the excerpt | passed |
| Transcripts are located on the original whatever the chunking | `model::audio::{unit_ends, quiet_ends}` planning ends in pauses through mneme-core's `UnitPlan::AudioSpans`; `audiocmd::whisper::{speech_regions, located}` transcribing each unit by Silero speech region and placing words by their region's offset | `units_end_in_the_pause_nearest_their_length`, `loudness_frames_keep_their_time_at_any_sample_rate` (which fails at 22.05 kHz when a frame is floored to whole samples), `a_pause_up_to_half_a_unit_away_is_preferred_to_a_cut_in_speech`, `continuous_sound_ends_a_unit_at_its_length_and_no_unit_is_shorter_than_a_second`, `speech_closer_than_a_second_is_one_region_within_the_unit`, `words_are_placed_by_their_region_on_the_capture`, `pauses_and_length_split_passages`; engine `audio_is_divided_into_bounded_chunks_and_a_mismatched_plan_is_refused`; `ui/voice-notes` case `chunked-passages-keep-their-original-time-and-repeat-no-words` (a tone word across the 5 s mark, every word once and in order, a passage at 4.95–5.85 s played there, a failed unit retried, and the same memo at 22.05 kHz heard and placed alike), which fails when a unit hears the wrong audio or units end at fixed lengths; with real whisper, six of seven unit lengths over 11 s and 66 s of speech reproduced the reference exactly and the seventh missed one word inside a unit | passed |
| Silence, noise, failure and malformed input make no transcript | speech found by VAD before recognition; non-speech markers and passages whisper could not place dropped; a failed worker's last diagnostic line in the unit's detail; "No speech was recognized" | `markers_are_dropped_and_parenthesised_speech_is_kept`, `words_that_cannot_be_placed_on_the_audio_are_not_published`; engine `a_failed_worker_says_why_from_the_end_of_its_stderr`; the suite's silence case, whose failing recognizer's reason reaches the report and whose stand-in hears "You" in silence as whisper does, so handing a unit without speech to the recognizer fails it; real-model noise published no text; under Xvfb a silent recording showed "No speech was recognized." | passed |
| Corrections survive reprocessing, late results and restart | recognized text review's corrections and the engine's selection | `ui/voice-notes` case `corrections-survive-reprocessing-and-a-new-session`; `ui/recognized-text` case `a-late-result-never-replaces-a-correction-until-chosen` | passed |
| Stopping, forgetting and scope leave capture and jobs truthful | the job's control cancelled by Stop; the engine's suppression of forgotten captures; the vault's scope check | `ui/voice-notes` case `cancellation-forgetting-and-scope-are-reported-truthfully` (queued when stopped before a unit, cancelled mid-unit and then completed, a forgotten original publishes nothing, another scope denied) | passed |
| Speech is text, never an action | transcripts are only recognized text | the suite's later-transcription case, where a memo saying "delete this note" is found by its words and every note remains | passed |

### Admitted work assurance (`project-admitted-baselines-and-native-gates`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Project every admitted archived change, current baseline requirement and scenario, and archived task as source-digested history without ready work; keep optional experiments outside admitted work | `crates/mneme-cli/src/implementationcmd/projection.rs` | `historical_twelve_change_fixture_retains_all_baselines_without_ready_work`, `changing_an_archived_task_invalidates_its_identity_without_ready_work`, `changing_a_baseline_spec_invalidates_its_obligation_version`, `optional_experiments_stay_outside_admitted_work_and_allow_their_own_paths`, `an_implemented_optional_change_needs_its_one_archive_and_no_active_directory`, `optional_dependency_cycles_and_reserved_names_are_refused`, `a_required_change_may_not_depend_on_an_optional_experiment` | Implemented and archived; Kiln/Lattice intake, trusted capture and acceptance are not claimed. |
| Drive the production desktop with real input in an Xvfb vault and run the installed `.#default` package from its store path in an empty environment; report missing display tools or Nix as unavailable | `scripts/verify-native-ui.mjs`, `scripts/verify-installed-package.mjs`, `scripts/gate-process.mjs`; `crates/mneme-cli/src/implementationcmd/{profile.rs,verify.rs}` | `admitted_catalog_keeps_all_twelve_gates_and_kernel_proof_job`, `a_partial_xvfb_toolchain_names_exactly_the_missing_tools`, `only_the_reporting_gates_turn_exit_77_into_unavailable`, `missing_xvfb_toolchain_is_an_unavailable_native_ui_gate`; `scripts/test-candidate-gates.mjs` | Implemented and archived; the gates belong to candidate profiles, not the repository-completion gate set. |

### Reader-candidate qualification (`qualify-qwen-reader-candidate`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Pin reader and extractor profiles to exact artifact, runtime, prompt, schema and decoding identities; refuse changed controls; emit a device-free `INCONCLUSIVE` report with historical controls and a blocked Qwen arm | `crates/mneme-eval/src/reader/experiment/qualification.rs`; `crates/mneme-cli/src/readercmd.rs`; `fixtures/evaluation/evaluation/qwen38-profile.json`, `qwen38-qualification-report.json` | `profile_fixture_binds_exact_qwen_artifact_and_supported_controls`, `changed_reasoning_or_output_controls_need_a_new_profile_identity`, `extractor_profile_controls_match_the_production_extractor`, `retained_report_is_inconclusive_and_keeps_live_arm_blocked`, `committed_report_fixture_is_what_the_generator_produces`, `private_expected_labels_never_enter_model_request_bytes` | Implemented and archived; the owner did not authorize a live run, so no Qwen outcome is claimed. |
| Validate supervised extractor output before it becomes a proposal: strict JSON, optional uncertainty, size, UTF-8 boundaries and span ranges | `crates/mneme-eval/src/reader/experiment/qualification.rs` | `strict_extractor_fixtures_reject_bad_json_handles_uncertainty_and_size`, `omitted_uncertainty_is_valid_and_valid_claims_remain_pending`, `invalid_utf8_boundaries_and_out_of_range_spans_are_not_proposals` | Implemented and archived; valid claims remain pending proposals. |

### OBLIQ benchmark (`add-obliq-benchmark`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Load a local OBLIQ-Bench task at a pinned revision with duplicate, reference, malformed-qrel and repeated-exclusion refusals, binding every input by digest | `crates/mneme-eval/src/benchmark/obliq/loader.rs` | `obliq/tests.rs`: `duplicate_corpus_ids_are_refused`, `malformed_qrels_and_duplicate_judgements_are_refused`, `both_published_qrels_header_spellings_load`, `a_repeated_query_in_the_exclusion_file_is_refused`, `dataset_revision_requires_a_lowercase_commit_sha` | Implemented and archived |
| Rank with BM25 and native arms without exposing qrels, apply exclusions before truncation and scoring, keep gold and pooled conditions separate with complete denominators | `crates/mneme-eval/src/benchmark/obliq/{mod.rs,ranking.rs}`; `mneme eval benchmark obliq` | `exclusions_are_applied_before_truncation_and_metrics_match_by_hand`, `private_labels_do_not_change_candidate_indexes_or_rankings`, `a_run_scores_each_ranking_after_its_exclusions`, `gold_pooled_revision_and_scope_have_separate_report_identities`, `query_limit_keeps_the_full_dataset_denominator`, `task_wide_exclusions_mask_every_query_and_refuse_inconsistent_files`; five retained full-corpus reports in [benchmarks.md](benchmarks.md#obliq-bench-2026-11-17) | Implemented and archived; Writing is reported incomplete for Mneme's arms |

## Media exchange (`add-media-exchange`, archived)

Archived 2026-11-17 as `openspec/changes/archive/2026-11-17-add-media-exchange`;
the baseline is [`openspec/specs/media-exchange/spec.md`](../openspec/specs/media-exchange/spec.md).
It completes [#50](https://github.com/OnixResearch/mneme/issues/50)'s
transferring state on mneme-core `9f17d7e`, which implements
[mneme-core#5](https://github.com/OnixResearch/mneme-core/issues/5): version 2
bundles with signed asset manifests, verified chunk transfer outside the
store, deferred publication that holds a record back with any original it
needs, wanted-chunk listings, transfer cleanup on barriers and on revoked
trust, and barriers applied once however often an importer repeats them. [Media exchange](media-exchange.md)
gives the layout, limits and states.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Large originals travel beside their signed bundle | `exchangecmd::write_assets` writing each asset's chunks before its bundle, keeping only a chunk file with the vault's bytes and refusing links in the tree; `remove_forgotten_assets` for the export's forgotten digests; the engine's version 2 `export_workspace` and `asset_chunk` | `ui/media-exchange` cases `a-recording-larger-than-a-bundle-arrives-and-its-passages-play` (a 40 s recording in two chunks) and `a-small-recording-travels-inside-its-bundle` (a 3 s recording inside a version 1 bundle); engine `a_recording_larger_than_a_bundle_arrives_in_chunks_and_its_passage_opens`, `small_exchanges_stay_version_one_and_a_later_version_is_refused` | passed |
| An import receives what has arrived | `exchangecmd::receive_assets` offering the present chunks the engine's `wanted_chunks` names before `import_records`, reporting chunks, unusable chunk files, waiting records, refused and pending originals, an original that cannot start within the pending bound waiting while the others go on, a device with a later-version bundle skipped whole; `release_untrusted` before receiving | `ui/media-exchange` case `an-interrupted-transfer-resumes-and-a-corrupt-chunk-is-reported` (a damaged chunk and a grown one reported, a missing one waited for, the transfer released once no bundle names it, all three rewritten by the next export); the arrival case at the pending bound (`transferBoundReached`, nothing kept, then arriving once there is room) and after the first device is no longer trusted (`releasedTransfers`); the small case's later-version bundle (`skippedDevices`); case `a-transfer-that-cannot-start-holds-back-no-other` (the recording that cannot start waits while the started one arrives in the same import); engine `corrupt_substituted_and_oversized_assets_fail_explicitly` (a transfer that fills the bound exactly starts, another cannot), `transfers_already_started_finish_when_the_bound_is_reached`, `chunks_that_make_other_bytes_are_refused_and_removed`, `transfers_of_devices_no_longer_trusted_are_released`, `a_transfer_no_current_bundle_names_is_released`, and the publication planner's unit tests | passed |
| An original arriving is never shown as retained | `model::media::Original::Arriving` from the engine's `pending_assets` for the vault's own scope; the Media tab's original line; `mneme audio transcript` | the arrival case: arriving with 1 of 2 parts and no text, then retained with the first device's bytes and passages, and a recording of another scope pending in the same workspace never named as arriving; engine `a_missing_asset_stays_pending_and_is_never_retained`, `a_derived_original_waits_until_what_it_needs_is_here`, `an_unreadable_transfer_manifest_names_nothing_arriving`, `a_second_source_with_bytes_already_here_arrives_without_chunks`, `bytes_held_in_another_scope_are_not_taken_for_a_peers_source`, `sources_of_the_same_bytes_share_one_chunk_layout` | passed |
| Transfers resume without duplicates | the engine's `transfers/` directory kept across imports and restarts; import keys over the records each commit holds | the resumption case, whose repeated import imports nothing; engine `an_interrupted_transfer_resumes_after_a_restart_without_duplicates` | passed |
| Forgetting reaches a transfer in flight | barriers applied before any chunk is offered; the engine's refusal and `asset-transfers` retention location; a barrier applied once however often it is repeated | `ui/media-exchange` case `forgetting-during-a-transfer-keeps-the-recording-and-its-text-away`; engine `forgetting_during_a_transfer_and_a_delayed_replay_suppress_the_media_and_its_text`, `forgetting_local_bytes_removes_a_pending_transfer_of_them`, `a_barrier_applied_again_after_later_commits_changes_nothing`, `a_barrier_removes_what_arrived_of_its_source_without_the_old_bundle`, `a_barrier_without_a_content_digest_removes_its_sources_transfer`, `a_restored_transfer_of_a_forgotten_source_is_never_named_arriving` | passed |

## Decision workspace (`add-decision-workspace`, archived)

Archived 2026-11-18 as `openspec/changes/archive/2026-11-18-add-decision-workspace`;
the baseline is [`openspec/specs/decision-workspace/spec.md`](../openspec/specs/decision-workspace/spec.md).
It implements [#20](https://github.com/OnixResearch/mneme/issues/20), including
its passage-citation comment, on mneme-core `9f17d7e`.
[Decision workspace](decision-workspace.md) gives the commands and shortcuts.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Investigations retain alternatives, attempts and attributed choices | `model::research` investigations through one CLI/library/desktop service | `ui/research` case `retained-attempts-decisions-and-stale-edits`; the CLI/library parity test | passed |
| Support and impact come from the engine | `model::research::inspection` projecting claims, evidence, ancestry roots and per-decision impact | cases `decisive-assumption-and-independent-support`, `summaries-share-one-ancestry-root`, `typed-edges-do-not-borrow-authority` | passed |
| Native owners keep their authority | read-only Cairn status capture; native work cues kept apart from owner reports | cases `native-adr-owner-lifecycle-is-not-locally-accepted`, `native-work-cues-remain-separate-from-owner-reports`; an actual `cairn adr status` capture with the store unchanged | passed |
| Passages are cited at their exact retained revision | `model::research::passage` with checked source maps; drafts refused before a request | cases `passage-restart-edit-rename-and-exact-capture`, `passage-view-revision-scope-and-forget-fences`, `checked-unicode-repeated-markup-and-code-maps`; `a_draft_selection_never_becomes_a_citation_request` | passed |
| Evidence is reachable from the keyboard and returns to the decision | Alt+Shift+Enter, **Inspect exact evidence**, Alt+Left and **Return to decision** | native run on `work/core` (task 2.3 of the archived change) | passed |

## Project direction (`add-project-direction-context`, archived)

Archived 2026-11-18 as `openspec/changes/archive/2026-11-18-add-project-direction-context`;
the baseline is [`openspec/specs/project-direction-context/spec.md`](../openspec/specs/project-direction-context/spec.md).
It implements [#21](https://github.com/OnixResearch/mneme/issues/21) on
mneme-core `9f17d7e`. [Direction context](direction-context.md) gives the API,
query and bounds.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Direction revisions and attempt bindings are immutable and exact | `mneme_notes::direction` and `model::direction::Service::save`/`bind` | `direction/context` case `history-binding-conflict-and-retry`; native create and edit (task 3.1) | passed |
| Freshness axes stay separate | `mneme_notes::direction::Freshness` | case `separate-freshness-axes` | passed |
| Context is read-only, bounded and current-fenced | `Service::context`, `deliver_cached` and `export` | cases `unknown-outcome-inspection-is-read-only`, `exposure-correction-truncation-and-cached-access`, `independent-support-survives-withdrawal`, `research-projection-cannot-bypass-current-inputs` | passed |
| Human answers apply only in their valid scope | `Service::answer` from the enrolled human channel only | case `human-answers-apply-only-in-their-valid-scope`; the MCP refuses an approval-waiver field | passed |
| Declared local Cairn context keeps owner classes | `model::direction::cairn::inspect` | case `declared-local-context-preserves-classes-and-optional-absence` | passed |
| The desktop fence holds with or without an open note | revalidation polls the direction fence every tick; a save adopts its own revision | `an_open_note_does_not_keep_a_stale_listing`; native run (task 3.2) | passed |

## Portable backup (`add-portable-backup`, archived)

The [archive](../openspec/changes/archive/2026-11-21-add-portable-backup/proposal.md)
and [baseline](../openspec/specs/portable-backup/spec.md) cover #60. The
application's CLI consumes the exact pinned engine archive reader and writer.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| One committed scope in a portable archive | `Workspace::export_portable` gathers eligible record and source history | Engine `portable_backup_preserves_history_attachment_and_memory_records`; `workspace/portable` round trip with the origin removed | passed |
| Verify before a fresh restore becomes visible | `portability::restore` verifies a staging workspace before no-clobber publication | `workspace/portable` damaged archive case; CLI `roundtrip_preserves_the_scope_and_refuses_to_replace_it` | passed |
| Retention survives the move | Export reports omissions, restore installs decisions before replay | Engine `portable_restore_keeps_forgotten_identity_and_content_unreplayable` and `portable_restore_keeps_pre_prune_history_and_blocks_pruned_bytes` | passed |

## Active capture changes

The [capture integration checks](implementation-progress.md#capture-integration-checks)
apply to candidate `205de78` on engine `c0d4105`, not to the shipped baseline.
The active changes have separate evidence requirements:

| Change | Observed evidence | Remaining qualification |
| --- | --- | --- |
| [Handwriting pages](../openspec/changes/add-handwriting-pages/tasks.md) | Production photo/PDF jobs; native correction, reprocess/reopen, failure, exact export and [CropBox alignment](handwriting-pages.md#nondefault-pdf-cropbox-and-original-navigation); [pending renderer fences](handwriting-pages.md#pending-pdf-renders-and-scope) on desktop and in the mobile shell host test | Held-out handwriting population |
| [Native ink](../openspec/changes/add-native-ink/tasks.md) | Retained stroke editing and exact recognition navigation; signed transfer, late-result suppression after Forget, and static-export omissions. [Pending-journal erasure](native-ink.md#pending-recovery-journal-cleanup) passed at the published engine pin; the inspected Android package omits ML Kit. [Native history](native-ink.md#native-correction-reprocessing-and-ink-edits) retained corrections across moves and reprocessing; [no-text controls](native-ink.md#empty-and-partial-ink-reports) retained reports and kept the drawing editable | Android touch routing, lifecycle and physical pen coverage |
| [Live dictation](../openspec/changes/add-live-dictation/tasks.md) | Production incremental adapter; native edit fences, virtual-input interruption, restart and retained playback | Physical microphone disconnect and a streaming run meeting the frozen quality and latency thresholds |
| [Android media](../openspec/changes/add-android-media/tasks.md) | Host capture, review and transport regressions; signed ARM64 debug APK and packaged NativeActivity/bridge classes at `205de78` | Installed runner, physical offline capture, permission/lifecycle, playback, correction and two-way folder exchange |
| [Capture evaluation](../openspec/changes/evaluate-capture-workflows/tasks.md) | 26/26 deterministic lifecycle checks; pinned speech/page development jobs with 84 product checks and a `defer` decision | Fresh held-out populations and missing human/physical measurements; no default changed |

## Open items and limits

The eighty-two archived changes cover sixty-eight product capabilities and
fourteen tooling changes. Their product capabilities in
[`acceptance/required-capabilities.json`](../acceptance/required-capabilities.json)
have a registered required suite set. The five active capture changes are
listed above. Source-bound gate results are in the
[progress log](implementation-progress.md). The open items below describe
limits of the archived baselines unless stated otherwise.

| Change | Capability | Required suites | Status |
| --- | --- | --- | --- |
| `add-verified-decision-kernel` | `verified-decision-kernel` (tooling) | none: tooling carries no acceptance suites | implemented and archived as `openspec/changes/archive/2026-11-12-add-verified-decision-kernel`; baseline [`openspec/specs/verified-decision-kernel/spec.md`](../openspec/specs/verified-decision-kernel/spec.md) |
| `add-external-retrieval-benchmarks` | `external-retrieval-benchmarks` (tooling) | none: tooling carries no acceptance suites | implemented and archived as `openspec/changes/archive/2026-11-13-add-external-retrieval-benchmarks`; baseline [`openspec/specs/external-retrieval-benchmarks/spec.md`](../openspec/specs/external-retrieval-benchmarks/spec.md) |
| `add-beir-retrieval-benchmarks` | `beir-retrieval-benchmarks` (tooling) | none: tooling carries no acceptance suites | implemented and archived as `openspec/changes/archive/2026-11-13-add-beir-retrieval-benchmarks`; baseline [`openspec/specs/beir-retrieval-benchmarks/spec.md`](../openspec/specs/beir-retrieval-benchmarks/spec.md) |
| `extract-headless-engine` | `headless-engine-extraction` (tooling) | none: tooling carries no acceptance suites | implemented and archived as `openspec/changes/archive/2026-11-13-extract-headless-engine`; baseline [`openspec/specs/headless-engine-extraction/spec.md`](../openspec/specs/headless-engine-extraction/spec.md) |

Open rows in this file, with the reason each is not a pass:

| Capability | Open item | Reason |
| --- | --- | --- |
| memory-retention, workspace-transactions | commit and snapshot cost per operation | still grows linearly with retained records (about 8 µs per record for a snapshot and 20 µs for a commit at 4,000 records); the [implementation decisions](implementation-decisions.md#current-mismatches-and-limits) record the measurement |
| memory-retention, workspace-transactions | history entries per view | a view holds at most 1,000,000 history entries; `Workspace::revision_sequences()` refuses more than 1,000,000 revisions |
| vault-index | index bounds and refresh cost | one index holds at most 100,000 notes and parses at most 512 KiB of each; each commit rereads the whole catalog in the background (about 0.67 s at 10,000 notes), and a note switch at 10,000 notes still takes 0.4–0.64 s because a snapshot read is linear in retained records |
| folder-vaults | sync model | changes are found by a walk about every six seconds, not by file-system events; a deleted file's note is reported missing and kept; a same-size edit within the file system's timestamp resolution is seen only after the next change; a walk stops at 100,000 directories or note files |
| note-navigation | navigation limits | a note's links to itself keep the old name after its rename; `xref:` macros and Markdown path links are not rewritten; embeds are Markdown-only, one level deep and show committed text; tabs, history and collapsed folders are not kept across restarts; the folder view and tag list read at most the listed notes |
| notes-first-surface | inbox scope | notes created or edited through the agent API are not activity, since documents carry no actor in the memory view; the inbox shows the newest 200 proposals and 50 events; it follows the window's revision checks rather than a push |
| paste-and-drop | attachment scope | only PNG and JPEG images attach; pasting reads images and copied files through `arboard`, which needs X11 or a Wayland compositor with a data-control protocol, and falls back to text; dropped notes inside a folder vault open only after the folder sync has imported them |
| rendered-editing | editing scope | markup is shown as source inside the open part, not hidden; a selection stays inside one part; a click opens a part with the caret at its end, not where the click was; scrolling to a part opened by keyboard is approximate |
| vault-sync | sync slice | memory records, history, drafts and attached images stay per device; copies are recognised by the Syncthing, Dropbox and Nextcloud name forms only; the first 20 copies are compared, none over 512 KiB; settling replaces whole text |
| desktop-reach | platform and assistive scope | the macOS bundle is built and run on a Mac by hand, not by the verification run, and is not signed or notarized; the Rust test suite has not run on macOS and the pinned Octet flake does not evaluate there; no screen reader support in the pinned toolkit; buttons are not keyboard-focusable; the zoom is not remembered; no phone build |
| structured-views | view and graph scope | front matter is `name: value` lines, not YAML; views live in Markdown notes; cards move by buttons, not by dragging; a view shows 500 rows and a note runs 8 views; the graph shows 400 notes, its layout costs time quadratic in them, and its pan and zoom are not kept |
| markdown-notes | Markdown subset | setext headings, reference links, HTML blocks, footnotes and lazy quote continuation are read as text; front matter is `key: value` lines, not YAML; a Markdown image's pinned target is not an include dependency |
| note-editing | editor limits | undo copies the whole source per step; selecting a find match does not scroll the editor to it; highlighting is a subset scanner; each autosave is a revision whose cost grows with the vault (issue #17) |
| workspace-interface | desktop commands | only a dispatched page fetch and a running transcription can be stopped; every other command runs to completion rather than aborting a write, so cancelling it names the command and keeps the workspace, and a second command is refused until the running one answers; each edit persists the edited note's own draft on the UI thread |
| workspace-interface, notes-vault, note-management, desktop-visual-system, desktop-launcher | native screen-reader support | the pinned Iced fork exposes no native accessibility tree; keyboard, labels and textual cues are the supported path |
| verified-decision-kernel | proof trusted base | the proofs cover the translation of the kernel only; the [README](../README.md#trusted-base-and-non-claims) lists the trusted base and non-claims |
| memory-retrieval, auxiliary-rank-fusion | fused ranking quality | quarter-weight trigram fusion improves equal RRF but remains below lexical-only on LongMemEval_S and held-out SciFact; every product default uses lexical mode; the six LMEB tasks were not rerun for this change ([Retrieval benchmarks](benchmarks.md#weighted-auxiliary-fusion)) |
| lexical-relevance | parameter selection and language | b was chosen on the reported conversational benchmarks rather than a held-out set; SciFact is a later transfer check; the stemmer is English only ([Retrieval benchmarks](benchmarks.md#measurement-limits)) |
| image-attachments | visual interpretation and ancestry | PNG/JPEG retention and display do not implement OCR, generated captions, learned image retrieval or a vision reader; a prose image pin is not a typed evidence-ancestry edge |
| hover-preview | Preview shows at most 12 content blocks | Cards are intentionally bounded by `CARD_BLOCK_LIMIT = 12`. |
| hover-preview | Screen-reader hover-card announcement | The pinned Iced accessibility tree does not provide screen-reader support. |
| keyboard-access | Screen-reader access to controls | The pinned Iced fork does not expose an accessibility tree; screen-reader support remains outside this change. |
| graph-filters | Local graph depth is limited to three links | `DEPTH_LIMIT` is 3; requests are clamped to the supported range of one to three. |
| theme-files | Fonts and spacing cannot be changed by theme files | Fonts are selected at window startup and layout spacing remains fixed tokens scaled by zoom. |
| theme-files | Plugin host is not part of this change | `add-plugin-host` is a separate optional design proposal. |
| bookmarks | Heading selection | The palette bookmarks only the heading containing the caret; to bookmark another heading, move the caret there first. |
| bookmarks | Cross-vault listing | Settings and the sidebar list are per vault; there is no combined bookmark list across vaults. |
| aliases-and-mentions | Scan and front-matter bounds | At most 100 occurrences are returned per target; sources over the 512 KiB index bound are reported as skipped; aliases use the existing property parser, not general YAML. |
| note-templates | Template syntax limits | Date formats support `YYYY`, `MM`, `DD`, `HH` and `mm`; there is no inheritance, per-variable prompt, date localization, or AsciiDoc front-matter parsing. |
| daily-notes | Host time-zone scope | There is no time-zone editing UI or network lookup; the desktop reads the configured `TZ` zone file or `/etc/localtime` and uses UTC if neither can be decoded. |
| daily-notes | TZif footer coverage | An unsupported or missing POSIX footer rule retains the last transition-table offset after the table ends. |
| vault-tasks | Full Obsidian Tasks feature parity | The parser supports checklist state and one each of four date markers; recurrence, priorities, task properties, task-specific search, and task-specific sorting are unsupported. |
| vault-tasks | Local-zone fallback | Agenda uses the shared daily clock's TZif local offset, but falls back to UTC when no readable zone can provide an offset. |
| Capability | Short open item | Reason: concrete limits |
| export-publish | PDF omits raster images and dynamic views | These blocks produce notices; output is bounded to 50,000 text lines and 8 MiB. |
| export-publish | No CLI note-export command | The CLI does not depend on the desktop preview/export renderer; export is exposed through the desktop palette. |
| export-publish | Math and diagrams in exports | HTML and PDF exports keep TeX formulas and Mermaid diagrams as their source text, without highlighting; footnotes become a numbered list. |
| web-clipper | Browser extension and image downloading | Neither is included; images remain links and another producer must call `import_html`. |
| web-clipper | Pages requiring browser rendering | The importer tokenizes bounded UTF-8 HTML/XHTML; it does not execute JavaScript or apply CSS/layout, so client-rendered article content is not captured. |
| note-assistant | Evidence-memory retrieval and memory extraction | Ask searches note passages only (at most eight passages of 4 KiB each); it does not retrieve evidence records or create Inbox proposals from extracted claims. |
| note-assistant | Citation verification | Citation status is a literal source-marker check; semantic support of answer claims is not verified. |
| Capability | Open item | Reason |
| version-history | History and comparison bounds | A page returns at most 10 versions and the UI caches at most five pages; comparisons refuse combined sources over 1 MiB or over 512 lines per source. |
| graph-import | Logseq block semantics | Block identity, embeds, queries and arbitrary macros are not interpreted; block references and macros remain written as text and are reported. |
| graph-import | Notion syntax and import bounds | Rich-text blocks, images and attachments are not imported; nested or escaped Markdown link delimiters are unsupported and reported. CSV files are limited to 8 MiB, 5,000 data rows, 64 columns and 64 KiB per field; views show at most 500 rows. |
| canvas | canvas file and rewrite bounds | Each file is limited to 2 MiB and 10,000 nodes/edges; rename scans are bounded to 1,000 canvas files, depth 32, 10,000 directories and 100,000 entries |
| canvas | undrawn JSON Canvas node kinds and broader editing | Unknown node kinds and `link` nodes are preserved but not drawn; only file, text and group nodes are drawn, with no redo or simultaneous multi-window editing |
| search-operators | Full regular-expression compatibility | Only the ASCII-case-insensitive subset is supported; patterns are limited to 64 characters and 8,000,000 matcher checks, and unsupported syntax is refused. |
| search-operators | Undoing a replacement | A replacement commits one revision; the History tab restores each changed note on its own, and there is no single-step undo of a multi-note replacement. |
| rich-rendering | Full TeX grammar | Only the documented symbol, operator, grouping, script, fraction, root, sum, integral, text and operator-name subset is laid out; unsupported formulas show source and a reason. |
| rich-rendering | General Mermaid and semantic code highlighting | Diagrams are limited to bounded flowchart and sequence subsets; code coloring is lexical, and unknown languages remain plain. |
| keys-and-spelling | Hunspell syntax and file bounds | Supports UTF-8 words and at most 128 short-flag PFX/SFX rules with simple literal, wildcard, character-class and cross-product behavior; files are limited to 4 MiB, words to 50,000, and expansions to 100,000. Aliases, continuation classes, complex flags, compounds and legacy encodings are refused. |
| keys-and-spelling | Source scan and suggestion bounds | Spellchecking runs in source editors, scans at most 2,048 words and 2,048 URL ranges per line, stores at most 2,048 user words, and offers at most five distance-two-or-less suggestions; rendered prose is not spellchecked. |
| richer-views | Formula language | Supports bounded arithmetic, comparisons, conditionals, booleans, concatenation and listed functions only; no arbitrary code, I/O or cross-note formula evaluation. |
| richer-views | Layout and image scope | Calendar shows one configured month; gallery accepts exact pinned-image targets only and does not fetch remote images or arbitrary paths. |
| record-exchange | Desktop command surface | No desktop palette command is wired; record exchange is exposed through the CLI. |
| record-exchange | Transport and bundle bounds | Transport uses a user-managed shared folder only; import is capped at 4,096 files and 64 MiB total, with 2 MiB per bundle and 1 MiB per source blob. |
| android-companion | Phone scope | A note opens as its source text, not rendered; only arm64 is built and the APK is debug-signed; folder access uses all-files access rather than a Storage Access Framework tree, because the workspace's SQLite ledger needs a real path. |
| android-companion | Sync setup | The app never configures the sync tool; the owner shares the folder and ignores nothing else, since the workspace lives in app storage. |
| block-references | Evidence anchors on blocks, editing an embedded block in place, outlines in AsciiDoc | Evidence still cites a revision and byte range; embeds are read-only; only Markdown lists edit as outlines |
| block-references | Collapsed state keyed by item text | Two items with the same text in one note fold together; `[[Note#^id]]` shows its target as written |
| phone-reading | Formulas and diagrams on the phone | The pinned iced renderer places canvas geometry wrongly at a scale factor other than 1, so on the phone their boxes stay empty; the Source toggle shows them |
| rich-rendering | Formulas and diagrams on scaled displays | The same renderer defect empties them on a desktop at scale factor 2; scale factor 1 draws them; canvas boards draw through the same canvas and were not checked |
| phone-reading | Phone limits | Notes are read-only apart from capture; images and view blocks are named, footnote numbers do not jump, checklist boxes do not tick, web links do not open |
| plugin-host | Plugins on the phone | The Android companion does not load plugins |
| plugin-host | A wall-clock deadline | Fuel bounds a call's time because no host function blocks; wasmi 2.0 has no epoch interruption, so there is no separate timer |
| plugin-host | Claims from plugins | Plugins propose note edits; proposing claims stays with the agent API |
| comment-records | Comments in the margin | Comments are listed in a tab beside the note; they are not drawn next to the text they are about |
| comment-records | Commenting on a block or range from the desktop | Records can name a block or range, but the desktop comments on the whole note |
| comment-records | Comments on the phone | The Android companion does not show or write comments |
| comment-records | Exchange from the desktop | Records travel with `mneme exchange` on the command line; the desktop has no exchange controls |
| admitted-work-assurance | External intake, trusted capture and acceptance | Kiln and Lattice own them (#1, #2); the projection and candidate gates are local observations |
| reader-candidate-qualification | No live Qwen run | The owner did not authorize a live model run (#19); the report stays `INCONCLUSIVE` |
| recognized-text-review | Media on the phone | The archived companion names audio memos and images; playback and correction on the active Android media path still need device verification (#53) |
| recognized-text-review | Recognizers | The archived baseline uses voice notes' whisper.cpp. The active PaddleOCR handwriting path has run locally, without a qualified handwriting default (#52) |
| media-exchange | Damaged chunk files | A chunk damaged in the shared folder with its length intact is not rewritten by the next export; the import reports it until it is deleted |
| media-exchange | Repeated checks | Each import reads and checks again the chunks of every original not yet published |
| media-exchange | Memory | Publishing an original holds it in memory, up to 256 MiB, and one import publishes at most 512 MiB |
| media-exchange | Phone and network | The active Android path adds the signed folder transport but lacks a physical two-way exchange receipt. There is no network transport or request for a single original |
| decision-workspace | Focus and screen readers | Buttons are not focusable in the pinned Iced release, so keyboard use goes through chords and the palette; no screen-reader support is claimed |
| decision-workspace | Report pilot | The original historical manifest-reuse result was not recovered, so the pilot stays an inconclusive measurement |
| decision-workspace | Retained representation | A citation to captured Markdown does not preserve the live page or its assets |
| project-direction-context | External owners | Kiln decides under standing delegation policy and owns live campaigns (Kiln #62); external Cairn state and Memory Lab comparisons are not run here |
| project-direction-context | Bounds | A listing holds at most 128 directions and history is bounded, not exhaustive; partial context never establishes that blockers are absent |
| obliq-benchmark | Writing queries over recall's query bound | 95 of the Writing task's 512 queries exceed recall's 4,096-byte query bound, so Mneme's arms fail on them and that run is reported incomplete |

## Verification log (2026-11-11)

These logs record the observed runs on their dates and are historical. The final
gate result for the current tree is in
[the progress log](implementation-progress.md).

| Command | Observed result |
| --- | --- |
| `cargo fmt --all -- --check` | passed |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | passed |
| `cargo test --workspace --all-targets --all-features` | passed: 228 tests across core unit/scenarios, store unit/integration, memory integration, retention integration, Datalog integration, recall integration, API/CLI/MCP integration, document integration, and evaluation unit/harness |
| `just acceptance-dev` | typed-records 36, workspace-transactions 11, evidence-memory 15, memory-retention 9, datalog-views 9, memory-retrieval 16, agent-memory-api 7, document-authoring 7; 110 passed, 0 failed; remaining capabilities unimplemented; exit 0 by explicit development flag |
| `just acceptance` (strict) | exit 1: eight implemented capabilities passed, required capabilities without runners remain unimplemented. |
| `nix build --no-link .#default` | passed on the agent-API source with the CLI, record/workspace/evidence/retention policy, document adapter, Datalog and recall services, API/MCP adapters, SQLite/blob store, and evaluation runner. Invoked with `--option min-free 0 --option max-free 0 --option auto-optimise-store false`; the configured remote builder produced the output. |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, `rust-format`, and `rust-checks` (locked Clippy plus the 228-test workspace run inside the Nix build). |

## Verification log (2026-11-11 desktop UI slice)

| Command | Observed result |
| --- | --- |
| `nix build --no-link .#default` | passed; native `mneme-0.1.0` package built from the pinned Rats source copied into the Nix build tree |
| `cargo test --locked -p mneme-desktop --all-targets` | passed: 9 model tests plus 1 headless Iced/Rats render test (10 total) |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 238 tests |
| Xvfb application smoke | compiled binary opened a mapped `Mneme` window against a real temporary workspace; the process was stopped after evidence capture |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, rust-format, and locked 238-test Rust checks |
| `cargo fmt --all -- --check` (with the private vendor symlink temporarily absent) | passed |

That Nix package build was desktop build evidence only. It did not make strict
acceptance pass, did not exercise the full workspace UI, and did not replace the
`ui/*` acceptance suites, which did not exist at that point in the slice; the
later `ui/*` suites are recorded above.

## Verification log (2026-11-11 UI revision/scope invalidation)

| Command | Observed result |
| --- | --- |
| `cargo test --locked -p mneme-desktop --all-targets` | passed: 11 model tests plus 1 headless render test |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 240 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| Xvfb application smoke with the host `WAYLAND_DISPLAY` unset | mapped window titled `Mneme`; the compiled application started with the two-second revalidation subscription and was stopped after capture |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, rust-format, and the locked Rust checks |
| `nix build --no-link .#default` | passed: native `mneme-0.1.0` package built with the revision/scope invalidation slice |

## Verification log (2026-11-11 bounded entity table)

| Command | Observed result |
| --- | --- |
| `cargo test --locked -p mneme-desktop --all-targets` | passed: 13 model tests, one headless library render test, and one table panel render test |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 243 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| Xvfb application smoke with the host `WAYLAND_DISPLAY` unset | mapped `Mneme` window; the table panel booted within the real application; the process was stopped after capture |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, rust-format, and the locked Rust checks |
| `nix build --no-link .#default` | passed: native `mneme-0.1.0` package with the bounded table |

## Verification log (2026-11-11 bounded entity graph)

| Command | Observed result |
| --- | --- |
| `cargo test --locked -p mneme-desktop --all-targets` | passed: 14 model tests, one headless library render test, and two panel render tests |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 245 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| Xvfb application smoke with the host `WAYLAND_DISPLAY` unset | mapped `Mneme` window with table and graph panels; stopped after capture |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, rust-format, and locked Rust checks |
| `nix build --no-link .#default` | passed: native `mneme-0.1.0` package with the bounded graph |

## Verification log (2026-11-11 claim/evidence inspector)

| Command | Observed result |
| --- | --- |
| `cargo test --locked -p mneme-desktop --all-targets` | passed: 17 model tests, one headless library render test, and three panel render tests |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 249 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| Xvfb application smoke with the host `WAYLAND_DISPLAY` unset | mapped `Mneme` window with editor, table, graph, and inspector panels; stopped after capture |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, rust-format, and locked Rust checks |
| `nix build --no-link .#default` | passed: native `mneme-0.1.0` package with the claim/evidence inspector |

## Verification log (2026-11-11 proposal decisions)

| Command | Observed result |
| --- | --- |
| `cargo test --locked -p mneme-desktop --all-targets` | passed: 20 model tests, one headless library render test, and three panel render tests |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 252 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| Xvfb application smoke with the host `WAYLAND_DISPLAY` unset | mapped `Mneme` window with proposal/claim controls in the real application; stopped after capture |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, rust-format, and locked Rust checks |
| `nix build --no-link .#default` | passed: native `mneme-0.1.0` package with proposal decisions |

## Verification log (2026-11-11 checkpoint/resume)

| Command | Observed result |
| --- | --- |
| `cargo test --locked -p mneme-desktop --all-targets` | passed: 21 model tests, one headless library render test, and four panel render tests |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 254 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| Xvfb application smoke with the host `WAYLAND_DISPLAY` unset | mapped `Mneme` window with checkpoint/resume context in the real application; stopped after capture |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, rust-format, and locked Rust checks |
| `nix build --no-link .#default` | passed: native `mneme-0.1.0` package with checkpoint/resume context |

## Verification log (2026-11-11 recall execution)

| Command | Observed result |
| --- | --- |
| `cargo test --locked -p mneme-desktop --all-targets` | passed: 22 model tests, one headless library render test, and five panel render tests |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 256 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| Xvfb application smoke with the host `WAYLAND_DISPLAY` unset | mapped `Mneme` window with recall execution/cancellation controls; stopped after capture |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, rust-format, and locked Rust checks |
| `nix build --no-link .#default` | passed: native `mneme-0.1.0` package with recall execution/cancellation |

## Verification log (2026-11-11 keyboard accessibility)

| Command | Observed result |
| --- | --- |
| `cargo test --locked -p mneme-desktop --all-targets` | passed: 22 model tests, one headless library render test, and seven panel/shortcut render/state tests |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 258 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| Xvfb application smoke with the host `WAYLAND_DISPLAY` unset | mapped `Mneme` window with keyboard focus/status help; stopped after capture |

## Verification log (2026-11-11 keyboard accessibility)

| Command | Observed result |
| --- | --- |
| `cargo test --locked -p mneme-desktop --all-targets` | passed: 22 model tests, one headless library render test, and seven panel/shortcut render/state tests |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 258 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| Xvfb application smoke with the host `WAYLAND_DISPLAY` unset | mapped `Mneme` window with keyboard focus/status help; stopped after capture |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, rust-format, and locked Rust checks |
| `nix build --no-link .#default` | passed: native `mneme-0.1.0` package with keyboard/focus accessibility |

## Verification log (2026-11-11 workspace-interface acceptance)

| Command | Observed result |
| --- | --- |
| `cargo run --locked -q -p mneme-cli -- eval run --fixtures fixtures/evaluation --required acceptance/required-capabilities.json --report /tmp/ui-acceptance-report.json --allow-incomplete` | `workspace-interface` passed; `ui/snapshot` 2, `ui/edit` 3, `ui/evidence` 3, `ui/render` 1 cases passed; totals 119 passed, 0 failed, 0 unimplemented |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 258 tests |
| `nix flake check --no-write-lock-file` | passed after staging the archive and acceptance fixtures |
| `nix build --no-link .#default` | passed: native package with the UI acceptance harness |
| strict acceptance | 119 cases pass; exit 1 only because consolidation, Prolog, and evaluation capabilities remain unimplemented |

## Verification log (2026-11-11 evaluation schemas)

| Command | Observed result |
| --- | --- |
| `cargo test --locked -p mneme-eval` | passed: schema unit tests plus 4 harness honesty tests |
| `cargo fmt --all -- --check` | passed |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| `npm run check` | passed |
| `nix flake check --no-write-lock-file` | passed: documentation, loop-control, rust-format, and locked Rust checks |
| `nix build --no-link .#default` | passed: native package with evaluation schemas |

## Verification log (2026-11-11 synthetic histories)

| Command | Observed result |
| --- | --- |
| `cargo test --locked -p mneme-eval` | passed: history schema/loading tests, schema tests, and 4 harness honesty tests |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 264 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| `nix flake check --no-write-lock-file` | passed |
| `nix build --no-link .#default` | passed |

## Verification log (2026-11-11 schema/transport conformance)

| Command | Observed result |
| --- | --- |
| `cargo run --locked -q -p mneme-cli -- eval run --fixtures fixtures/evaluation --required acceptance/required-capabilities.json --report /tmp/transport-acceptance.json --allow-incomplete` | `typed-records/schema` 6, `typed-records/transport` 15, `api/cli` 4 cases passed; totals 121 passed, 0 failed |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 264 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| `nix flake check --no-write-lock-file` | passed |
| `nix build --no-link .#default` | passed |

## Verification log (2026-11-11 workspace recovery adversaries)

| Command | Observed result |
| --- | --- |
| Acceptance development run | workspace/commit 3, idempotency 2, recovery 3, publication 2, barriers 2 passed; totals 122 passed, 0 failed |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 264 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| `nix flake check --no-write-lock-file` | passed |
| `nix build --no-link .#default` | passed |

## Verification log (2026-11-11 document/evidence coverage)

| Command | Observed result |
| --- | --- |
| Acceptance development run | documents/* 7, evidence/* 15, recall/* 16 passed; totals 122 passed, 0 failed |

## Verification log (2026-11-11 temporal, retention, and erasure coverage)

| Command | Observed result |
| --- | --- |
| Acceptance development run | evidence/lifecycle 4, recall/scope 7, retention/* 9 passed; totals 125 passed, 0 failed |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 264 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| `npm run check` | passed |
| `nix flake check --no-write-lock-file` | passed |
| `nix build --no-link .#default` | passed |

## Verification log (2026-11-11 bounded Datalog/retrieval coverage)

| Command | Observed result |
| --- | --- |
| Acceptance development run | datalog/completeness 3, datalog/limits 3, datalog/rules 4, recall/budget 3 passed; totals 126 passed, 0 failed |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 264 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| `npm run check` | passed |
| `nix flake check --no-write-lock-file` | passed |
| `nix build --no-link .#default` | passed |

## Verification log (2026-11-11 staged evaluation coverage)

| Command | Observed result |
| --- | --- |
| Acceptance development run | evaluation/harness 6 passed; totals 132 passed, 0 failed |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 264 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| `npm run check` | passed |
| `nix flake check --no-write-lock-file` | passed |
| `nix build --no-link .#default` | passed |

## Verification log (2026-11-11 task-continuation coverage)

| Command | Observed result |
| --- | --- |
| Acceptance development run | evaluation/continuation 5 passed; totals 137 passed, 0 failed |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 264 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| `npm run check` | passed |
| `nix flake check --no-build --no-write-lock-file` | passed |
| Full `nix build` / `nix flake check` | blocked: shared pool ~1.5 GiB available; daemon `No space left on device` |

## Verification log (2026-11-11 baseline/external-adapter coverage)

| Command | Observed result |
| --- | --- |
| Acceptance development run | evaluation/baselines 9 passed; totals 146 passed, 0 failed |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 264 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| `npm run check` | passed |
| `nix flake check --no-build --no-write-lock-file` | passed |
| Full `nix build` / `nix flake check` | blocked: shared pool ~577 MiB available; daemon `No space left on device` |

## Verification log (2026-11-11 report observations)

| Command | Observed result |
| --- | --- |
| Acceptance development run | evaluation/reporting 5 passed; totals 151 passed, 0 failed; memory-evaluation capability passed |
| `cargo test --locked --workspace --all-targets --all-features` | passed: 264 tests |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| `npm run check` | passed |
| `nix flake check --no-build --no-write-lock-file` | passed |
| Full `nix build` / `nix flake check` | blocked: shared pool ~500 MiB available; daemon `No space left on device` |

## Memory consolidation (`add-memory-consolidation`, archived)

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 1.1 | Consolidation-specific memory-ir reuse/license assessment maps epoch/authority context, bounded completeness, summary admission, and proposal semantics to Mneme-owned implementation boundaries | [reuse assessment](reuse.md#consolidation-reuse-assessment-2026-11-11) at memory-ir `5c1ee96c47aa574a4375af07ce91d59aa7d8b70c` | passed |
| 1.2 | Job/batch coverage, exact input units, typed proposals, support review, disposition, accepted-assertion references, and acceptance preconditions; fixtures distinguish observations, model-proposed claims, accepted assertions, and procedural suggestions | `mneme_consolidation::fixture() -> Fixture`; 6 crate tests; `disabled_capability_leaves_baseline_workspace_usable` covering class separation, unsupported acceptance refusal, complete coverage, accepted lifecycle, and partial coverage | passed |
| 2.1 | Pinned authorized recall-batch construction retains scope, requested/served revisions, eligibility generation, mode coverage, omissions, truncation, and unpinned candidates; absence/cleanup proposals are refused unless complete declared coverage permits them | `InputBatch::from_recall`, `allows_absence_or_cleanup`, `validate_proposal_against_batch`; `ranked_recall_batch_retains_limitations_and_blocks_cleanup`, `cleanup_requires_complete_coverage` | passed |
| 2.2 | Deterministic extractive summaries and optional extractor proposals validate reviewed input identity, span bounds, and exact quoted bytes; generated proposals stay unsupported hypotheses until a separate attributed semantic-support review, and unsupported detail cannot be accepted through a valid citation | `DeterministicGenerator`, `Extractor`, `generate_extracted`, `record_support_review`; 3 generator tests | passed |
| 2.3 | Premises carry distinct ancestry roots and authority; repeated summaries deduplicate to one independent root; proposals record recorded time separately from valid time; disputes remain pending; supersession by later ingestion alone is refused for authored facts while explicit correction is allowed | `ConsolidationProposal::independent_support_count`, `ProposalPremise::{ancestry_roots,authority}`, `ConsolidationProposal::recorded_at`, `SupersessionBasis`; tests `copied_summaries_share_one_independent_root`, `later_ingestion_cannot_supersede_authored_fact`, `dispute_remains_pending_and_does_not_rewrite_accepted_assertion`, `valid_and_recorded_times_are_separate` | passed |
| 2.4 | Durable file-backed job progress resumes without replaying completed inputs or duplicate proposal IDs; cancellation and time limits stop before marking the current unit; retry identity distinguishes policy/extractor changes; interruption between units preserves completed progress | `JobRunner`, `JobProgress`, `ProgressStore`, `JobControl`, `classify_retry`; tests `retry_resumes_without_duplicate_proposals`, `cancellation_keeps_completed_units_and_does_not_advance`, `time_limit_blocks_completion`, `policy_change_is_a_new_run_identity`, `progress_store_roundtrips_and_resumes` | passed |
| 3.1 | Read-only proposal inspection plus separate acceptance/rejection commands recheck proposal revision, base revision, target revisions, source digests, support review, and terminal disposition; stale, changed, altered, repeated, and already-decided commands return explicit conflicts or prior outcomes | `ProposalRegistry`, `AcceptanceCommand`, `RejectionCommand`, `CommandOutcome`; tests `inspection_is_read_only`, `stale_base_changed_target_and_altered_source_conflict`, `repeated_acceptance_returns_the_recorded_outcome`, `different_key_after_acceptance_conflicts`, `rejection_is_separate_and_idempotent` | passed |
| 3.2 | Generation rejects forgotten inputs and pruned-byte quotations while allowing retained claim envelopes; acceptance checks scope, eligibility generation, forgotten evidence, source digests, and pruned-byte requirements, returning explicit conflicts | `InputAvailability::{Forgotten,Pruned}`, generator validation, `AcceptanceState`, `SourceState`, `ConflictKind`, `RegistrationRefusal`; tests `registration_refuses_premises_that_are_not_quotable`, `forgotten_evidence_blocks_acceptance_and_replay`, `pruned_bytes_block_quotation_but_allow_claim_envelope`, `generation_scope_and_policy_changes_conflict`; evaluation cases `explicit-forget-blocks-acceptance`, `pruned-bytes-preserve-claim-envelope` | passed |
| 3.3 | Procedural proposals require a separate typed validator and acceptance command; normal assertion acceptance refuses them; validators inspect content as data, cannot claim execution, and do not change worker privileges or canonical procedure content | `ProcedureValidator`, `validate_procedure`, `ProcedureAcceptanceCommand`, `ProposalRegistry::accept_procedure`; tests `normal_acceptance_requires_the_procedure_validator`, `procedure_validation_cannot_execute_or_change_privileges`, `rejected_or_executing_validators_cannot_accept_procedure` | passed |
| 4.1 | Consolidation suites cover supported/unsupported extraction, evidence preservation, partial-run retry, promotion/stale/idempotent acceptance, later-ingestion supersession refusal, forget, and pruning boundaries; evaluation reports stage usefulness separately with downstream usefulness unscored | `consolidation/summary` 3, `consolidation/promotion` 4, `consolidation/invalidation` 2 cases; the suites drive the deterministic in-memory generator, and the support gate is covered by the crate tests rather than by an acceptance case; [evaluation note](consolidation-evaluation.md) | passed with the in-memory-model limitation |

## Prolog reasoning (`add-prolog-reasoning`, task 1.1)

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 1.1 | Prolog-specific memory-ir reuse/license assessment maps immutable context, restriction/effects, completeness, negative reasoning, evidence/proposals, and the no-cross-engine-callback boundary; no engine selection or source import is assumed | [reuse assessment](reuse.md#prolog-reasoning-reuse-assessment-2026-11-11) at memory-ir `5c1ee96c47aa574a4375af07ce91d59aa7d8b70c` | passed |

## Prolog reasoning (`add-prolog-reasoning`, archived)

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 1.2 | Scryer 0.10.0 and SWI 10.0.2 conformance probes for bounded positive queries, cancellation, cyclic terms, and clause provenance; Scryer selected only for a minimal uncertified positive profile with host isolation, finite-term codec, allowlists, and no negation/effects | `scripts/prolog-engine-conformance.mjs`; [engine evaluation](prolog-evaluation.md) | passed |
| 1.3 | Disabled-by-default capability metadata, exact engine/profile identity, advertised features, finite term profile, engine-neutral goals/rules/assumptions/limits, qualified result envelopes, premises/assumptions/certification, and reviewable plan/fact proposals; unadvertised features and oversized/non-finite terms are refused | `mneme_prolog::{CapabilityMetadata, Request, Outcome, ExecutionStatus, PlanProposal, FactChangeProposal, Term}`; 6 crate tests; `disabled_capability_leaves_baseline_workspace_usable` | passed |
| 2.1 | Immutable input-image construction from one memory view and selected Datalog results; verifies view/revision, scope, eligibility generation, rule context, derivation scope/revision, and every canonical premise; rejects mixed revisions, stale barriers, hidden-scope premises, missing premises, and mixed rule contexts | `mneme_prolog::snapshot::{build_input_image, InputImage}`; tests `builds_one_immutable_image_with_context_and_coverage`, `mixed_revision_and_stale_generation_are_rejected`, `hidden_scope_premise_is_rejected` | passed |
| 2.2 | Advertised predicate allowlists plus explicit forbidden effect/dynamic/meta predicates; finite typed encoding and solution serialization enforce depth, collection, and output budgets; unadvertised/effectful goals and oversized output fail before host effects | `CapabilityMetadata::ensure_request`, `is_forbidden_predicate`, `encode_term`, `encode_atom`, `serialize_solution`; tests `effectful_and_unadvertised_predicates_are_refused`, `finite_encoding_and_output_budgets_are_enforced` | passed |
| 2.3 | Per-request external Prolog worker with temporary script/output files, host wall-clock and output budgets, cooperative cancellation, process termination/reaping, and fresh reset; outcomes distinguish complete, partial, timeout, cancelled, and failed; timeout tests leave workspace operations usable | `mneme_prolog::process::{run_worker, WorkerControl, WorkerLimits, WorkerOutcome}`; the product entry point is `mneme_prolog::run_query` behind `mneme memory prove`; fake-engine tests run always, and the real-engine tests in `crates/mneme-prolog/tests/prolog.rs` (for example `real_engine_worker_status_reflects_the_process`) fail loudly when `MNEME_SCRYER_PROLOG` is unset instead of passing without an engine (the dev shell and `rust-checks` set it) | passed; the real-engine result depends on the environment variable being set |
| 2.4 | Premise ancestry roots and independent-support counting; certified solutions require complete premise chains and no assumptions; request-local assumptions must be declared and keep solutions uncertified; pruned sources with spans are rejected, pruned no-span envelopes are disclosed as unavailable; uncertified fallback requires a reason and cannot claim certification | `Solution::{independent_support_count, unavailable_premises, validate}`, `PrologResult::validate_for_request`; tests `copied_premises_share_one_independent_root`, `certified_solution_needs_a_complete_premise_chain`, `hypothetical_assumptions_remain_uncertified_and_must_be_declared`, `pruned_premises_disclose_unavailable_bytes_without_quotes`, `uncertified_fallback_requires_a_reason` | passed |
| 3.1 | Guarded negation and aggregation are explicitly disabled in the initial profile; any advertised or requested feature is rejected; the negative-condition evaluator returns Established only for complete, ground, completed, unpruned, within-limit searches and Unknown otherwise | `evaluate_negative_guard`, `NegativeConditions`, `Feature::{GuardedNegation,Aggregation}` validation; tests `guarded_negation_and_aggregation_are_disabled`, `incomplete_or_pruned_conditions_never_establish_negative` | passed |
| 3.2 | Plan proposals carry pinned base/scope/evidence and are accepted only through a separate compare-and-swap command; acceptance rechecks plan revision, base, preconditions, source digests, forgotten/pruned support, and idempotency; acceptance records a decision and never executes actions or applies effects | `mneme_prolog::execution::{PlanRegistry, PlanAcceptanceCommand, PlanOutcome}`; tests `acceptance_records_decision_without_executing_action`, `stale_base_and_changed_preconditions_conflict`, `erased_source_is_a_conflict`, `repeated_acceptance_returns_prior_outcome` | passed |
| 4.1 | Conformance suites cover disabled capability while baseline workspace remains usable, allowlists/finite terms, mixed-revision images, denied cross-engine callbacks, timeout/cancellation with baseline responsiveness, plan conflicts/idempotency/no effects, transient output not reinserted, and rollback to baseline | `prolog/bounds` 4, `prolog/cancellation` 3, `prolog/proposals` 6 cases | passed for the adapter boundary; the cross-engine denial is the adapter's allowlist, not an engine sandbox, and certified proofs remain unavailable |

## Issue-driven capabilities (archived 2026-11-14)

The campaign's app verification reported 340 Rust tests, warnings-denied Clippy,
scoped rustfmt, strict Octet clean, full-catalog Octet at 1,699 accepted
identities in the same ten families, and strict acceptance with 243 cases passed
and every required capability satisfied. The engine verification reported 686 Rust tests,
warnings-denied Clippy, strict Octet clean, full-catalog Octet at 1,474 accepted
identities with zero new and zero stale, and 128 kernel theorems over 47
functions with identical translation and standard axioms only. The final
source-bound ten-gate controller result is parent-owned and is not claimed here.

### Versioned work projection (`project-versioned-openspec-work`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Produce deterministic, versioned, source-bound work identities; refuse invalid mappings, cycles and blocked prerequisites without claiming acceptance | `crates/mneme-cli/src/implementationcmd/{projection.rs,source.rs,implementationcmd.rs}` | `repeated_discovery_is_deterministic_and_source_bound`, `specification_and_profile_edits_invalidate_the_slice_version`, `checked_checkbox_changes_identity_without_issuing_acceptance`, `dependency_cycles_are_rejected_before_work_emission`, `partial_and_blocked_work_do_not_hide_independent_ready_work` | Implemented and archived; current repository projection still requires slice maps for every package before it can report projected work. |

### Candidate-slice local verification (`verify-candidate-work-slices`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Run admitted profiles with bounds, timeout/cancel cleanup, retained logs and source-drift refusal; reports remain local observations, not external acceptance | `crates/mneme-cli/src/implementationcmd/{profile.rs,verify.rs}` | `admitted_catalog_keeps_all_twelve_gates_and_kernel_proof_job`, `full_product_profile_cannot_drop_a_gate`, `timeout_kills_and_waits_for_the_gate_process_group`, `operator_cancellation_stops_the_current_gate`, `local_status_supports_partial_profiles_and_keeps_nonpass_states_distinct` | Implemented and archived; externally captured Lattice inventory and Kiln #46 executor are not claimed. |

### Authenticated import (`add-authenticated-import`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Verify bounded signed bytes and current host policy, commit deterministic imports as proposed records, and make replay/forget barriers authoritative | Engine `mneme-memory/src/authenticated/import.rs`; CLI `crates/mneme-cli/src/authimportcmd.rs` | `tampered_source_assertion_audience_scope_and_external_identity_break_signature`, `valid_signature_does_not_bypass_current_key_scope_audience_or_time_policy`, `same_foreign_revision_with_changed_assertion_or_source_is_refused`, `valid_resigning_under_a_rotated_host_key_does_not_add_support`, `stale_precommit_plan_cannot_replay_import_after_forget_barrier`; CLI `synthetic_signed_bundle_import_is_local_bounded_and_remains_proposed` | Implemented and archived; imports remain proposed and are subject to forget. |

### Bounded query modes (`add-bounded-query-modes`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Expose bounded mode-specific Prolog queries with explicit completeness, cancellation/timeout semantics, and shared API/CLI/MCP contracts | Engine `mneme-prolog/src/lib.rs`, `process.rs`; app `crates/mneme-cli/src/prologcmd.rs` | `ground_test_distinguishes_true_false_and_incomplete_unknown`, `enumerate_and_collect_report_duplicate_and_capped_bindings_truthfully`, `cancellation_and_timeout_causes_survive_output_limit_observations`, `solution_lines_outside_the_grammar_are_refused`; real-engine tests use pinned Scryer | Implemented and archived; the reasoning profile remains optional and uncertified. |

### Branching memory scenarios (`add-branching-memory-scenarios`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Run bounded isolated scenario trees with hidden-answer separation, branch-specific identities, cleanup and truthful verifier outcomes | `crates/mneme-eval/src/branching.rs`; `crates/mneme-eval/src/suites/branching.rs` | `branching_contract_fixture_runs_real_isolated_scenarios`, `branching_runner_refuses_invalid_tree_links_and_excess_bounds`, `branching_runner_refuses_empty_fixture_envelopes`; fixture `fixtures/evaluation/evaluation/branching.json` | Implemented and archived; results are synthetic scenario evidence, not production user outcomes. |

### Draft custody (`fix-draft-custody`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Bind drafts to owning sessions and exact versions; recover by explicit choice; fence stale writes and include forgotten draft leaves in cleanup | `crates/mneme-desktop/src/model/drafts.rs`; shell `crates/mneme-desktop/src/main.rs`, `views.rs`; engine coordinator lock | `independent_drafts_are_discoverable_and_recoverable_by_explicit_choice`, `draft_review_late_controller_adoption_keeps_only_the_newest_owned_text`, `stale_editor_cannot_recreate_draft_bytes_after_the_forget_barrier`, `symlinked_session_directory_is_not_followed_or_reported_complete`; native two-window evidence in `docs/ui-evaluation.md` | Implemented and archived; UI observation does not substitute for application-wide completion gates. |

### Typed MCP tools (`add-typed-mcp-tools`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Advertise strict typed read tools and lower them to the shared API command/result path; refuse unsupported fields and mutation envelopes | `crates/mneme-cli/src/agentcmd/typed.rs` | `typed_mcp_read_tools_are_advertised_and_match_all_transports`, `typed_mcp_mutations_preserve_exact_values_replay_conflict_and_forget`, `typed_mcp_invalid_versions_fields_and_tags_are_structured`, `typed_mcp_refuses_escaped_duplicate_envelopes_before_mutation`; contract and smoke in `docs/api-evaluation.md` | Implemented and archived; measured tests do not establish configured semantic-backend MCP parity. |

### Hidden-answer evaluation (`evaluate-hidden-answer-models`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Separate visible inputs from private scoring, execute bounded source-only reader arms, and retain costs and citations without exposing oracle labels | `crates/mneme-eval/src/reader.rs`, `experiment/{schema.rs,extractor.rs,adapter.rs,runner.rs}` | `private_scoring_digest_changes_without_changing_visible_input_digest`, `source_only_model_runner_executes_bounded_calls_without_question_or_label_inputs`, `reader_worker_receives_visible_json_and_returns_an_exact_source_citation`, `fabricated_and_ambiguous_quotes_are_rejected_before_scoring`; retained experiment record in `docs/benchmarks.md#host-pinned-model-experiments-2026-11-14` | Implemented and archived. Real model results are limited to the recorded host-pinned runs; no general model-quality claim. |

### Semantic retrieval (`add-semantic-retrieval`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Keep semantic retrieval opt-in, validate vector identity and dimensions, expose fallback/unavailable states, and preserve lexical default behavior | Engine `mneme-recall/src/semantic.rs`, `engine.rs`; API integration through `ApiService::with_semantic_backend` | `malformed_wrong_model_dimension_and_zero_vectors_fail_closed`, `supervised_timeout_cancellation_and_unavailability_stay_distinct`, `semantic_mode_is_opt_in_and_unavailable_fallback_is_attributed`, `semantic_mode_without_backend_refuses_when_fallback_is_disabled`; measured comparison in `docs/benchmarks.md#host-pinned-model-experiments-2026-11-14` | Implemented and archived; semantic equaled lexical on measured sets, so it remains opt-in. |

### Bounded model extraction (`connect-bounded-model-extractor`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Bound worker input/output/time/calls, reserve attempts durably, validate host-selected handles and exact source spans, and recheck current state before commit | Engine `mneme-recall/src/inference.rs`, `mneme-consolidation/src/extractor.rs`, `runner.rs`, adapter `consolidate_workspace_with_model` | `output_limit_terminates_a_worker_without_returning_partial_json`, `timeout_kills_worker_and_next_worker_remains_usable`, `source_instruction_text_is_data_and_only_host_selected_entity_handles_are_visible`, `interrupted_model_reservation_is_durable_and_not_automatically_replayed`, `forgotten_premises_suppress_in_flight_outputs`; measured 28-call result in `docs/benchmarks.md#host-pinned-model-experiments-2026-11-14` | Implemented and archived; all 28 measured calls were malformed, so deterministic consolidation remains the default. |

### Sustained workload scaling (`scale-retained-workloads`)

| Obligation | Implementation | Evidence | Status |
| --- | --- | --- | --- |
| Measure retained workloads with an executable identity and bound history during streaming rather than decoding an over-limit payload | `crates/mneme-eval/examples/sustained.rs`; engine `mneme-store/src/coordinator/mod.rs` | `history_bound_refuses_before_decoding_an_over_budget_payload`; frozen candidate decision and 66 invocations in archived `openspec/changes/archive/2026-11-14-scale-retained-workloads/design.md` | Implemented and archived; manifest-reuse was rejected after ZFS p95 +18.3% against 10%; issue #17 performance acceptance remains unmet and commit/snapshot cost still grows with retained state. |

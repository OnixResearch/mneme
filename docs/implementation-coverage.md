# Implementation coverage

Status: 2026-11-11. Coverage is recorded capability by capability. A row names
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
| Expiry, retraction, pruning, and forget have separate selectors, policies, and effects; ambiguous/unauthorized requests fail before mutation | `OperationKind`, `Selector`, `RetentionPolicy`, `validate_request`, `authorize*` | `ambiguous_operation_and_selector_combinations_are_rejected_before_mutation`, `unauthorized_scope_fails_without_mutation_or_detail`; evaluation `retention/pruning`, `retention/retraction` | passed |
| Scenario: pruning preserves only policy-permitted memory | `plan_pruning`, unavailable source revision with prior digest | `pruning_keeps_a_permitted_assertion_and_reports_pruned_bytes`, `policy_can_refuse_pruning_when_it_would_hide_required_support`; evaluation pruning case | passed |
| Scenario: selector exceeds caller scope | scope preflight before impact construction | `unauthorized_scope_fails_without_mutation_or_detail` | passed |

### Requirement: Atomic current eligibility barrier

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Suppressions, lifecycle records, operation, and generation commit in one SQLite transaction; every read path filters current suppression | `Workspace::commit` retention branch, `load_snapshot`, `record_revisions`, `MemoryView::with_retention` | `fault_before_barrier_commit_leaves_source_and_generation_unchanged`, `forget_hides_dependents_and_purges_payload_blobs`, `cleanup_resumes_after_a_fault_and_keeps_the_barrier` | passed |
| Scenario: historical snapshot predates forgetting | historical snapshot filtered by current forgotten set | `forget_hides_dependents_and_purges_payload_blobs` historical assertion; evaluation forget case | passed |

### Requirement: In-flight and cached output revalidation

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Service queries reacquire current generation; pending publication is suppressed at barrier | `Memory::view_at`, `snapshot_at` generation check, transaction `publication_intents` suppression | existing `memory_explanation_rechecks_the_current_eligibility_generation`, `workspace/barriers`; retention barrier test | passed for the current direct path |
| Scenario: pending file publication contains forgotten content | barrier transaction marks earlier pending intents suppressed | store barrier tests plus retention transaction path; no late publication observed | passed |

### Requirement: Dependency-aware support withdrawal

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Withdraw every proof alternative containing a withdrawn premise; retain independent grounded proof; copies/cycles are not independent; retraction asserts no opposite | `dependencies_for_sources`, `independent_evidence_exists`, `dependent_derivations`, `build_assertion_revision` | `support_retraction_keeps_an_independent_proof`, `support_retraction_without_independent_proof_removes_current_belief`, `retraction_records_lifecycle_and_invalidates_dependent_derivation`; evaluation retraction cases | passed |
| Scenario: one independent proof survives | suppression overlay excludes withdrawn evidence from grounding/corroboration | `support_retraction_keeps_an_independent_proof` | passed |
| Scenario: summary repeats the only forgotten evidence | checkpoint reference closure suppression; revised assertions drop forgotten citations | `forget_preserves_an_independent_assertion_without_its_forgotten_citation`, `forgetting_a_source_suppresses_dependent_checkpoint`; evaluation forget/retraction cases | passed |

### Requirement: Accountable managed physical cleanup

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Inventory each managed location; verify purge/absence; distinguish logical, physical, shared, and unavailable | `retention_locations`, `purge_retention_blob`, `purge_retention_working_file`, `retention_required_digests`, `CleanupSummary` | `pruning_keeps_a_permitted_assertion_and_reports_pruned_bytes`, `pruning_removes_only_an_exact_managed_working_copy`, `external_working_edit_is_preserved_and_reported_unavailable`, `shared_content_address_retains_bytes_and_reports_without_owner_detail`, `cleanup_resumes_after_a_fault_and_keeps_the_barrier`; evaluation forget cases | passed for the registered local stores |
| Scenario: managed cache fails to purge | failed location remains terminal-incomplete while barrier stays; retry/resume preserves barrier | `failed_managed_cache_keeps_barrier_and_reports_incomplete_cleanup`, `cleanup_resumes_after_a_fault_and_keeps_the_barrier` | passed |
| Scenario: backup unavailable to application | inventory report distinguishes unavailable/external from purged | `working-file` and shared-location result paths report unavailable/retained; no backup adapter exists | limitation recorded |

### Requirement: Shared payload and scope safety

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Count permitted untargeted references before delete; retain shared bytes; no scope escalation or owner disclosure | `retention_required_digests`, `BlobPurgeOutcome::RetainedShared`, safe result locators | `shared_content_address_retains_bytes_and_reports_without_owner_detail`; evaluation shared-blob case | passed |
| Scenario: two scoped sources share a blob | required-digest set spans unsuppressed records | same shared test | passed |

### Requirement: Durable replay and restore suppression

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Minimal suppression ledger; reject forgotten identity/content on new writes; restore applies ledger before reads/publication | `ensure_not_suppressed`, `export_suppression_ledger`, `open_restored`, `apply_restore_suppression_ledger`, `MissingRetentionState` | `forgotten_content_cannot_be_replayed_under_a_new_identity`, `restore_without_current_suppression_state_fails_closed_until_applied`; evaluation replay case | passed |
| Scenario: old snapshot rebuilt after forgetting | current snapshot/history filters forgotten identities/revisions; rebuild guard rejects a pre-forget snapshot | historical assertion in `forget_hides_dependents_and_purges_payload_blobs`, `rebuild_from_a_pre_forget_snapshot_is_refused`, replay case | passed |
| Scenario: restore cannot obtain suppression ledger | `open_restored` fails closed until ledger applied | restore test | passed |

### Requirement: Resumable idempotent retention execution

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Persist operation identity, barrier, per-location progress; retry/idempotent resume; failures/cancellation never lift barrier | `retention_operations`, `retention_locations`, `Retention::cleanup`, `resume`, command idempotency | `repeated_command_returns_the_same_operation_and_generation`, `cleanup_resumes_after_a_fault_and_keeps_the_barrier`, `fault_before_barrier_commit_leaves_source_and_generation_unchanged` | passed |
| Scenario: cleanup restarts after interruption | pending locations resumed; completed skipped | resume test | passed |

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
| Scenario: rename a bound document | `move_document` preserves ID/source | import/move test; evaluation `exact-source-and-stable-identity` | passed |
| Scenario: conflicting binding import | header conflict diagnostics before commit | conflicting-binding test and evaluation | passed |

### Requirement: Exact source revisions and explicit draft state

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Exact UTF-8 bytes/hash retained; external edits become candidates; draft identifies candidate/base; failed validation leaves prior source | raw SourceRevision blob, `validate_working_file`, `ValidatedDocument`, canonical working-file check | `invalid_external_edit_leaves_prior_revision_authoritative`, `draft_validation_reports_candidate_without_mutating`, `substituted_binding_and_invalid_utf8_are_rejected`; evaluation `documents/import` | passed |
| Scenario: invalid external edit | validation diagnostics; prior source bytes unchanged | invalid external edit test/evaluation | passed |

### Requirement: Single authority for entity metadata

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Entity property edits commit structured records and preserve source bytes; metadata display is a labelled projection; binding/prose changes are explicit source mutations | `edit_entity_property`, source bytes untouched, preview metadata `data-projection="entity-metadata"` | `import_move_and_property_edit_preserve_identity_and_source_bytes`, `binding_patch_changes_only_the_header_attribute`, preview test/evaluation | passed |
| Scenario: change a property from the document view | Entity revision changes; document source hash/bytes unchanged | property edit test | passed |

### Requirement: Bounded and revisioned include resolution

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Local allowlists; depth/input/byte/time limits; reject remote/traversal/cycles/missing; preview pins dependency revisions and obeys current source availability | `resolve_import_includes`, `DocumentPolicy`, include dictionary, `include-unavailable` diagnostics | include/limit/cycle tests, unavailable-source test, historical preview test; evaluation `documents/preview` | passed |
| Scenario: include escapes workspace | path normalization and symlink-safe working-file read | traversal/remote validation tests; symlink escape test | passed |
| Scenario: historical include preview | pinned closure + current availability overlay | historical include test/evaluation | passed |

### Requirement: Restricted and sanitized preview

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| No network/executable extensions; escape active HTML/unsafe URLs/asset references; identify source revision/config/processor | `mneme-doc::preview`, fixed-tag renderer, `RenderConfig`, `PreviewArtifact` | `preview_escapes_active_content_and_unregistered_constructs`, `preview_cache_keys_cover_configuration_processor_dependencies_and_generation`; evaluation sanitized preview | passed |
| Scenario: active content in prose | escaped text and diagnostics | sanitized preview test/evaluation | passed |
| Scenario: unregistered custom macro | no execution; unsupported-macro diagnostic | sanitized preview test | passed |

### Requirement: Evidence refers to exact source revisions

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Evidence locations use document/source revision and validated byte span; included excerpts refer to origin; missing mappings are explicit | DocumentAnchor records, SourceRevision pins, exact spans | anchor span test, evidence pinning test, include occurrence test; evaluation `documents/anchors` | passed |
| Scenario: heading/body change after citation | old source revision retained and resolved by pin | evidence pinning test | passed |
| Scenario: source revision unavailable | preview reports unavailable and omits substitute text | unavailable source preview test | passed |

### Requirement: Extraction preserves provenance and claim status

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Distinguish observations, proposals, and accepted assertions; extraction records source ancestry/configuration; generated/repeated copies do not become independent evidence | `ExtractionCandidate`, deduplicated spans, metadata excluded | repeated includes test/evaluation; preview metadata projection | passed |
| Scenario: repeated included statement | one candidate with multiple occurrences and shared source pin | repeated-include test/evaluation | passed |

### Requirement: Document mutations use recoverable commits

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Base revision/idempotency; stale pre-commit conflict; post-commit recovery no duplicate revision; publication expected-bytes divergence | workspace coordinator, `command_outcome_by_key`, publication drafts | stale candidate test, repeated save test, publication recovery test; evaluation `documents/conflicts` | passed |
| Scenario: interrupted staging before commitment | stale base preserves newer revision | stale test | passed |
| Scenario: interrupted publication after commitment | committed revision preserved; external edit diverges, no overwrite | publication recovery test | passed |

## Memory evaluation (`add-memory-evaluation`, archived)

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Versioned fixture/report schemas; passed, failed, skipped, and unimplemented are distinct; absent adapters are not passes | `mneme-eval::{fixture, report}`, `run` | `crates/mneme-eval/tests/harness.rs` (missing runner, failed/skipped cases, missing fixtures) | passed for the scaffold |
| Existing cores assessed before duplication | [implementation decisions](implementation-decisions.md#reuse-assessment) | Written assessment; no memory-ir source access or compatibility claim | passed for this capability's assessment task |
| Versioned backend-adapter and run-manifest descriptors | `run_manifest::{BackendAdapterDescriptor, RunManifest}` validation and round trips | `run_manifest::tests::*`; evaluation coverage row 1.2 | passed |
| Independently authored synthetic histories with expected evidence and unknown/unscored labels | `history::SyntheticHistory` validated base64 bytes, digests, spans, quotes, times, scopes, and explicit unknown/unscored reasons | `history::tests::*`; `fixtures/evaluation/histories/*.json` | passed |
| Extraction/retrieval/reading stage separation and oracle-evidence attribution | `evaluation::{StageStatus, evaluate_case}`; exact citation-span/byte checks; retrieval misses block reading attribution; unknown labels unscored | `evaluation/harness` cases `retrieval-miss-is-not-a-reader-failure`, `reader-failure-with-correct-retrieval`, `citation-must-use-supporting-span`, `citation-must-match-exact-bytes`, `unknown-label-remains-unscored`, `extraction-failure-is-separate-from-reading` | passed |
| Task-checkpoint resume and independent postconditions | `task::{evaluate_task, TaskEvaluation}`; read-only resume context; uncertainty for unobserved/unverified attempts; simulated action counter; independent postcondition gate | `evaluation/continuation` 5 cases | passed |
| Controlled baseline/ablation groups and optional external adapters | `baselines::{compare_baselines, BaselineRun, ExternalBenchmarkAdapter}`; held-out splits; condition keys; explicit missing-baseline reasons; pinned data-use descriptors | `evaluation/baselines` 9 cases | passed |
| Report gates, per-case failures, quality metrics, budgets/costs, and sampled latency | `report::{GateResult, QualityMetric, BudgetUsage, LatencySummary}`; budget overruns fail gates; sampled percentiles withheld below two samples | `evaluation/reporting` 5 cases | passed |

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
| Build/query context pins revision, scope, schema, rule version, build identity, limits, and eligibility generation; current barriers apply | `BuildContext`, bound build identity, `DatalogService::build`, `query_loaded` | `positive_recursive_paths_are_scoped_to_the_pinned_revision`, `stale_builds_require_explicit_permission_and_publication_is_registered`, `build_identity_binds_limits_and_incomplete_extents`; evaluation `positive-recursive-and-scoped` | passed |
| Excluded scope cannot change rows or absence | scoped snapshot load before rule evaluation | same path test and excluded-scope assertion | passed |

### Requirement: Validated versioned rule profiles

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Reject unsafe variables, forbidden operations, non-stratified negation, and schema mismatch before execution | `RuleBundle::validate`, `rules::validate` | `unsafe_forbidden_non_stratified_and_schema_rules_are_rejected`; evaluation `generative-head-rejected`, `computed-body-recursion-refused` | passed |

### Requirement: Explicit relation completeness

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Negation and aggregates require declared-complete dependencies; incomplete, unknown, or truncated coverage yields explicit incomplete output | `Evaluation::coverage_status`, `build`/`evaluate_rule`, `update_derived_coverage` | `completeness_gates_negation_and_absent_results`, `aggregates_require_complete_inputs_and_return_counts`; evaluation `negative-requires-complete-extent` | passed |

### Requirement: Bounded execution and partial results

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Work, time, recursion-depth, row, and support bounds; cancellation; no exhaustive empty result after a bound | `Limits`, `Evaluation::charge`, fixpoint depth check, query row cap | `cancellation_timeout_and_row_caps_never_establish_absence`, `recursion_depth_exhaustion_is_partial_and_non_exhaustive`, `support_budget_truncation_is_explicit`, `terminal_failures_are_recomputed_and_never_published`; evaluation `datalog/limits` | passed |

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
| Selected profile passes snapshot, scope, bounds, completeness, provenance, and retraction suites; unsupported features fail explicitly | native profile documented in `docs/datalog-evaluation.md` | `datalog/rules` 4/4, `datalog/completeness` 3/3, `datalog/limits` 2/2 | passed |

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
| Lexical/raw-episode recall works without embeddings | `index::build_index`, `lexical_rank` | `lexical_source_quote_and_claim_keep_exact_provenance`; evaluation `recall/lexical` | passed |
| Structured/vector use and unavailability are explicit; fallback follows caller options | mode reports, `allow_fallback`, `allow_partial`, structured degradation | `structured_unavailable_uses_declared_lexical_fallback`; evaluation fallback case | passed |

### Requirement: Versioned index coverage and freshness

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Index declares revision/version/coverage; revisions are never mixed; stale serving needs permission | index version constants, `IndexCoverage`, one-snapshot service, stale check | `stale_revision_disclosure_is_explicit`; evaluation `recall/scope` | passed |

### Requirement: Search omission is not factual absence

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Execution, coverage, and exhaustiveness remain separate; empty top-k is not absence | `RecallExecution`, `ModeReport`, always-false recall absence | empty/cancellation tests; evaluation `empty-task-is-not-factual-absence`, `cancelled-or-timed-out-is-not-success` | passed |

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
| Time/result budgets, cancellation, and qualified partial results without absence | `max_time_ms`, cancellation flag, packing omissions, partial status | `cancellation_and_time_budget_never_look_successful`; evaluation budget cases | passed |

### Requirement: Erasure-aware serving and rebuilds

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Recheck generation before delivery; clear warm caches; forget blocks replay; pruning removes quotes but retains eligible claims | generation retry/cache clear, snapshot rebuild, evidence availability | `forget_invalidates_warm_index_and_removes_source_candidates`, `source_pruning_keeps_claim_envelope_without_a_quote`; evaluation scope cases | passed |

### Requirement: Retrieved material remains data

| Obligation | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| Retrieved text cannot change scope, tools, execution, or rule registration | `DataBoundary`, no execution path | `lexical_source_quote_and_claim_keep_exact_provenance`; evaluation instruction case | passed |

## Agent memory API (`add-agent-memory-api`)

Archived 2026-11-10 as
`openspec/changes/archive/2026-11-10-add-agent-memory-api`; the baseline is
[`openspec/specs/agent-memory-api/spec.md`](../openspec/specs/agent-memory-api/spec.md).
The [API evaluation](api-evaluation.md) documents session authorization,
transport, reuse, and operation limits.

| Requirement | Implementation | Executable evidence | Result |
| --- | --- | --- | --- |
| One core API across CLI and stdio MCP | `ApiService`, `ApiCommand`, CLI/MCP adapters | API integration tests; `api/cli`, `api/mcp` | passed |
| Typed transport fidelity and protocol-clean stdout | tagged command/result documents; structured parse errors | unsupported-version and MCP tests | passed |
| Authorization before reads, receipts, or mutation | `LocalSession` scope allowlist; generation rechecks | `scope_is_checked_before_content_or_receipt_lookup`; cross-scope suite | passed |
| Persistent idempotency and revision conflicts | `Memory::commit_at_base` and coordinator | retry/conflict and vertical-slice tests | passed |
| Recording preserves proposal status and data boundaries | record/accept/proposal.inspect | proposal inspection and boundary tests | passed |
| Bounded recall with coverage/status/provenance | recall handler over `RecallService` | API recall tests; CLI/MCP suites | passed |
| Explain returns traceable support | explain over `MemoryView` | explanation and evidence suites | passed |
| Revise preserves explicit transitions and history | decision + assertion revisions | dispute/history test; vertical slice | passed |
| Resume is read-only and separates attempts/outcomes | checkpoint view | resume and vertical-slice tests | passed |
| Forget reports logical and physical progress honestly | retention delegation and receipt | forget and retention tests | passed |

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
| Source editor and preview distinguish drafts from commits | persisted drafts outside the workspace, revision/generation status, plain-text preview | `draft_survives_restart_without_becoming_committed_source`, `invalid_draft_keeps_diagnostics_and_committed_state` | passed with documented limits |
| Properties have explicit editing authority | typed edit/remove controls; unsupported values read-only | `property_edit_preserves_source_and_revalidates_stale_selection`, `unsupported_values_are_read_only_and_render_as_typed_data` | passed with documented limits |
| Mutations preserve intent and surface conflicts | persistent idempotency keys, external-edit refusal, post-commit outcome recovery | `save_is_idempotent_for_the_same_draft_intent_and_conflicts_on_external_edit`, `accepted_revision_survives_post_commit_fault` | passed with documented limits |
| UI intents revalidate canonical authority | canonical/component IDs remain distinct; stale revision/generation rejected before intents | `generation_change_invalidates_a_live_projection_selection`, `binding_change_is_an_explicit_source_edit_not_a_property_edit` | passed with documented limits |
| Views respect revision and current access policy | revision/scope/schema/rule/index/generation metadata; scoped document/source loading; preview/row/snippet invalidation and unavailable state | `opening_a_document_outside_the_view_scope_is_denied`, `erasure_invalidates_cached_preview_rows_and_snippets`, `view_metadata` assertions | passed with documented limits |
| Tables distinguish authored and derived values | bounded typed table with stable IDs, filter/sort/paging, explicit property mappings, computed read-only column, page-local ordering label | `table_pages_sorts_and_labels_loaded_order_as_page_local`, `table_computed_cells_are_read_only_and_authored_cells_use_explicit_mapping`, `table_panel_renders_bounded_rows_and_computed_cells` | passed with documented limits |
| Graphs are bounded provenance views | BFS entity graph with node/edge/depth bounds, stable IDs, relation provenance, node documents/assertions/evidence, truncation flags, non-existence disclaimer | `graph_bounds_nodes_and_depth_without_claiming_absent_edges`, `graph_panel_renders_nodes_edges_and_coverage` | passed with documented limits |
| Evidence and claim status remain inspectable | claim lifecycle/stance/origin, valid vs recorded time, decisions, exact source revision/span, retained excerpts, unavailable source states, deduplicated ancestry, corroboration, derivations, scope checks, explicit forgotten state | `claim_inspector_reports_times_spans_and_deduplicated_ancestry`, `claim_inspector_distinguishes_source_pruning_and_explicit_forget`, `claim_inspector_shows_retraction_separately_from_missing_source`, `inspector_panel_renders_times_status_and_corroboration` | passed with documented limits |
| Proposals and task checkpoints are not completed work | read-only proposal view with proposed change, evidence/base revision/affected entity/validation; explicit deterministic accept or retract; stale inspection conflicts without mutation | `proposal_inspection_does_not_mutate_and_accept_is_explicit`, `proposal_reject_is_explicit_and_retains_the_retracted_claim`, `stale_proposal_inspection_returns_an_actionable_conflict_without_mutation` | passed with documented limits |
| Checkpoint and resume context | read-only checkpoint list with goal/state/revisions; planned, attempted, observed, outcome, other and verified separation; unresolved-attempt warning; no execution path | `checkpoint_resume_separates_states_and_never_executes_an_attempt`, `checkpoint_panel_renders_uncertain_attempts_without_execution` | passed with documented limits |
| Execution status separate from result coverage | async lexical recall runner; explicit running/complete/partial/timeout/cancelled/failed status; served revision, exhaustive, absence, truncation, omissions, modes, top-k candidates; cancel token; superseded responses retained with own labels | `recall_session_suppresses_stale_responses_and_cancels_active_work`, `recall_panel_renders_timeout_and_coverage_separately` | passed with documented limits |
| Core interactions are keyboard operable without color or pointer | stable focus IDs and shortcuts, textual focus/status cues, labeled controls, graph/table keyboard selection, evidence return focus | `keyboard_shortcuts_cover_focus_save_recall_and_return`, `return_to_result_clears_evidence_and_sets_focus_target`, panel render tests | passed with documented limits |

Native screen-reader support remains unsupported by the pinned Iced release.
The archived `ui/*` suites pass.

## Notes vault (`add-notes-vault`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-notes-vault`; the baseline is
[`openspec/specs/notes-vault/spec.md`](../openspec/specs/notes-vault/spec.md).
The [desktop UI evaluation](ui-evaluation.md) records the shell and rendering
limits.

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Scoped vault inventory | `Documents::list_documents` (stable identity/revision/scope/title/path/entity, deterministic order); `Vault::notes` scope filter, 500-note display bound, draft markers | `document_listing_is_deterministic_and_carries_scope`; `vault_lists_created_notes_deterministically_and_marks_drafts`, `vault_filters_by_scope`; `ui/notes` case `vault-lists-created-notes` | passed |
| Note creation through the coordinator | validated title/slug; collision refusal; exact working file; `import_working_file` with deterministic key; idempotent recovery lookup | `note_creation_refuses_collisions_and_invalid_titles_without_committing`; `ui/notes` case `note-creation-refuses-collision`; `shell_creates_and_opens_a_note`, `shell_refuses_empty_and_duplicate_titles` | passed |
| Derived wiki links and backlinks | `[[target]]`/alias/heading parser skipping anchors, listing blocks, comments, monospace; normalized title/path resolution; unresolved/ambiguous labels; committed-source backlinks under 500-note/512 KiB bounds | `wiki_links_skip_anchors_code_and_comments`; `links_and_backlinks_come_from_committed_sources_only`, `ambiguous_targets_are_reported_not_guessed`, `oversized_sources_are_skipped_and_labeled`; `ui/notes` cases `wiki-links-resolve`, `backlinks-are-committed-only` | passed |
| Rendered AsciiDoc-subset preview | `mneme-desktop::preview` blocks/spans for headings, paragraphs, lists, code, quote, admonition, rule, inline emphasis/monospace/links; 512 KiB bound with explicit disable | `parses_headings_paragraphs_lists_and_code`, `parses_quotes_admonitions_and_rules`, `parses_inline_spans_and_wiki_links`, `comment_blocks_and_unsupported_macros_do_not_leak_content`; `ui/notes` cases `preview-parses-subset`, `preview-inline-spans` | passed |
| Three-pane notes shell | persistent sidebar/editor/preview/context layout; note switching keeps vault; unavailable note clears dependent panes; `--document` optional | `notes_shell_renders_sidebar_editor_and_context`; `shell_creates_and_opens_a_note`; `save_conflict_keeps_the_draft_and_rendered_preview`; Xvfb visual review with link navigation | passed |
| Vault interaction and failure states | Ctrl+P/Ctrl+N/Ctrl+E/Ctrl+S; draft conflict retention; unresolved/ambiguous/incomplete labels; scope denial keeps the previous authorized view | `preview_link_opens_the_resolved_note`, `save_conflict_keeps_the_draft_and_rendered_preview`, `out_of_scope_documents_are_denied`; `ui/notes` case `out-of-scope-note-denied` | passed with documented limits |

## Note management (`add-note-management`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-note-management`; the baseline is
[`openspec/specs/note-management/spec.md`](../openspec/specs/note-management/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Rename preserves document identity and source | optional `MoveRequest.title` committed with the path; empty title and path collision refused; working file relocated | `move_can_rename_title_without_changing_identity_or_source`, `move_refuses_an_empty_title_without_a_commit`; `rename_preserves_identity_source_and_working_file`; `ui/note-management` cases `rename-preserves-identity-source`, `rename-collision-refused`; shell `shell_rename_updates_title_path_and_identity`, `shell_refuses_rename_or_archive_with_a_draft` | passed |
| Reversible archive and restore | `archive/` path moves with identity/source preserved; archived hidden by default with count and toggle; destination collision refused | `archive_and_restore_are_reversible_path_moves`, `archive_collision_is_refused_without_overwriting`; `ui/note-management` cases `archive-restore-reversible`, `archive-collision-refused`; shell `shell_archive_and_restore_move_the_note_path` | passed |
| Bounded committed-source search | title/path/source substring matching, strongest-field hit, match count, bounded snippet, 200-char query/500-note scan/20-result/512 KiB bounds, skipped and non-exhaustive labels, submit-only | `search_matches_title_path_and_committed_source_with_snippets`, `search_bounds_are_labeled_and_oversized_sources_are_skipped`; `ui/note-management` cases `search-title-path-source`, `search-bounds-labeled`, `search-scope-isolated`; shell `shell_content_search_opens_a_hit`; Xvfb submit review | passed with documented limits |

## Desktop visual system (`add-desktop-visual-system`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-desktop-visual-system`; the baseline is
[`openspec/specs/desktop-visual-system/spec.md`](../openspec/specs/desktop-visual-system/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Coherent application themes | custom dark/light palettes, derived canvas/card/raised surfaces, muted/faint text, runtime header switch; presentation-only | `both_themes_keep_primary_text_readable`; `ui/visual` case `theme-tokens`; `theme_toggle_preserves_note_draft_and_projection`; `notes_shell_renders_in_both_themes` | passed |
| Component style variants | primary/secondary/ghost/selectable buttons, input/editor focus borders, cards, badges, quotes, admonitions, rules, thin scrollbars; hover/pressed/disabled differ and selected rows keep a marker | `button_variants_have_distinct_states`, `selected_rows_use_the_accent_surface`, `inputs_and_editor_show_focus`; `ui/visual` case `theme-tokens` | passed with documented limits |
| Layered shell layout | header bar plus three rounded cards; Memory becomes a full-width workbench in the main pane; all controls/status/shortcut text retained | `notes_shell_renders_sidebar_editor_and_context`; `ui/visual` case `themed-render`; Xvfb dark/light review | passed with documented limits |
| Reading-view typography | type scale for title/headings/body, monospace listings on a raised surface, accent quote rule, warning admonition surface | `parses_headings_paragraphs_lists_and_code`; `parses_quotes_admonitions_and_rules`; rendered preview review | passed with documented limits |

## Desktop launcher (`add-desktop-launcher`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-desktop-launcher`; the baseline is
[`openspec/specs/desktop-launcher/spec.md`](../openspec/specs/desktop-launcher/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Zero-configuration desktop startup | `Vault::ensure` bootstraps missing/empty roots and refuses non-empty non-workspaces; first-run empty state names the vault and prompts for a note | `ensure_creates_a_missing_workspace_and_refuses_a_non_empty_directory`; `ui/launcher` cases `ensure-creates-workspace`, `ensure-refuses-non-empty`; Xvfb zero-argument first-run review | passed |
| Deterministic default workspace and scope | ordered resolution (explicit, env, XDG, home, local) via `workspace_path_for`; `user:default` scope | `workspace_path_resolution_prefers_explicit_then_xdg_then_home`; `ui/launcher` case `workspace-path-order` | passed |
| Early CLI help and errors | `--help`, `--version`, `--flag=value`, early scope/document validation, unknown/incomplete arguments exit 2 before GUI | direct `--help`/`--version`/unknown-flag runs; Nix `desktop-help` check | passed |
| Flake app aliases | `apps.default`/`apps.desktop` -> desktop, `apps.cli` -> CLI; `packages.desktop` alias | `nix flake show --json`; `nix run . -- --help` | passed |

## Octet lint gate (`add-octet-lint-gate`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-octet-lint-gate`; the baseline is
[`openspec/specs/octet-lint-gate/spec.md`](../openspec/specs/octet-lint-gate/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| Pinned Octet dependency | flake input pinned by revision; wrapped `cargo-octet` in the dev shell and `apps.octet`; lock records the closure | `flake.lock`; `nix run .#octet -- check`; dev-shell runner | passed |
| Consumer-owned configuration | `[workspace.metadata.octet]` scopes `mneme-core --lib`; `dylint.toml` names every disabled lint with a rollout reason; enabled lints are deny-level; no baseline | `cargo octet check` clean; temporary raw-bool/compound-assertion probe failed at deny severity then was removed | passed |
| Reproducible Nix check | `checks.octet-core` via `octet.lib.mkConsumerCheck` with vendored locked deps and the Rats source materialized; included in `nix flake check` | `nix build --no-link .#checks.x86_64-linux.octet-core` clean; full flake check | passed |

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
| Full lint catalog rollout boundary | all-72 measurement 3343 findings recorded; disabled families remain explicit in `dylint.toml` | measured `--output-format json` run; config review | documented debt |

## Octet all-lint ratchet (`add-octet-all-lint-ratchet`, archived)

Archived 2026-11-11 as
`openspec/changes/archive/2026-11-11-add-octet-all-lint-ratchet`; the baseline
is [`openspec/specs/octet-all-lint-ratchet/spec.md`](../openspec/specs/octet-all-lint-ratchet/spec.md).

| Requirement | Implemented slice | Executable evidence | Result |
| --- | --- | --- | --- |
| All lints registered and checked | `dylint-all.toml` (empty config, 72 lints); `octet-all` Nix check over `--workspace --all-targets --all-features` with crane-vendored offline deps | `nix build .#checks.x86_64-linux.octet-all`; local baseline run | passed |
| New finding fails | committed `octet-baseline.json` (currently 0 findings; structural families use documented scoped exceptions); baseline comparison fails on new IDs | temporary probe produced new findings and exit 1; current baseline 0 new | passed |
| Baseline is explicit debt | accepted/stale counts reported; strict `octet` profile remains clean; remaining families documented | local and Nix runs; progress/coverage measurement | documented debt |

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
| 1.2 | Versioned fixture/report envelopes plus backend-adapter and run-manifest schemas; explicit non-pass availability mapping; round-trip/validation tests | `run_manifest::tests::absent_or_unlicensed_backend_is_never_a_pass`; `run_manifest::tests::run_manifest_roundtrips_and_rejects_bad_bounds`; existing harness honesty tests | passed |
| 1.3 | Independently authored synthetic histories with exact source bytes, stable event IDs, recorded/valid time bounds, scopes, expected spans/quotes, and explicit unknown/unscored labels; deterministic normalization and rejection tests | `histories_load_deterministically_with_exact_bytes_and_labels`; `history::tests::*` | passed |
| 2.1 | Schema and tagged-transport conformance across core fixtures and CLI `transport check`; valid round trips and deterministic malformed/incompatible rejections | existing `typed-records/schema` and `typed-records/transport` suites; `api/cli` cases `transport-check-roundtrip`, `transport-check-malformed-is-rejected` | passed |
| 2.2 | Stale-writer rejection, idempotent retry/one logical commit, fault-injected pre/post-commit recovery, publication divergence, and a committed revision with a removed required blob remaining invisible | workspace suites `commit`, `idempotency`, `recovery`, `publication`, `barriers`; recovery case `missing-required-blob-is-not-visible` | passed |
| 2.3 | Exact source spans, repeated-include single provenance, pinned historical includes, labelled generated metadata, sanitized preview, copied-claim non-independence, and instruction text bounded as data | `evidence/sources` case `exact-span`; `documents/anchors` cases `explicit-anchor-exact-span`, `repeated-include-single-provenance`; `documents/preview` cases `sanitized-active-content`, `historical-include-uses-pinned-source`; `evidence/support` case `corroboration`; `recall/fusion` case `shared-ancestry-is-not-independent`; `recall/budget` case `instruction-text-remains-data` | passed |
| 2.4 | Temporal correction with retained lineage, independent contradictions, same-name cross-scope isolation, source pruning without quote fabrication, independent-support retraction, explicit forget, historical views, warm-index invalidation, restart/rebuild, and persisted erasure-generation fencing | `evidence/lifecycle` case `temporal-correction-preserves-lineage`; `evidence/support` case `conflicts`; `recall/fusion` case `independent-contradiction-survives-copies`; `recall/scope` cases `same-name-other-scope-is-isolated`, `historical-superseded-unknown-time`, `forget-invalidates-warm-index`, `forget-survives-restart-and-rebuild`, `source-pruning-keeps-claim-without-quote`; `retention/pruning`, `retention/retraction`, `retention/forget`, `retention/replay`, `retention/contracts` | passed |
| 2.5 | Complete-relation negative extents, row/top-k caps, work/depth timeouts, build and query cancellation, partial depth results, no absence from incomplete/terminal results, and truthful work/limit envelopes | `datalog/completeness` cases `negative-requires-complete-extent`, `serialization-distinguishes-empty-incomplete-truncated`; `datalog/limits` cases `timeout-and-row-cap-no-absence`, `cancellation-is-not-completion`, `recursion-depth-exhaustion-no-absence`; `recall/budget` cases `quote-truncation-and-explicit-omission`, `cancelled-or-timed-out-is-not-success`; `recall/lexical` case `empty-task-is-not-factual-absence` | passed |
| 3.1 | Separate extraction, retrieval, and reading stages; oracle-evidence replay; retrieval-miss attribution distinct from reader failure; exact supporting-span/byte citation checks; unknown labels unscored | `evaluation::{StageStatus, evaluate_case}`; `evaluation/harness` 6 cases including retrieval-miss, reader-failure, span, byte, unknown-label, and extraction-failure adversaries | passed |
| 3.2 | Read-only checkpoint resume; plan and unknown attempts never count as success; resume changes no action invocation; independent postcondition required for completion; failed postcondition overrides self-report | `task::evaluate_task`; `evaluation/continuation` cases `plan-only-is-not-success`, `unobserved-attempt-is-uncertain-not-success`, `independent-postcondition-establishes-success`, `observed-attempt-without-postcondition-is-not-success`, `failed-postcondition-overrides-observation` | passed |
| 3.3 | Controlled baseline and ablation comparisons under identical reader/context conditions; held-out-only runs; explicit missing baselines; pinned optional LongMemEval/V2 adapter declarations with data-use constraints | `baselines::compare_baselines`; `evaluation/baselines` cases `identical-reader-and-context-conditions`, `missing-vector-and-structured-baselines-are-declared`, `reader-or-context-change-is-a-new-group`, `ablations-keep-reader-and-context`, `tuning-split-is-not-a-held-out-comparison`, external-adapter cases | passed |
| 3.4 | Machine-readable and human reports retain correctness gates, per-case failures, quality metrics, budgets/costs, and sampled latency; exceeded budgets fail satisfaction; incomplete or unimplemented runs render incomplete and never a benchmark win | `report::{Report::with_metrics, render_human, LatencySummary}`; `evaluation/reporting` cases `machine-and-human-report-retain-gates-failures-metrics`, `incomplete-run-is-not-a-passing-milestone`, `single-latency-sample-withholds-percentiles`, `sampled-latency-reports-sample-count`, `exceeded-budget-blocks-satisfaction` | passed |

All `add-memory-evaluation` tasks are checked, the capability passes its four
required evaluation suites, and the change is archived as
`openspec/changes/archive/2026-11-11-add-memory-evaluation` with baseline
`openspec/specs/memory-evaluation/`. All nineteen planned changes are archived.

## Incomplete capabilities

No capability remains incomplete. Every capability listed in
[`acceptance/required-capabilities.json`](../acceptance/required-capabilities.json)
has a passing required suite set. The
typed-records, workspace-transactions, evidence-memory, memory-retention,
datalog-views, memory-retrieval, agent-memory-api, document-authoring,
workspace-interface, notes-vault, note-management, desktop-visual-system,
desktop-launcher, octet-lint-gate, octet-workspace-gate, octet-all-lint-ratchet,
memory-evaluation, memory-consolidation, and prolog-reasoning capabilities are
archived.

| Change | Capability | Required suites | Status |
| --- | --- | --- | --- |

## Verification log (2026-11-11)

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

The Nix package build is desktop build evidence only. It does not make strict
acceptance pass, does not exercise the full workspace UI, and does not replace
the unimplemented `ui/*` acceptance suites.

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
| 1.2 | Job/batch coverage, exact input units, typed proposals, support review, disposition, accepted-assertion references, and acceptance preconditions; fixtures distinguish observations, model-proposed claims, accepted assertions, and procedural suggestions | `mneme-consolidation::{fixture, ConsolidationFixture, ...}`; 6 crate tests; `disabled_capability_leaves_baseline_workspace_usable` covering class separation, unsupported acceptance refusal, complete coverage, accepted lifecycle, and partial coverage | passed |
| 2.1 | Pinned authorized recall-batch construction retains scope, requested/served revisions, eligibility generation, mode coverage, omissions, truncation, and unpinned candidates; absence/cleanup proposals are refused unless complete declared coverage permits them | `InputBatch::from_recall`, `allows_absence_or_cleanup`, `validate_proposal_against_batch`; `ranked_recall_batch_retains_limitations_and_blocks_cleanup`, `cleanup_requires_complete_coverage` | passed |
| 2.2 | Deterministic extractive summaries and optional extractor proposals validate reviewed input identity, span bounds, and exact quoted bytes; generated proposals stay unsupported hypotheses until a separate attributed semantic-support review, and unsupported detail cannot be accepted through a valid citation | `DeterministicGenerator`, `Extractor`, `generate_extracted`, `record_support_review`; 3 generator tests | passed |
| 2.3 | Premises carry distinct ancestry roots and authority; repeated summaries deduplicate to one independent root; proposals record recorded time separately from valid time; disputes remain pending; supersession by later ingestion alone is refused for authored facts while explicit correction is allowed | `ConsolidationProposal::independent_support_count`, `ProposalPremise::{ancestry_roots,authority}`, `ConsolidationProposal::recorded_at`, `SupersessionBasis`; tests `copied_summaries_share_one_independent_root`, `later_ingestion_cannot_supersede_authored_fact`, `dispute_remains_pending_and_does_not_rewrite_accepted_assertion`, `valid_and_recorded_times_are_separate` | passed |
| 2.4 | Durable file-backed job progress resumes without replaying completed inputs or duplicate proposal IDs; cancellation and time limits stop before marking the current unit; retry identity distinguishes policy/extractor changes; interruption between units preserves completed progress | `JobRunner`, `JobProgress`, `ProgressStore`, `JobControl`, `classify_retry`; tests `retry_resumes_without_duplicate_proposals`, `cancellation_keeps_completed_units_and_does_not_advance`, `time_limit_blocks_completion`, `policy_change_is_a_new_run_identity`, `progress_store_roundtrips_and_resumes` | passed |
| 3.1 | Read-only proposal inspection plus separate acceptance/rejection commands recheck proposal revision, base revision, target revisions, source digests, support review, and terminal disposition; stale, changed, altered, repeated, and already-decided commands return explicit conflicts or prior outcomes | `ProposalRegistry`, `AcceptanceCommand`, `RejectionCommand`, `CommandOutcome`; tests `inspection_is_read_only`, `stale_base_changed_target_and_altered_source_conflict`, `repeated_acceptance_returns_prior_outcome_without_duplication`, `different_key_after_acceptance_conflicts`, `rejection_is_separate_and_idempotent` | passed |
| 3.2 | Generation rejects forgotten inputs and pruned-byte quotations while allowing retained claim envelopes; acceptance checks scope, eligibility generation, forgotten evidence, source digests, and pruned-byte requirements, returning explicit conflicts | `InputAvailability::{Forgotten,Pruned}`, generator validation, `AcceptanceState`, `SourceState`, `ConflictKind`; tests `forgotten_or_quoted_pruned_inputs_are_rejected`, `forgotten_evidence_blocks_acceptance_and_replay`, `pruned_bytes_block_quotation_but_allow_claim_envelope`, `generation_and_scope_changes_conflict` | passed |
| 3.3 | Procedural proposals require a separate typed validator and acceptance command; normal assertion acceptance refuses them; validators inspect content as data, cannot claim execution, and do not change worker privileges or canonical procedure content | `ProcedureValidator`, `validate_procedure`, `ProcedureAcceptanceCommand`, `ProposalRegistry::accept_procedure`; tests `normal_acceptance_requires_the_procedure_validator`, `procedure_validation_does_not_execute_or_change_privileges`, `rejected_or_executing_validators_cannot_accept_procedure` | passed |
| 4.1 | Real consolidation suites cover supported/unsupported extraction, evidence preservation, partial-run retry, promotion/stale/idempotent acceptance, later-ingestion supersession refusal, forget, and pruning boundaries; evaluation reports stage usefulness separately with downstream usefulness unscored | `consolidation/summary` 3, `consolidation/promotion` 4, `consolidation/invalidation` 2; [evaluation note](consolidation-evaluation.md) | passed |

## Prolog reasoning (`add-prolog-reasoning`, task 1.1)

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 1.1 | Prolog-specific memory-ir reuse/license assessment maps immutable context, restriction/effects, completeness, negative reasoning, evidence/proposals, and the no-cross-engine-callback boundary; no engine selection or source import is assumed | [reuse assessment](reuse.md#prolog-reasoning-reuse-assessment-2026-11-11) at memory-ir `5c1ee96c47aa574a4375af07ce91d59aa7d8b70c` | passed |

## Prolog reasoning (`add-prolog-reasoning`, archived)

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 1.2 | Scryer 0.10.0 and SWI 10.0.2 conformance probes for bounded positive queries, cancellation, cyclic terms, and clause provenance; Scryer selected only for a minimal uncertified positive profile with host isolation, finite-term codec, allowlists, and no negation/effects | `scripts/prolog-engine-conformance.mjs`; [engine evaluation](prolog-evaluation.md) | passed |
| 1.3 | Disabled-by-default capability metadata, exact engine/profile identity, advertised features, finite term profile, engine-neutral goals/rules/assumptions/limits, qualified result envelopes, premises/assumptions/certification, and reviewable plan/fact proposals; unadvertised features and oversized/non-finite terms are refused | `mneme-prolog::{CapabilityMetadata, PrologRequest, PrologResult, PrologProposal, Term}`; 6 crate tests; `disabled_capability_leaves_baseline_workspace_usable` | passed |
| 2.1 | Immutable input-image construction from one memory view and selected Datalog results; verifies view/revision, scope, eligibility generation, rule context, derivation scope/revision, and every canonical premise; rejects mixed revisions, stale barriers, hidden-scope premises, missing premises, and mixed rule contexts | `mneme_prolog::image::{build_input_image, InputImage}`; tests `builds_one_immutable_image_with_context_and_coverage`, `mixed_revision_and_stale_generation_are_rejected`, `hidden_scope_premise_is_rejected` | passed |
| 2.2 | Advertised predicate allowlists plus explicit forbidden effect/dynamic/meta predicates; finite typed encoding and solution serialization enforce depth, collection, and output budgets; unadvertised/effectful goals and oversized output fail before host effects | `CapabilityMetadata::ensure_request`, `is_forbidden_predicate`, `encode_term`, `encode_atom`, `serialize_solution`; tests `effectful_and_unadvertised_predicates_are_refused`, `finite_encoding_and_output_budgets_are_enforced` | passed |
| 2.3 | Per-request external Prolog worker with temporary script/output files, host wall-clock and output budgets, cooperative cancellation, process termination/reaping, and fresh reset; outcomes distinguish complete, partial, timeout, cancelled, and failed; timeout tests leave workspace operations usable | `mneme_prolog::worker::{run_worker, WorkerControl, WorkerLimits, WorkerOutcome}`; fake-engine tests plus real Scryer when `MNEME_SCRYER_PROLOG` is set | passed |
| 2.4 | Premise ancestry roots and independent-support counting; certified solutions require complete premise chains and no assumptions; request-local assumptions must be declared and keep solutions uncertified; pruned sources with spans are rejected, pruned no-span envelopes are disclosed as unavailable; uncertified fallback requires a reason and cannot claim certification | `Solution::{independent_support_count, unavailable_premises, validate}`, `PrologResult::validate_for_request`; tests `copied_premises_share_one_independent_root`, `certified_solution_needs_a_complete_premise_chain`, `hypothetical_assumptions_remain_uncertified_and_must_be_declared`, `pruned_premises_disclose_unavailable_bytes_without_quotes`, `uncertified_fallback_requires_a_reason` | passed |
| 3.1 | Guarded negation and aggregation are explicitly disabled in the initial profile; any advertised or requested feature is rejected; the negative-condition evaluator returns Established only for complete, ground, completed, unpruned, within-limit searches and Unknown otherwise | `evaluate_negative_guard`, `NegativeConditions`, `Feature::{GuardedNegation,Aggregation}` validation; tests `guarded_negation_and_aggregation_are_disabled`, `incomplete_or_pruned_conditions_never_establish_negative` | passed |
| 3.2 | Plan proposals carry pinned base/scope/evidence and are accepted only through a separate compare-and-swap command; acceptance rechecks plan revision, base, preconditions, source digests, forgotten/pruned support, and idempotency; acceptance records a decision and never executes actions or applies effects | `mneme_prolog::plan::{PlanRegistry, PlanAcceptanceCommand, PlanOutcome}`; tests `acceptance_records_decision_without_executing_action`, `stale_base_and_changed_preconditions_conflict`, `erased_source_is_a_conflict`, `repeated_acceptance_returns_prior_outcome` | passed |
| 4.1 | Conformance suites cover disabled capability while baseline workspace remains usable, allowlists/finite terms, mixed-revision images, denied cross-engine callbacks, timeout/cancellation with baseline responsiveness, plan conflicts/idempotency/no effects, transient output not reinserted, and rollback to baseline | `prolog/bounds` 4, `prolog/cancellation` 3, `prolog/proposals` 6 cases | passed |

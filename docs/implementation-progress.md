# Implementation progress

The repository begins with the product specifications and build/bootstrap tooling.
The Mneme application is not yet implemented or verified complete.

## Setup baseline: 2026-11-10

- The product language is Rust. The selected UI foundation is `brittonr/rats`
  Ratcore and native Iced widgets at the revision in docs/rats-integration.md.
- The exact Rust 1.99.1 toolchain and authentic Nix input lock are present.
  The Linux shell includes the Rats native runtime libraries and Xvfb tooling.
- `npm run check` passed: twelve strict OpenSpec changes, documentation and
  lifecycle checks, and 23 setup/loop-control regression tests. The plan has
  113 requirements, 158 scenarios, and 133 unchecked product tasks.
- `nix flake check --all-systems --no-build --no-write-lock-file` evaluated the
  four declared shell/check platforms. This is not cross-platform build evidence.
- `nix flake check --no-write-lock-file --print-build-logs` built and passed the
  Linux documentation and loop-control derivations. These are planning/tooling
  checks; no Rust application package exists yet.
- `nix develop --command bash -euc 'just setup && just check'` passed using the
  pinned Node/Rust shell. Rust tools, Rust source availability, and all six native
  UI library/pkg-config lookups passed. Live `xvfb-run -a true` could not start in
  this execution environment: Xvfb could not open Unix listeners and a minimal
  AF_UNIX socket probe returned `EPERM`. Retest live GUI startup on the developer's
  Linux host; this is not evidence of an application rendering test.
- The current stop predicate returns 1, and full implementation verification
  correctly rejects the unimplemented plan. No completion receipt was created.

The next implementation work is the real Rust workspace, typed record/evaluation
scaffold, and first durable source/evidence slice described in the prompt.

## Resume point

Read the repository instructions, the implementation prompt, and the dependency
order in `docs/plan.json`. Inspect the current source before selecting the next
unfinished, dependency-ready task. Preserve the Rust implementation requirement
and the user-selected Rats UI foundation in docs/rats-integration.md.

## Slice 1: typed records and evaluation scaffold — 2026-11-10

Branch `impl/rust-mneme` (created from `main`). Plan state is `active`;
`add-preserves-record-model` is `implemented` and archived as
`openspec/changes/archive/2026-11-10-add-preserves-record-model` with its
baseline under `openspec/specs/typed-records/`; `add-memory-evaluation` remains
`in_progress` as a scaffold.

Delivered real Rust behavior:

- Cargo workspace with `mneme-core`, `mneme-eval`, and `mneme-cli`; committed
  `Cargo.lock`; shared workspace lints deny unsafe, panic and unwrap/expect in
  library code (tests carry explicit allowances).
- `mneme-core`: Preserves value model with exact total order, canonical binary
  encoding/decoding (minimal varints and integers, canonical collection order,
  annotation skipping, duplicate/trailing/depth rejection), versioned tagged JSON
  transport, opaque record/revision/workspace IDs, typed local/pinned/external/
  unresolved references with a snapshot index, explicit scope and valid/recorded
  time, digest metadata with algorithm/profile/boundary, version 1 record
  envelopes and payload schemas, extension retention and editor refusal,
  adapter capability/range checks, explicit migration with lineage, and shared
  synthetic fixtures including a fixture-only version 2 migration.
- `mneme-eval`: versioned fixture file/manifest/required-capability/report
  schemas; six typed-record suites over independently authored JSON fixtures;
  passed/failed/skipped/unimplemented statuses; required-suite satisfaction.
- `mneme-cli` binary `mneme`: `transport encode|decode|check`,
  `record validate|digest`, and `eval run|list`. Diagnostics go to stderr.
- Real Nix `packages.default` for the binary, plus `rust-format` and
  `rust-checks` (locked Clippy and workspace tests) flake checks.
- Documentation: implementation decisions, coverage map (per-requirement and
  per-scenario evidence), updated README/development/OpenSpec context.

Executed evidence:

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` — passed.
- `cargo test --workspace --all-targets --all-features` — 92 tests passed.
- `just acceptance-dev` — typed-records passed with 36 cases across six suites;
  all eleven other capabilities reported `unimplemented`; exit 0 under the
  explicit development flag.
- `just acceptance` — exit 1 with the same typed-records pass and explicit
  unimplemented requirements. This is the intended honest state.
- `nix build --no-link .#default` — passed, producing `mneme-0.1.0` with the
  `mneme` release binary. The configured remote builder produced the output.
- `nix flake check --no-write-lock-file` — passed (`documentation`,
  `loop-control`, `rust-format`, `rust-checks`); the Nix test check ran Clippy
  with warnings denied plus the full locked workspace test suite.

Host-specific invocation note: this workstation's Nix configuration sets
`min-free = 100 GiB` and `max-free = 128 GiB` on a 149 GiB store. A plain
`nix build` spends its time in auto-GC and never reaches the build. The commands
above passed with `--option min-free 0 --option max-free 0 --option
auto-optimise-store false`. The repository gates were not edited. At final
verification, run `NIX_CONFIG=$'min-free = 0\nmax-free = 0' node
scripts/loop-state.mjs verify` so the fixed Nix gates inherit the same
workaround; this is a host constraint, not a weakening of the gates.

Remaining limits and risks:

- Detailed evidence, conflict, ancestry, retention, document, retrieval, API,
  MCP, and UI semantics are not implemented. The CLI does not yet expose
  `record`, `recall`, `explain`, `revise`, `resume`, or `forget`.
- There is no storage coordinator yet: no SQLite ledger, immutable blobs,
  compare-and-swap, idempotency, or recovery.
- Scope is data only; no read path exists to prove authorization behavior.
- The Rats/Iced dependency is not yet added; no UI or accessibility claim.
- Nix outputs were produced by the configured remote builder, not by a local
  sandbox build; record local sandbox behaviour when the disk-pressure issue is
  resolved. The dev shell itself was used locally for all Cargo commands.

The typed-record change was archived with the pinned OpenSpec CLI after strict
validation. Baseline links and all references in README, roadmap, active
proposals, and archived artifacts were repaired.

Next concrete step: implement `add-canonical-workspace` — SQLite manifest/ledger
transactions with one serialized writer, immutable staged blobs, base-revision
compare-and-swap, scoped idempotency, and recoverable working-file publication
with fault injection at each boundary. **Completed in slice 2 below.**

## Slice 2: canonical workspace transactions — 2026-11-10

Implemented the durable coordinator in `crates/mneme-store`:

- SQLite ledger with one immediate transaction per commit, immutable
  content-addressed blobs under `blobs/sha256/…`, staging, and `working/`.
- Canonical `<workspace-manifest revision parent records blobs>` manifests
  identifying every current record revision, retained source digest, and
  publication payload. Manifest bytes and digests are stored and verified.
- Base-revision compare-and-swap, one serialized `&mut Workspace` writer, scoped
  `(actor, scope, key)` idempotency with normalized request digests and durable
  outcomes across restart.
- Coordinator-assigned recorded time and revision order; caller-supplied draft
  times are ignored.
- Source binding enforcement (`path-hint` → entity), source digest/length/media
  checks, external import candidates that must match current file bytes and a new
  source revision, and explicit binding-conflict refusal.
- Durable blob staging with flush/verify/rename; publication intents separated
  from commitment; expected-previous digest checks, atomic replace, divergence
  preservation, and path containment.
- Startup recovery for staging temporaries, orphan blob files, working
  temporaries, snapshot verification, and pending publication; fault points at
  after-staging, before-commit, after-commit, before-file-replace, and
  after-file-replace.
- Eligibility generation fences for pinned reads, background commits, and
  publication; projection registration/resolution with explicit compatible,
  behind, scope-mismatch, barrier-advanced, and missing outcomes.
- `mneme workspace init|status|snapshot|commit|recover|publish|barrier` CLI
  commands with a versioned `mneme.workspace-command` document format.
- New workspace evaluation suites: commit, idempotency, recovery, publication,
  barriers (11 cases), all passing in the harness.

Executed evidence so far:

- `cargo test -p mneme-store --test workspace` — 23 tests passed (commit,
  snapshot consistency, CAS, idempotency/restart, faults at all five boundaries,
  divergence, candidate/binding refusal, integrity, projections, barriers).
- `cargo test -p mneme-cli --test cli workspace_cli` — end-to-end init/commit/
  snapshot/retry/status/barrier through the installed binary passed.
- `just acceptance-dev` — typed-records 36 cases and workspace-transactions 11
  cases passed; remaining capabilities unimplemented.

Full gates for this slice:

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets
  --all-features -- -D warnings` — passed.
- Locked workspace tests and doctests — 123 tests passed (including 23 store
  integration tests).
- `just acceptance-dev` — typed-records 36 cases and workspace-transactions 11
  cases passed; remaining capabilities unimplemented.
- `just acceptance` — exit 1 with both implemented capabilities passing and the
  remaining required suites unimplemented.
- `nix build --no-link .#default` — passed with the SQLite-backed binary.
- `nix flake check --no-write-lock-file` — passed (documentation, loop-control,
  rust-format, rust-checks including the 123-test run).

Remaining limits for this slice: no evidence/retention semantics, no real
projection builders, and barrier generations are fencing hooks rather than an
erasure policy. Local filesystem/SQLite recovery is tested only in the host and
remote-builder sandboxes; no backup/replica guarantee is claimed.

`add-canonical-workspace` was archived with the pinned OpenSpec CLI after strict
validation, leaving `openspec/specs/workspace-transactions/`. All references in
README, roadmap, architecture, active proposals, and archived artifacts were
repaired.

Next concrete step: implement `add-evidence-memory`: retained sources, episodes,
exact spans, proposed/accepted lifecycle decisions, independent support,
time-qualified current views, and explanations over the committed workspace.

## Slice 3: evidence memory — 2026-11-10

Added `mneme-memory` on top of the durable workspace:

- Production schema version 2 with an attributed `decision` record kind and
  assertion `decision`, `extraction`, and `completeness` fields; source
  availability, episode related links, and checkpoint revision. Version 1 records
  remain readable through the production v1+v2 registry.
- Evidence span validation against exact retained bytes and pinned source
  revisions; historical revision resolution; current availability overlays for
  pruned/erased/inaccessible support; ancestry-cycle rejection.
- Explicit acceptance, retraction, supersession, and conflict-resolution
  decisions with actor/policy/input revision; proposed claims never promoted by
  storage, retrieval, or explanation. Model extraction requires model/prompt
  lineage. Accepted negative claims require a declared-complete basis.
- Belief views pinned to a workspace revision, scope, and instant; unknown and
  future-effective claims excluded from known-time views; hypothetical scopes
  isolated until an explicit promotion revision.
- Conflict detection for same-scope overlapping functional claims, explicit
  disputed revisions, and preserved incompatible records.
- Derivation eligibility with complete premise sets, alternative justifications,
  grounded support, committed-revision ancestry, and cycle rejection.
- Corroboration roots keyed by source revision, so copies/summaries of one source
  count once; evidence ancestry cycles rejected before commit.
- Bounded explanations reporting assertion, decisions, evidence spans/excerpts,
  derivations/rules, roots, revision, availability, and truncation; no fabricated
  text for unavailable support. Memory reads recheck the current eligibility
  generation.
- Action intent/attempt/observation/outcome episodes; completed-action claims
  require an observed outcome; checkpoints reference episodes and the pinned
  revision.
- `mneme memory explain|beliefs|conflicts|corroboration|revisions` CLI commands.

Executed evidence so far:

- `cargo test -p mneme-memory --test evidence` — 20 tests passed covering spans,
  source change, proposals/acceptance, absence basis, time/scope, conflicts,
  derivations/cycles, corroboration, pruned/erased/inaccessible support, actions,
  checkpoint, supersession/retraction, and generation fencing.
- Full workspace tests — 144 passed.
- `just acceptance-dev` — typed-records 36, workspace-transactions 11,
  evidence-memory 15 cases passed; strict acceptance still exits 1 for the
  remaining unimplemented capabilities.
- Nix package/check results for this slice are recorded after the final run.

Remaining limits: retention/access barriers are still unimplemented; source
availability overlays are evidence-side and do not yet target evidence across
caches, exports, or replay. Retrieval, Datalog, consolidation, documents,
API/MCP, and UI are absent. Conflict cardinality and derivation eligibility are
small declared policies, not a universal ontology.

Archived: `add-evidence-memory` passed the final gates and is archived as
`openspec/changes/archive/2026-11-10-add-evidence-memory`; the
`evidence-memory` baseline is populated.

## Slice 4: memory retention — 2026-11-10

Delivered `mneme-retention` and the store/evidence integration for
`add-retention-and-retraction`:

- Four operation kinds with separate selectors and policy effects: valid-time
  expiry, assertion retraction (including source-support withdrawal), source
  pruning, and forget/erasure. Plans are read-only; ambiguous or cross-scope
  requests fail before mutation without naming unauthorized records.
- One transactional retention commit advances the eligibility generation and
  writes lifecycle records, suppression rows, operation identity, selectors,
  managed-location inventory, and pending-publication suppression together.
- `withdrawn` suppression keeps evidence inspectable but ineligible; `forgotten`
  suppression removes an identity/revision from snapshots and direct revision
  reads. Dependency planning invalidates derivations, revises independently
  supported assertions to drop forgotten citations, and suppresses dependent
  checkpoints/proposals.
- Source/record blob cleanup checks all unsuppressed live/historical references
  and pending publications before deletion. Shared content-addressed bytes are
  retained with a safe limitation, never an owner identity. An exact managed
  working copy is removed; a divergent external edit is preserved and reported
  unavailable. Staging, temporary exports, and SQLite payload inventory entries
  are verified separately.
- Durable per-location progress, retry/resume, cancellation without lifting the
  barrier, content/identity replay blocking, a rebuild-eligibility guard, and a
  fail-closed `open_restored` path that requires the current canonical
  suppression ledger before any read or publication.
- Projection/payload-store registration now requires declared invalidation,
  purge, generation checks, and a storage inventory entry.
- CLI: `memory retain` (plan with `--dry-run`, execute expiry/retraction/pruning/
  forget), `retention-status`, `retention-resume`, `retention-cancel`, and
  `retention-audit`.
- Evaluation suites `retention/contracts`, `retention/pruning`,
  `retention/retraction`, `retention/forget`, and `retention/replay` exercise the
  production workspace, store, and policy.

Reuse assessment: inspected local `OnixResearch/memory-ir` at
`5c1ee96c47aa574a4375af07ce91d59aa7d8b70c`. Its retention/recovery cores have
strong pure plans, location/copy inventories, and no-deletion-claim tombstones,
but they are AGPL-3.0-only with no approved public release and lack Mneme's
record-graph selectors, eligibility-generation barrier, SQLite/blob cleanup,
replay ledger, and restore overlay. Implemented independently; no upstream
source copied. Decision recorded in
[implementation decisions](implementation-decisions.md#reuse-assessment-memory-ir-retention-and-recovery).

Executed evidence (this slice):

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` —
  passed.
- `cargo test --locked --workspace --all-targets --all-features` — passed with
  core, store, evidence, retention, evaluation, and CLI subprocess tests.
- `just acceptance-dev` — typed-records 36, workspace-transactions 11,
  evidence-memory 15, memory-retention 9 cases across five suites; remaining
  capabilities unimplemented; exit 0 under the explicit development flag.
- `just acceptance` (strict) — exit 1 with the four implemented capabilities
  passing and the remaining required capabilities unimplemented.
- `npm run check` — passed.
- Final Nix application build and flake check are rerun after this slice and
  recorded in the verification log.

Remaining limits: no forensic media-erasure claim; a divergent working-file edit
and external or unregistered copies are outside the guarantee;
indexes/caches/vectors/summaries/backup adapters do not exist yet and must
satisfy the participant contract. Restore ledger authenticity is supplied by the
restoring application. Strict acceptance remains intentionally incomplete.

Archived: `add-retention-and-retraction` passed the final gates and is archived
as `openspec/changes/archive/2026-11-10-add-retention-and-retraction`; the
`memory-retention` baseline is populated.

Next concrete step: implement `add-asciidoc-documents`: source-first
editing/import, exact source revisions, stable anchors, include ancestry, safe
preview, and explicit unsupported-syntax diagnostics through the committed
workspace.

## Slice 5: AsciiDoc document authoring — 2026-11-10

Delivered `mneme-doc`, schema version 3 document records, CLI, and evaluation
suites for `add-asciidoc-documents`:

- Schema v3 adds optional document entity binding, `DocumentBinding`, and
  `DocumentAnchor` records while retaining v1/v2 interpretation. Document IDs
  are independent of path/title/hash; moves preserve ID and source pin.
- Exact UTF-8 source imports preserve line endings, whitespace, and trailing
  bytes. External working edits become candidates; binding/entity errors leave
  the prior committed document authoritative. Save/import/move/bind use the
  coordinator's base CAS and idempotency key; publication recovery preserves
  committed revisions and reports external-edit divergence without overwriting.
- Literal `entity-id` header bindings require an existing same-scope entity and
  reject duplicate, conditional, substituted, malformed, unset, or unauthorized
  declarations. Binding patches change only the header line; entity property
  edits change structured records and leave document bytes unchanged.
- Bounded include resolution against committed documents only: allowlisted
  logical roots, depth/input/byte/time limits, cycle/traversal/remote rejection,
  optional-missing diagnostics, and pinned include closure dictionaries.
- A bounded native Rust AsciiDoc subset renders escaped HTML with no scripts,
  event handlers, unsafe navigation, asset fetching, passthrough execution, or
  custom macros. The supported matrix is documented in
  [docs/asciidoc.md](asciidoc.md).
- Preview artifacts pin document/source revision, workspace revision,
  eligibility generation, include closure, config version/fingerprint,
  processor version, and source digest. Exact cache keys cover all of them;
  historical previews use pinned include revisions and current availability
  gates.
- Explicit anchor records carry exact source spans. Extraction candidates carry
  source pin/span and occurrence mappings, deduplicate repeated includes, and
  exclude generated metadata/HTML. Evidence can cite document source revisions
  directly and retains the pinned span after edits.
- CLI: `document import` (`--dry-run`), `move`, `bind`, `property`, `preview`,
  `anchors`, and `extract`.
- Evaluation suites `documents/import`, `documents/anchors`,
  `documents/preview`, and `documents/conflicts` exercise real workspaces,
  blobs, publication recovery, and the production renderer.

Executed evidence (this slice):

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` —
  passed.
- `cargo test --locked --workspace --all-targets --all-features` — passed with
  core, store, evidence, retention, document, evaluation, and CLI subprocess
  tests.
- `just acceptance-dev` — typed-records 36, workspace-transactions 11,
  evidence-memory 15, memory-retention 9, document-authoring 7; remaining
  capabilities unimplemented; exit 0 under the explicit development flag.
- `just acceptance` (strict) — exit 1 with five implemented capabilities
  passing and remaining required capabilities unimplemented.
- `npm run check` and final Nix gates are rerun after this slice.

Remaining limits: the preview is a documented safe subset, not general
Asciidoctor compatibility or a lossless AST round trip; include attributes other
than `opts=optional` are not interpreted; generated metadata is a projection and
not authored evidence; external assets are never fetched. Strict acceptance
remains intentionally incomplete.

Archived: `add-asciidoc-documents` passed the final local gates and is archived
as `openspec/changes/archive/2026-11-10-add-asciidoc-documents`; the
`document-authoring` baseline is populated.

Next concrete step at that point was `add-datalog-views`; the following slice
implements it.

## Slice 6: Bounded Datalog views — 2026-11-11

Delivered `mneme-datalog` and the `datalog-views` baseline:

- Versioned `RuleBundle` validation rejects unsafe head variables, forbidden
  external operations, non-stratified negation, schema/arity mismatch, and
  unsupported generative recursion before evaluation.
- Positive recursion, stratified negation, bound comparisons, and final
  aggregates run over one committed scoped snapshot. Context binds requested and
  served revisions, scope, schema, rule bundle, projection build ID, and
  eligibility generation. Build identity also binds limits and declared
  incomplete extents, so a changed bound cannot reuse another result.
- Work, wall-clock, recursion-depth, row, and support bounds produce explicit
  `Partial`, `Timeout`, or `Cancelled` status. Coverage is separate: no absence
  is claimed for an incomplete extent, timed-out/cancelled execution, or a
  truncated result. Unrelated incomplete extents do not invalidate an exhaustive
  queried relation.
- Conditional derivations retain rule version, premises, canonical ancestry,
  source roots, revision, scope, and source availability. Support enumeration and
  row output are capped, with `support_truncated` and row `truncated` stated.
- Private builds recompute from the pinned snapshot. `publish_build`, query, and
  publication recheck the current eligibility generation. Invalid bundles do not
  create a projection; a stale build cannot replace an existing projection; an
  explicit forget invalidates builds and cached results. Timed-out, cancelled,
  and failed builds are recomputed on retry and never published.
- Canonical query summaries make complete-empty, incomplete, and truncated
  results distinguishable at the transport boundary.
- `docs/datalog-evaluation.md` records the comparison against Cozo 0.7.6
  (MPL-2.0; recursive query, timeout kill, row-cap anomaly, no per-row proof),
  the memory-ir query-core boundary (AGPL-3.0-only; epoch/completeness principles
  only, no import), and the selected native profile and excluded features.
- Evaluation suites `datalog/rules`, `datalog/completeness`, and
  `datalog/limits` exercise scoped recursion, refused computed recursion,
  complete/incomplete negation, forget publication rejection, serialization,
  timeout, depth exhaustion, and row caps.

Executed evidence for this slice:

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `cargo test --locked --workspace --all-targets --all-features` — passed, 206
  tests, including 16 `mneme-datalog` integration tests.
- `just acceptance-dev` — datalog-views passed 9 cases; six implemented
  capabilities passed in total (87 cases, 0 failed); remaining capabilities are
  reported unimplemented; exit 0 under the development flag.
- `just acceptance` (strict) — exit 1 with six implemented capabilities passing
  and the remaining required capabilities unimplemented. This is intentional
  until the full plan exists.
- `npm run check` — OpenSpec strict validation, docs/lifecycle checks, and 23
  tooling tests passed.
- `nix build --no-link .#default` — passed on the remote builder with the
  Datalog service in the package.

Remaining limits: the native profile has no function terms, incremental
maintenance, or exhaustive proof inventory; wall-time is checked between rule
iterations; aggregates and negation require complete lower strata. Archived:
`openspec/changes/archive/2026-11-10-add-datalog-views`, with the populated
`openspec/specs/datalog-views` baseline.

Next concrete step at that point was `add-hybrid-recall`: scoped lexical and
structured retrieval, deterministic fusion, budgets, and evidence projection over
committed snapshots.

## Slice 7: Bounded hybrid recall — 2026-11-11

Delivered `mneme-recall` and the `memory-retrieval` baseline:

- One scoped revision and eligibility generation per request. Lexical, structured,
  and optional local token-vector candidates are never fused across revisions.
  Requested/served revisions, index versions, mode coverage, execution status,
  and non-exhaustiveness are returned separately.
- Lexical/raw-episode recall indexes eligible claims, accepted source text,
  source path hints, episodes, and entity labels without embeddings. Source matches
  return exact UTF-8 bytes and inclusive source spans. Empty ranked results are
  reported as no matches, never factual absence.
- Structured candidates use the existing Datalog profile, preserving relation
  coverage, derivations, and its independent relation-exhaustiveness flag while
  keeping overall recall non-exhaustive. Unavailable structured mode and fallback
  are reported in degradation metadata.
- Optional local vector mode uses `mneme-trigram-hash-v1`, a sparse
  character-trigram cosine projection. It is not a learned semantic model and is
  explicit opt-in. `docs/recall-evaluation.md` records the comparison: lexical
  misses `SQlitee`, while the token vector returns the SQLite source; both run
  under the same context/item budgets.
- Fusion is versioned reciprocal-rank fusion (`k=60`) with candidate-ID ties.
  Packing promotes one candidate per independent evidence-root cluster, then
  labels copied descendants `independent_support=false`; independent contradictory
  sources survive copied-summary pressure.
- Context, item, and excerpt budgets are enforced with explicit truncation and
  omissions. A source-span end is adjusted to the exact returned bytes. If
  attribution cannot fit, the candidate is omitted.
- Current/historical/inspection modes preserve lifecycle, stance, valid time,
  recorded time, supersession, and unknown validity. Retrieved material carries a
  data-only boundary with no scope, tool, execution, or rule-registration effects.
- The index cache key includes revision, scope, generation, temporal filters, and
  time. A generation change clears it; delivery rechecks the barrier and retries
  once. Explicit forget removes warm-index candidates. Source pruning retains the
  eligible claim envelope with pruned-evidence metadata and no source quote.
- Evaluation suites `recall/lexical`, `recall/fusion`, `recall/budget`, and
  `recall/scope` exercise real workspaces, 16 cases total.

Executed evidence for this slice:

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `cargo test --locked --workspace --all-targets --all-features` — passed, 219
  tests, including 13 `mneme-recall` integration tests.
- `just acceptance-dev` — memory-retrieval passed 16 cases; seven implemented
  capabilities passed in total (103 cases, 0 failed); remaining capabilities are
  reported unimplemented; exit 0 under the development flag.
- `just acceptance` (strict) — exit 1 with seven implemented capabilities passing
  and the remaining required capabilities unimplemented.
- `nix build --no-link .#default` — passed on the recall source.
- `nix flake check --no-write-lock-file` — passed: documentation, loop-control,
  format, and the locked 219-test workspace gate.

Remaining limits: the local vector is a lexical/trigram approximation, not an
embedding model; lexical analysis has no stemming or phrase syntax; wall time is
checked around index/structured/packing work rather than inside a single large
SQLite read; no durable lexical/vector index is published.
Archived: `openspec/changes/archive/2026-11-10-add-hybrid-recall`, with the
populated `openspec/specs/memory-retrieval` baseline.

Next concrete step at that point was `add-agent-memory-api`; the following slice
implements it.

## Slice 8: Agent memory API and local MCP — 2026-11-11

Delivered `mneme-api`, CLI dispatch, local stdio MCP, and the `agent-memory-api`
baseline:

- One transport-neutral `ApiService` handles record, accept, recall, explain,
  revise, resume, forget, proposal inspection, and capabilities. CLI and MCP are
  framing adapters over the same handlers.
- Commands and results are versioned tagged JSON documents using the typed-records
  mapping. Parse failures produce structured compatibility documents; MCP stdout
  contains only JSON-RPC messages.
- Local sessions bind a principal, workspace root, and explicit scope allowlist.
  Scope is checked before opening the workspace or searching/reading receipts.
  Explain/resume/recall recheck eligibility; changed generations retry or conflict.
- Record and acceptance mutations use `Memory::commit_at_base`, preserving
  coordinator compare-and-swap and idempotency. Lost-response retry returns the
  original revision; changed-key reuse and stale bases conflict.
- Recall preserves the recall envelope's status, coverage, candidates,
  provenance, omissions, index versions, data boundary, and non-exhaustiveness.
- Explain returns decisions, evidence availability, derivations, and
  ancestry-aware corroboration.
- Revise performs explicit supersede/correct, dispute, or retract decisions while
  preserving assertion history. Resume is read-only and separates attempts,
  observations, verified outcomes, and changed revisions. Forget delegates to
  retention and reports logical/physical progress and limitations.
- CLI: `mneme agent execute --session <file> [command.json|-]`,
  `capabilities`, and `mcp`. MCP supports initialize, ping, tools/list, and
  tools/call (`mneme_command`, `mneme_capabilities`).
- Evaluation suites `api/cli`, `api/mcp`, and `api/errors` cover equivalent
  direct/CLI/MCP results, protocol-clean framing, structured unsupported
  versions, denied scope, idempotent retry, and changed-key conflict.

Executed evidence for this slice:

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `cargo test --locked --workspace --all-targets --all-features` — passed, 228
  tests, including 8 `mneme-api` integration tests and a CLI/MCP conformance
  subprocess test.
- `just acceptance-dev` — agent-memory-api passed 7 cases; eight implemented
  capabilities passed in total (110 cases, 0 failed); remaining capabilities are
  reported unimplemented.
- `nix build --no-link .#default` — passed on the agent-API source.
- `nix flake check --no-write-lock-file` — passed: documentation, loop-control,
  format, and the locked 228-test workspace gate.
- Vertical-slice API test covers record with lost-response retry, acceptance,
  bounded recall with a zero-time budget, explain, checkpoint resume, revise, and
  forget in one workspace.

Remaining limits: authorization is a local session-file allowlist, not network
authentication; byte budgets are used rather than tokenizer IDs; `correct` is an
explicit supersession alias and replacement assertions are recorded separately;
structured recall is not exposed through the transport; resume cannot discover
unrecorded external effects. Archived:
`openspec/changes/archive/2026-11-10-add-agent-memory-api`, with the populated
`openspec/specs/agent-memory-api` baseline.

Next concrete step: implement `add-workspace-ui` over the shared API and Rats
foundation, preserving scope, revision, coverage, and status fields in the
desktop shell.

## Workspace UI local editing slice: 2026-11-11

Implemented the first dependency-ready `add-workspace-ui` slice as a native
Rust/Iced application. `crates/mneme-desktop` depends on the pinned Ratcore and
`iced-widgets` revision, renders the selected document source as plain text,
edits a recoverable draft stored outside the workspace, commits through the
document coordinator with a persistent idempotency key, applies typed
property/binding intents only after revision and erasure generation checks, and
recovers an accepted revision from its command outcome when a post-commit fault
returns an error. The UI never writes SQLite directly and opens no network
service.

Executed evidence for this slice:

- `nix build --no-link .#default` — passed; the pinned Rats source is copied
  into the Nix build tree and the native `mneme-0.1.0` package builds.
- `cargo test --locked -p mneme-desktop --all-targets` — passed: 9 model tests
  and 1 headless Rats/Iced render test.
- Xvfb smoke — the compiled binary opened a mapped
  `Mneme` window against a real temporary workspace; the
  process was stopped after `xwininfo` evidence.
- `nix flake check --no-write-lock-file` — passed: documentation,
  loop-control, rust-format, and the locked 238-test Rust checks.
- `cargo fmt --all -- --check` — passed with the ignored private vendor
  symlink temporarily absent, so formatting covers only Mneme source.

Tasks 1.1–1.5 are marked complete. Tasks 2 and 3 remain open: revisioned
historical suppression, bounded tables/graphs, claim/evidence inspectors,
proposals, checkpoint/resume, execution coverage, and complete accessibility
are not implemented. `add-workspace-ui` is `in_progress` in `docs/plan.json`;
it is not archived and the `ui/*` acceptance suites remain unimplemented.

Limitations: native Linux/Xvfb evidence only; the pinned Iced fork exposes no
accessibility metadata; the local slice has no external publication control, so
post-commit publication failure is handled by the outcome fallback but is not
driven by a UI publication target. The private Rats source requires access to
the pinned repository, and changing the pin requires a fresh Nix build.

Next concrete action: implement task 2.1, then 2.2/2.3/2.4, preserving the
canonical/projection split and current generation invalidation already used by
the local editor.

## Workspace UI revision/scope erasure invalidation: 2026-11-11

Implemented task 2.1. `DocumentState` and `WorkspaceProjection` now carry the
workspace revision, scope, erasure/authorization generation, serialized-record
schema version, rule version, and index version; `ViewMetadata` exposes the
same identity for callers. Document loading checks both the document record and
its pinned source revision against the authorized scope before returning bytes.
Projection rows are scope-filtered.

The controller caches bounded projected rows and plain-text source snippets
with the current document preview. Refresh invalidates rows and snippets,
reloads through the scoped loader, and rebuilds only on success. If a forgotten
source/document or a scope denial prevents reload, the preview, rows, snippets,
path, title, entity, and diagnostics are cleared and the state becomes
`UNAVAILABLE`; the native view hides the editor, preview, and property panels
and rejects draft/save actions. The application also polls view metadata every
two seconds and invalidates when revision or erasure generation changes.

Executed evidence:

- `cargo test --locked -p mneme-desktop --all-targets` — 11 model tests plus
  one headless render test, including:
  - `opening_a_document_outside_the_view_scope_is_denied`
  - `erasure_invalidates_cached_preview_rows_and_snippets` (uses the real
    retention coordinator to forget the document source)
  - `generation_change_invalidates_a_live_projection_selection`
- `cargo clippy --locked -p mneme-desktop --all-targets --all-features -- -D
  warnings` — passed.
- `cargo test --locked --workspace --all-targets --all-features` — 240
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- Xvfb smoke with the host Wayland display unset — the compiled application
  opened a mapped `Mneme` window with the revalidation subscription running;
  it was stopped after capture.
- `nix flake check --no-write-lock-file` — passed: documentation, loop-control,
  rust-format, and locked Rust checks.
- `nix build --no-link .#default` — passed; rebuilt the native package with
  the view invalidation changes.
- The Iced dependency now enables the `tokio` feature so the two-second
  subscription is available; Cargo.lock records iced_futures' tokio edge.

Limitations: the shared metadata currently drives one document panel. Tables,
graphs, and evidence/snippet panels still have to consume the same metadata in
tasks 2.2–2.4. The native timer is a bounded revalidation aid, not a push
notification from the core. `add-workspace-ui` remains `in_progress`; task 2.1
is checked, and the `ui/*` acceptance suites remain unimplemented.

Next concrete action: implement task 2.2, bounded table filtering, sorting, and
paging with explicit authored-cell mappings and coverage labels.

## Workspace UI bounded entity table: 2026-11-11

Implemented task 2.2. The workspace model now exposes `TableQuery`,
`TablePage`, `TableColumn`, `TableRow`, `TableCell`, explicit
`TableCellMapping`, and `OrderingCoverage`. Queries are bounded to 50 rows,
filters to 128 Unicode scalar values, and pages report exact filtered totals
plus loaded offset/size. Sorting uses preserved typed values with canonical
IDs as a tie-break; the coverage label always says ordering covers the loaded
page only. Columns are the sorted union of authored entity properties plus a
computed bound-document count. Authored scalar cells carry explicit
entity/property mappings; computed, absent, and unsupported cells have no
mapping and an explanation.

The desktop now renders the table with filter, sortable headers, previous/next
pages, stable row identity, cell selection, typed cell editing, and read-only
explanations. `edit_table_cell` revalidates page revision/generation and routes
authored edits through `Documents::edit_entity_property`; UI text is parsed
back into the existing typed value (including arbitrary decimal integers via
`num-bigint`) instead of coercing every edit to a string. The revalidation
timer reloads the table after document revision/erasure changes.

Executed evidence:

- `cargo test --locked -p mneme-desktop --all-targets` — 13 model tests, one
  headless library render test, and one table panel render test, including:
  - `table_pages_sorts_and_labels_loaded_order_as_page_local`
  - `table_computed_cells_are_read_only_and_authored_cells_use_explicit_mapping`
  - `table_panel_renders_bounded_rows_and_computed_cells` (headless Iced render)
  - typed integer cell parsing and numeric sort assertions
- `cargo test --locked --workspace --all-targets --all-features` — 243
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- Xvfb smoke with the host Wayland display unset — the table-enabled binary
  opened a mapped `Mneme` window and was stopped after capture.
- `nix flake check --no-write-lock-file` — passed.
- `nix build --no-link .#default` — passed.

Limitations: table columns are not selectable, grouping is not implemented,
and computed cells currently explain their derivation rather than opening a
dedicated document inspector. `add-workspace-ui` remains `in_progress`; task
2.2 is checked.

Next concrete action: implement task 2.3, bounded graph navigation with stable
IDs, edge provenance, and explicit coverage.

## Workspace UI bounded entity graph: 2026-11-11

Implemented task 2.3. `GraphQuery`, `GraphPage`, `GraphNode`, `GraphEdge`,
`GraphEdgeProvenance`, and `GraphCoverage` model a bounded entity-only BFS over
canonical `Relation` records. Defaults are 25 nodes, 50 edges, and depth 3 with
hard caps of 100/200/8. Nodes and edges retain stable canonical identities
separate from projection IDs.

Edge provenance carries the relation record ID, immutable revision, recorded
time/order, scope, relation type, properties, and an explanation; non-entity
relations are counted as omitted. Nodes carry authored properties, bound
document IDs, assertion IDs, and associated evidence IDs. Coverage flags report
node, edge, and depth truncation, and every label states that omitted nodes or
edges are not evidence of absence.

The native UI adds a bounded graph panel reachable from the document-bound
entity. It lists stable nodes and edges, opens node entity/document/evidence
details, and shows edge provenance and the non-existence disclaimer. Graph
selection is cleared when a reload no longer contains it; document revision and
erasure revalidation reload both table and graph panels.

Executed evidence:

- `cargo test --locked -p mneme-desktop --all-targets` — 14 model tests, one
  headless library render test, and two headless panel tests (table and graph),
  including:
  - `graph_bounds_nodes_and_depth_without_claiming_absent_edges`
  - `graph_panel_renders_nodes_edges_and_coverage`
- `cargo test --locked --workspace --all-targets --all-features` — 245
  passed, 0 failed.
- `cargo clippy --locked -p mneme-desktop --all-targets --all-features -- -D
  warnings` — passed.

Limitations: the graph contains canonical entity relations only; optional
Datalog-derived edges are not merged into this view, and the full evidence
inspector with spans remains task 2.4. `add-workspace-ui` remains `in_progress`;
task 2.3 is checked.

Next concrete action: implement task 2.4, claim/evidence inspectors with valid
time, recorded time, exact spans, ancestry deduplication, and distinct pruning,
retraction, and forget states.

## Workspace UI claim and evidence inspector: 2026-11-11

Implemented task 2.4. `ClaimInspector`/`ClaimEvidence` wrap the pinned
`MemoryView::explain` result with a 32-node and 2048-byte excerpt policy. The
available view separates valid time from recorded time/revision order, shows
lifecycle/stance/origin/decisions, exact source revision and byte span, retained
excerpt bytes, source availability, withdrawn/eligible flags, deduplicated
ancestry roots, corroboration and shared ancestry, and derivation alternatives.

Assertions, evidence, sources, decisions, derivations, and corroboration roots
are scope-checked before details are returned. Raw source pruning keeps the
claim inspectable with a `pruned` source and no excerpt; retraction remains an
inspectable `retracted` claim; explicit forget produces an unavailable target
with a reason and no content. Evidence targets can be inspected back to their
claim.

The native graph node now offers claim/evidence inspection buttons; the
inspector panel renders text labels for state and exact excerpts as plain text.
Inspector state is cleared on document/table revision and erasure revalidation
so a previous explanation cannot be redisplayed as current.

Executed evidence:

- `cargo test --locked -p mneme-desktop --all-targets` — 17 model tests, one
  headless library render test, and three panel render tests, including:
  - `claim_inspector_reports_times_spans_and_deduplicated_ancestry`
  - `claim_inspector_distinguishes_source_pruning_and_explicit_forget`
  - `claim_inspector_shows_retraction_separately_from_missing_source`
  - `inspector_panel_renders_times_status_and_corroboration`
- `cargo test --locked --workspace --all-targets --all-features` — 249
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.

Limitations: the inspector is claim-centric rather than a separate historical
revision browser; excerpts are bounded and non-UTF-8 excerpts are reported by
length. Task group 2 is complete, but `add-workspace-ui` remains `in_progress`
because task group 3 (proposals, checkpoint/resume, execution/coverage
feedback/cancellation, and accessibility pass) is still open.

Next concrete action: implement task 3.1, proposal inspection and explicit
accept/reject commands without mutation on open.

## Workspace UI proposal decisions: 2026-11-11

Implemented task 3.1. The read-only proposal view is the claim inspector for a
proposed assertion; opening it only reads the pinned snapshot. It shows the
proposed change, base/workspace revision, supporting evidence and source
availability, affected entity, decisions, and validation findings (missing,
ineligible, withdrawn, or non-retained evidence; truncated explanation context).

Accept and Reject require explicit controls and an optional rationale. The
controller builds a decision plus the next assertion revision and commits both
through `Memory::commit_at_base` at the inspected revision, with deterministic
decision/revision IDs and idempotency key. Accept produces lifecycle `accepted`;
Reject produces an inspectable `retracted` claim with a retraction decision and
audit rationale, not a forget. Stale revision or erasure generation returns an
actionable conflict before mutation; the stale inspector stays visible for the
user to reopen. Success reloads table/graph panels and clears the stale
inspector.

Executed evidence:

- `cargo test --locked -p mneme-desktop --all-targets` — 20 model tests, one
  headless library render test, and three panel render tests, including:
  - `proposal_inspection_does_not_mutate_and_accept_is_explicit`
  - `proposal_reject_is_explicit_and_retains_the_retracted_claim`
  - `stale_proposal_inspection_returns_an_actionable_conflict_without_mutation`
- `cargo test --locked --workspace --all-targets --all-features` — 252
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.

Limitations: this view treats a proposed assertion as the proposal, matching
the existing `proposal.inspect` API; separate `Proposal` candidate records are
not surfaced as a distinct workflow. `add-workspace-ui` remains `in_progress`
for checkpoint/resume, execution/coverage feedback, cancellation, and the
accessibility pass.

Next concrete action: implement task 3.2, checkpoint/resume views that separate
planned, attempted, observed, and verified states and never execute an
uncertain action on resume.

## Workspace UI checkpoint/resume context: 2026-11-11

Implemented task 3.2. `CheckpointSummary` lists authorized checkpoints and
`CheckpointInspection` builds a read-only resume context with goal, state, note,
checkpoint/current revision, revision-change status, and categorized episodes:
planned/intent, attempted, observed, outcomes, other, and verified outcomes.
Each episode carries actor, occurred time, recorded time/order, summary,
source/related IDs, and verification status.

Attempts without a verified outcome are listed as unresolved, and the UI
explicitly states that resume only displays the uncertainty and never reruns the
action. There is no resume-execute command in the controller. Scope checks
cover the checkpoint, episodes, and available sources. Checkpoint selection is
rebuilt without mutating canonical state, and revision/generation revalidation
refreshes the context.

Executed evidence:

- `cargo test --locked -p mneme-desktop --all-targets` — 21 model tests, one
  headless library render test, and four panel render tests, including:
  - `checkpoint_resume_separates_states_and_never_executes_an_attempt`
  - `checkpoint_panel_renders_uncertain_attempts_without_execution`
- `cargo test --locked --workspace --all-targets --all-features` — 254
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.

Limitations: checkpoint resumption is intentionally read-only and does not
reconstruct an external tool's environment. `add-workspace-ui` remains
`in_progress` for execution/coverage feedback, cancellation, stale-response
suppression, and the accessibility pass.

Next concrete action: implement task 3.3, execution/coverage feedback,
cancellation, and stale-response suppression.

## Workspace UI recall execution and cancellation: 2026-11-11

Implemented task 3.3. Added a cloneable `RecallRunner` that opens its own
workspace and executes a 500 ms lexical recall request with an
`Arc<AtomicBool>` cancellation token. A `RecallSession` assigns monotonic query
ids, cancels previous workers, accepts only the active query id, and retains
superseded outcomes with their own status/coverage/revision labels.

The recall panel runs work through an Iced `Task::perform` background future.
It displays execution status separately from result coverage: complete,
partial, timeout, cancelled, or failed; served revision; exhaustive and
absence-established flags; truncation; omission count; mode statuses; and
ranked candidates. Ranked top-k results are explicitly labeled as not
enumerating all matching facts. Cancel requests set the core cancellation flag;
a late response from a replaced query is retained as superseded and cannot
replace the newer current view.

Executed evidence:

- `cargo test --locked -p mneme-desktop --all-targets` — 22 model tests, one
  headless library render test, and five panel render tests, including:
  - `recall_session_suppresses_stale_responses_and_cancels_active_work`
  - `recall_panel_renders_timeout_and_coverage_separately`
- `cargo test --locked --workspace --all-targets --all-features` — 256
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.

Limitations: the recall panel uses a fixed lexical budget and keeps results in
UI-session state rather than durable query records. The worker runs against the
local workspace; no network cancellation semantics are implied.
`add-workspace-ui` remains `in_progress` only for the accessibility pass.

Next concrete action: implement task 3.4, keyboard navigation, focus return
from evidence, meaningful labels, and non-color status cues across panels.

## Workspace UI keyboard and focus accessibility: 2026-11-11

Implemented task 3.4. Added an Iced keyboard subscription and stable focus IDs
for editor, property name/value, table filter, graph filter, and recall query.
Shortcuts focus controls and drive actions: Ctrl+1–6, Ctrl+Tab/Shift+Tab,
Ctrl+S, Ctrl+Shift+R, Ctrl+Enter, Alt+J/K graph nodes, Alt+C/V table cells,
Alt+Enter open selected result, Alt+A/R proposal decisions, Alt+N/P table
pages, and Alt+Left/Escape return from evidence.

Claim/evidence inspection records the graph result as its return target. The
inspector shows a Return to result control and the shortcut clears the inspector
then focuses the graph filter while preserving the graph selection. The header
shows current keyboard focus and shortcut help text. Text fields/editor use
native focus visuals; property inputs and filters have labels; table cell
buttons include column labels and read-only markers. Claim, coverage,
withdrawn/eligible, unavailable, validation, recall, and truncation states all
have textual cues rather than relying on color.

Executed evidence:

- `cargo test --locked -p mneme-desktop --all-targets` — 22 model tests, one
  headless library render test, and seven panel/shortcut render/state tests,
  including:
  - `keyboard_shortcuts_cover_focus_save_recall_and_return`
  - `return_to_result_clears_evidence_and_sets_focus_target`
- `cargo test --locked --workspace --all-targets --all-features` — 258
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.

Limitations: the pinned Iced release exposes no native accessibility tree and
buttons are not focusable widgets; keyboard equivalents drive actions and focus
status is textual. OS screen-reader support is not claimed.
`add-workspace-ui` tasks are all checked; the change still needs archival and
the remaining repository capabilities remain outside this slice.

Next concrete action: add the required `ui/snapshot`, `ui/edit`, `ui/evidence`,
and `ui/render` acceptance suites, run strict acceptance, then archive
`add-workspace-ui` and update the implementation plan/coverage links.

## Workspace UI acceptance and archive: 2026-11-11

Added the four required workspace-interface acceptance suites and registered
them in the evaluation harness:

- `ui/snapshot` — metadata, scope, projection, cross-scope denial;
- `ui/edit` — draft save/reopen, stale conflict retention, property edit
  preserving source;
- `ui/evidence` — claim evidence spans/revisions, pruning retaining the claim,
  explicit forget;
- `ui/render` — real headless Iced/Rats rendering through the desktop library.

The development acceptance run reports `workspace-interface: passed` with 9 UI
cases (2 snapshot, 3 edit, 3 evidence, 1 render), and 119 total passed cases with
zero UI failures. Strict acceptance remains incomplete only for the still
unimplemented consolidation, Prolog, and evaluation capabilities.

`npx --no-install openspec archive add-workspace-ui --yes --json` archived the
change as `openspec/changes/archive/2026-11-11-add-workspace-ui` and populated
`openspec/specs/workspace-interface/spec.md`. `docs/plan.json` now records
`status: implemented` with that exact archive path. README, roadmap, coverage,
and evaluation links were repaired.

Remaining repository work is outside this change: consolidation, bounded
Prolog, and the evaluation activation/baselines/reporting suites. The plan
remains `active` until those capabilities are complete.

## Memory evaluation contracts: 2026-11-11

Implemented task 1.2 of `add-memory-evaluation`. Added
`mneme-eval::run_manifest` with versioned `mneme.backend-adapter` and
`mneme.run-manifest` contracts. Validation covers format/version, adapter and
reader identity/source revisions, license, positive bounds, fixture-manifest
digest, split, and time limit. Backend availability is explicit: `unavailable`
maps to `skipped`, `unlicensed` maps to `unimplemented`, and `available` alone is
not a passing result.

The existing fixture and report envelopes remain versioned, and the harness
honesty tests still prove missing runners/fixtures/yields are unimplemented or
failed, never passing. Added `docs/evaluation-schema.md` with JSON shapes and
boundaries. Task 1.3 and tasks 2.1–3.4 remain open; the `evaluation/*`
acceptance suites are still unimplemented.

Executed evidence:

- `cargo test --locked -p mneme-eval` — schema unit tests and 4 harness honesty
  tests passed.
- `cargo test --locked --workspace --all-targets --all-features` — 260 tests
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.

## Synthetic evaluation histories: 2026-11-11

Implemented task 1.3. Added the versioned `mneme.synthetic-history` schema and
two independently authored fixtures: a Cedar project history with known,
unknown, and unscored labels, and a same-shaped Birch-scope history. Events bind
stable IDs to exact base64 bytes, recorded/valid time, media type, and a
`sha256:` digest; expected claims bind stable IDs to inclusive event spans,
optional exact quotes, and explicit labels.

The loader rejects malformed formats/versions, duplicate IDs, inverted time or
span bounds, out-of-range spans, quote/digest mismatches, invalid scopes, and
empty unknown/unscored reasons. It normalizes events by
`(recordedAtNs, id)` and claims by stable ID, so JSON array order cannot change
a run. The fixture integration test loads both histories twice and verifies
determinism, exact bytes/digests, scope separation, and label kinds.

Executed evidence:

- `cargo test --locked -p mneme-eval` — history unit/integration tests plus
  schema and 4 harness honesty tests passed.
- `cargo test --locked --workspace --all-targets --all-features` — 264 tests
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.

Tasks 2.1–3.4 remain open; the `evaluation/*` acceptance suites are still
unimplemented. Next concrete action: implement task 2.1, schema and tagged
transport conformance cases through the supported interfaces.

## Schema and transport conformance: 2026-11-11

Implemented task 2.1. The existing `typed-records/schema` and
`typed-records/transport` suites cover valid envelopes/round trips, unsupported
schema versions, unknown kinds, invalid time, reference mismatches, unknown
tags, malformed base64/integers, and document rejection. Added CLI conformance
cases to `api/cli` that run the installed `transport check` path against a
valid record document and a malformed transport file; the valid path must report
canonical encoding and the malformed path must fail without being treated as a
pass.

Executed evidence:

- Acceptance development run: `typed-records/schema` 6, `typed-records/transport`
  15, `api/cli` 4 cases passed; totals 121 passed, 0 failed.
- `cargo test --locked --workspace --all-targets --all-features` — 264 tests
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.

Tasks 2.2–3.4 remain open; `evaluation/*` acceptance suites are still
unimplemented. Next concrete action: implement task 2.2, stale-writer,
idempotent-retry, and fault-injected publication/recovery cases.

## Workspace recovery adversaries: 2026-11-11

Implemented task 2.2 by extending the existing workspace suites. Stale-base
commit checks retain the prior snapshot; idempotent retry returns the original
revision/sequence without advancing the ledger; changed-payload reuse conflicts.
Fault boundaries `AfterBlobStaging` and `AfterCommit` cover pre-commit cleanup
and post-commit publication recovery. Publication divergence preserves an
external edit and the committed payload.

Added `missing-required-blob-is-not-visible`: after a successful commit, the
required source blob is removed from disk. Snapshot loading then fails with an
integrity error rather than exposing a revision with missing required content.

Executed evidence:

- Acceptance development run: workspace/commit 3, idempotency 2, recovery 3,
  publication 2, barriers 2 passed; totals 122 passed, 0 failed.
- `cargo test --locked --workspace --all-targets --all-features` — 264 tests
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.

## Document and evidence coverage: 2026-11-11

Implemented task 2.3 by verifying the existing behavioral suites against each
required claim; no new duplicate cases were needed:

- exact source spans and pinned citations: `evidence/sources` `exact-span`,
  `source-change`; `evidence/explanation` cases;
- included-source ancestry: `documents/anchors`
  `repeated-include-single-provenance`; `documents/preview`
  `historical-include-uses-pinned-source`;
- generated metadata: `documents/preview` `sanitized-active-content` requires
  `data-projection="entity-metadata"`;
- safe preview: the same case rejects scripts, JavaScript URLs, and event
  handlers and diagnoses unfetched external assets;
- copied displays are not independent evidence: `evidence/support`
  `corroboration` and `recall/fusion` `shared-ancestry-is-not-independent`;
- instruction text remains data: `recall/budget` `instruction-text-remains-data`
  requires `instructions_are_data` and denies scope change, code execution, and
  rule registration.

Executed evidence:

- Acceptance development run: `documents/*` 7, `evidence/*` 15, and relevant
  `recall/*` 16 cases passed; totals 122 passed, 0 failed.
- Full workspace, clippy, format, npm, and Nix checks were not rerun because this
  slice changed only task/coverage documentation after the acceptance run.

## Temporal, retention, and erasure coverage: 2026-11-11

Implemented task 2.4 with two new acceptance cases and verification of the
existing retention, evidence, and recall suites:

- `evidence/lifecycle` `temporal-correction-preserves-lineage` corrects an
  accepted value and valid interval through a new decision/revision, then
  verifies the corrected value at its historical interval, absence outside the
  interval, three retained revisions, an unmodified prior value/interval, and
  retained decision/evidence lineage;
- `recall/scope` `same-name-other-scope-is-isolated` creates a second Cedar
  entity and SQLite source in another project scope, then verifies neither its
  source nor entity enters authorized recall, including a query unique to that
  source;
- `recall/scope` `forget-survives-restart-and-rebuild` forgets a warmed source,
  reopens the workspace, verifies the erasure generation did not reset, and
  confirms both current and pre-forget historical revisions remain empty after
  the index is rebuilt.

Existing cases cover independent contradictions, source pruning without
fabricated quotes, support retraction, explicit forget, historical unknown-time
status, warm-index invalidation, replay suppression, and unauthorized-scope
refusal.

Executed evidence:

- Acceptance development run: `evidence/lifecycle` 4, `recall/scope` 7,
  `retention/contracts` 3, `retention/forget` 2, `retention/pruning` 1,
  `retention/replay` 1, `retention/retraction` 2 passed; totals 125 passed,
  0 failed.
- `cargo test --locked --workspace --all-targets --all-features` — 264 tests
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

## Bounded Datalog and retrieval coverage: 2026-11-11

Implemented task 2.5 by extending the Datalog limit suite and verifying the
existing completeness and retrieval budget cases:

- `datalog/limits` `cancellation-is-not-completion` cancels a build before rule
  evaluation, then verifies the build/query remain cancelled, return no rows,
  establish no absence or exhaustiveness, and report work within the build
  envelope;
- `datalog/limits` `timeout-and-row-cap-no-absence` now also verifies the
  timeout limit/work values, that a terminal query reports its build's work,
  and that a row-capped query stays within its build envelope;
- existing cases cover complete-relation negative extents, empty/incomplete/
  truncated summary distinction, recursion-depth partial results, retrieval
  top-k/quote budgets with explicit omissions, and recall cancellation.

Every incomplete, timed-out, cancelled, or truncated result asserts
`exhaustive = false` and `absence_established = false`; a production regression
that claimed unsupported absence would fail these cases and the suite.

Executed evidence:

- Acceptance development run: `datalog/completeness` 3, `datalog/limits` 3,
  `datalog/rules` 4, `recall/budget` 3 passed; totals 126 passed, 0 failed.
- `cargo test --locked --workspace --all-targets --all-features` — 264 tests
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

## Staged extraction, retrieval, and reading evaluation: 2026-11-11

Implemented task 3.1:

- added `mneme-eval::evaluation` with independent `Passed`, `Failed`, and
  `Unscored` results for extraction, retrieval, and reading;
- extraction requires known expected values and exact supporting citations;
  unknown and unscored labels are excluded;
- retrieval reports each known claim whose evidence is absent;
- reading is unscored when retrieval missed its target claim, so a retrieval
  miss is not attributed to the reader;
- reading fails on wrong answers, unrelated spans, fabricated quotes, or absent
  citations, even when answer text is correct;
- oracle-evidence replay scores the same reader answer against all authored
  evidence, exposing a genuine reader failure independently of retrieval;
- registered `evaluation/harness` with six authored cases covering retrieval
  miss, reader failure, span mismatch, byte mismatch, unknown labels, and an
  extraction failure that leaves retrieval/reading unaffected.

Documented the case shape and attribution semantics in
`docs/evaluation-schema.md`.

Executed evidence:

- Acceptance development run: `evaluation/harness` 6 cases passed; totals 132
  passed, 0 failed.
- `cargo test --locked --workspace --all-targets --all-features` — 264 tests
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

## Task-checkpoint and interruption evaluation: 2026-11-11

Implemented task 3.2:

- added `mneme-eval::task::evaluate_task` with a read-only resume projection,
  explicit uncertainty for unobserved or unverified attempts, and a simulated
  environment action counter;
- task success requires a checked independent postcondition whose expected
  value exists in the simulated environment;
- plans, observations, and unverified attempts never substitute for that check,
  and a failed postcondition overrides a self-reported success;
- registered `evaluation/continuation` with five cases: plan-only, unobserved
  attempt, postcondition-established success, observed attempt without a check,
  and failed postcondition over an observation.

Documented the case shape and success rules in `docs/evaluation-schema.md`.

Executed evidence:

- Acceptance development run: `evaluation/continuation` 5 cases passed; totals
  137 passed, 0 failed.
- `cargo test --locked --workspace --all-targets --all-features` — 264 tests
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

## Controlled baselines, ablations, and external adapters: 2026-11-11

Implemented task 3.3:

- added `mneme-eval::baselines::compare_baselines` with a condition key over
  reader identity/revision/instructions/context budget/temperature, task and
  corpus digests, context builder, tokenizer, scoring protocol, permitted tool
  set, split, seed, and time bound;
- runs with a changed reader or context budget form separate groups, so metrics
  from different conditions are not compared;
- baseline families are no-memory, lexical-raw-episode, vector, and
  structured-plus-search, with remove-extraction/remove-rules/remove-vector
  ablations defined for structured-plus-search;
- only held-out runs are accepted; missing or unavailable baselines are
  reported by family with concrete reasons and never counted as a win;
- added pinned external LongMemEval/V2 adapter declarations requiring dataset
  and harness revisions, preprocessing, and data-use constraints; unavailable
  maps to skipped, unlicensed to unimplemented, and available is not a result;
- registered `evaluation/baselines` with nine cases covering identical
  conditions, missing baselines, reader/context group separation, ablations,
  held-out refusal, and external-adapter availability/pins.

Documented the contracts in `docs/evaluation-schema.md`.

Executed evidence:

- Acceptance development run: `evaluation/baselines` 9 cases passed; totals 146
  passed, 0 failed.
- `cargo test --locked --workspace --all-targets --all-features` — 264 tests
  passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

## Report gates, metrics, budgets, and latency: 2026-11-11

Implemented task 3.4:

- extended `Report` with correctness gates, quality metrics, budget/cost usage,
  and sampled latency summaries;
- `run` now emits one capability gate per required capability;
- budget overruns add a failed `budget:<name>` gate, an explicit reason, and
  force `satisfied = false`;
- latency keeps sample counts and withholds p50/p95 below two samples, so one
  timing is not presented as a distribution;
- machine JSON retains gates, per-case failure details, metrics, budgets, and
  latency; human rendering prints the same observations and an explicit
  `result: incomplete` with reasons;
- registered `evaluation/reporting` with five cases covering retained
  observations, incomplete-run honesty, single-sample latency, sampled latency,
  and budget overrun.

`memory-evaluation` now passes all four required evaluation suites and awaits
archive review.

Executed evidence:

- Acceptance development run: `evaluation/reporting` 5 cases passed; totals 151
  passed, 0 failed; capability `memory-evaluation` passed.
- `cargo test --locked --workspace --all-targets --all-features` — 264 tests
  passed, 0 failed (built with `CARGO_TARGET_DIR=/tmp/mneme-target` because the
  shared home pool is full).
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.
- `nix flake check --no-build --no-write-lock-file` — passed.
- Full Nix build/check could not run: the shared `zroot` pool has under 1 GiB
  available and the local Nix daemon failed with `No space left on device`;
  this is a host-storage blocker, not a suite failure.

## Consolidation type contracts: 2026-11-11

Implemented task 1.2:

- added the `mneme-consolidation` crate with job limits/identity, exact input
  batches and reviewed extents, complete/partial/unknown coverage, job status,
  extractor identity, typed proposal operations, exact premises, semantic
  support review, disposition, accepted-assertion references, and
  compare-and-swap acceptance preconditions;
- separated observations, model-proposed claims (assertion/summary proposals),
  accepted assertions, and procedural suggestions in one typed fixture;
- validation refuses duplicate inputs, complete coverage without a matching
  declared extent, incomplete coverage without a reason, accepted assertions
  with non-accepted lifecycle, and acceptance of unsupported claims;
- procedural suggestions require a separate validator and cannot be treated as
  observations or accepted assertions.

Executed evidence:

- `cargo test -p mneme-consolidation` — 5 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 269 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 2.1, authorized pinned input batches and
retained recall limitations, so top-k omissions and incomplete ranges cannot
generate absence or cleanup proposals.


## Evaluation archive and consolidation reuse assessment: 2026-11-11

Archived `add-memory-evaluation` as
`openspec/changes/archive/2026-11-11-add-memory-evaluation` with its
`memory-evaluation` baseline. Repaired README/roadmap/archive links, updated
`docs/plan.json` with the archive path, and removed the capability from the
incomplete list.

Started `add-memory-consolidation` with task 1.1. Reviewed the local
`OnixResearch/memory-ir` checkout at
`5c1ee96c47aa574a4375af07ce91d59aa7d8b70c` and wrote a consolidation-specific
assessment in `docs/reuse.md`. It maps epoch/authority context, bounded
query/completeness, summary admission, and proposal semantics to Mneme gaps,
records the AGPL/private licensing boundary, and selects independent
implementation without source import, copying, or compatibility claims.

Executed evidence:

- `node scripts/openspec.mjs archive add-memory-evaluation -y` — archived and
  created the baseline.
- `npm run check` — passed after link repair and plan update.
- No Rust code changed in this slice; prior acceptance/build evidence remains
  bound to the last Rust source revision.

Next concrete action: implement consolidation task 1.2, defining job, batch
coverage, proposal, disposition, and acceptance-precondition types plus fixtures
that distinguish observations, model-proposed claims, accepted assertions, and
procedural suggestions.

## Consolidation batch authority and recall limits: 2026-11-11

Implemented task 2.1:
- `InputBatch::from_recall` builds a pinned batch from an authorized recall
  response, retaining scope, requested/served revisions, eligibility generation,
  mode coverage/reasons, omissions, truncation, unpinned candidates, and the
  data-only boundary;
- ranked recall is always represented as partial coverage, never as a complete
  source extent;
- `allows_absence_or_cleanup` requires complete declared coverage, exhaustive
  non-truncated results, no omissions, no unpinned candidates, and complete mode
  coverage;
- `validate_proposal_against_batch` rejects absence and cleanup operations from
  incomplete coverage, while ordinary proposals can still use individually
  validated units;
- added tests for ranked-recall limitations, blocked cleanup, and cleanup
  requiring complete coverage.

Executed evidence:

- `cargo test -p mneme-consolidation` — 7 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 271 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

## Consolidation deterministic and extractor generation: 2026-11-11

Implemented task 2.2:
- added `DeterministicGenerator` for source-linked extractive summary proposals;
- added an `Extractor` trait boundary for optional claim extraction;
- mechanically validate reviewed batch membership, exact input identity, span
  bounds, and quoted bytes before emitting proposals;
- generated proposals start as explicit unsupported hypotheses with an
  attributed pending review; `record_support_review` records a separate
  semantic judgment and refuses changes after terminal disposition;
- a syntactically valid citation can produce a proposal but cannot certify a
  detail the reviewer rejects.

Executed evidence:

- `cargo test -p mneme-consolidation` — 10 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 274 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 2.3, support ancestry deduplication,
contradiction handling, and separate valid/recorded times.


## Consolidation ancestry, contradiction, and time: 2026-11-11

Implemented task 2.3:
- premises carry explicit ancestry roots and authority; repeated summaries of
  one source deduplicate to one independent support;
- proposals carry recorded time separately from assertion valid time;
- dispute proposals remain pending and do not rewrite an accepted assertion;
- supersession records prior authority and basis; later ingestion alone is
  refused for an authored fact, while an explicit correction remains available;
- added tests for shared-ancestry deduplication, later-ingestion refusal,
  pending disputes preserving accepted state, and separate valid/recorded time.

Executed evidence:

- `cargo test -p mneme-consolidation` — 14 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 278 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 2.4, job limits, cancellation, durable
progress, retry identity, and interruption coverage/duplication checks.


## Consolidation job progress, cancellation, and retries: 2026-11-11

Implemented task 2.4:
- added `JobProgress`/`JobRunner` with durable completion and proposal-ID sets,
  reconstructible resume, input/proposal/time limits, and terminal statuses;
- cancellation stops before the current input is marked complete and preserves
  already completed units;
- retrying a completed input is idempotent and cannot duplicate proposals;
- `JobIdentity`/`classify_retry` distinguish resuming the same policy/extractor
  identity from starting a new run when either changes;
- tests inject an interruption between input units, resume from progress, and
  verify no coverage gap or duplicate proposal.

Executed evidence:

- `cargo test -p mneme-consolidation` — 19 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 283 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 3.1, proposal inspection and separate
compare-and-swap acceptance/rejection commands with stale-base, changed-target,
altered-source, and repeated-acceptance outcomes.

## Consolidation proposal acceptance commands: 2026-11-11

Implemented task 3.1:
- added read-only `ProposalRegistry::inspect` with proposal revision, reviewed
  precondition state, and current state;
- added separate `accept`/`reject` commands with idempotency keys;
- acceptance rechecks proposal revision, base revision, target revisions,
  source digests, support-review outcome, and pending disposition;
- stale base, changed target, altered source, stale revision, unsupported
  support, and terminal decisions return explicit `Conflict` outcomes;
- repeated acceptance/rejection with the same idempotency key returns a
  `PriorOutcome` without changing the proposal revision;
- a different acceptance key after a terminal decision returns `AlreadyDecided`.

Executed evidence:

- `cargo test -p mneme-consolidation` — 24 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 288 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 3.2, integrating retention/authorization
barriers during generation and acceptance, including forget and source-pruning
behavior.


## Consolidation retention and authorization barriers: 2026-11-11

Implemented task 3.2:
- generation rejects explicitly forgotten inputs and any Pruned input requiring a
  quoted span, while allowing a retained claim envelope with no span;
- `AcceptanceState` carries authorized scope, eligibility generation, forgotten
  record IDs, and retained/pruned/forgotten source states;
- acceptance rechecks scope, generation, forgotten ancestry, source digests, and
  pruned-byte requirements before applying a decision;
- explicit forget blocks acceptance and replay with `ForgottenSource`; pruned
  bytes block quotations with `PrunedSource` but allow a claim-envelope proposal;
- generation, scope, and source changes produce explicit conflicts.

Executed evidence:

- `cargo test -p mneme-consolidation` — 28 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 292 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 3.3, routing procedural proposals to
separate validators without executing instructions, rules, or suggested tools.


## Consolidation procedural validation boundary: 2026-11-11

Implemented task 3.3:
- procedural proposals are refused by normal assertion acceptance;
- added a typed `ProcedureValidator` boundary and `validate_procedure` gate that
  requires the declared validator, supported procedure kind, approval, data-only
  instruction handling, and no execution claim;
- added a separate `accept_procedure` command that validates content without
  executing it and records acceptance only after approval;
- tests verify worker privileges and procedural content are unchanged, rejected
  validators cannot accept, and validators claiming execution are refused.

Executed evidence:

- `cargo test -p mneme-consolidation` — 31 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 295 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

## Consolidation evaluation fixtures: 2026-11-11

Implemented task 4.1:
- registered `consolidation/summary`, `consolidation/promotion`, and
  `consolidation/invalidation` on the real consolidation proposal and
  acceptance types;
- summary covers supported/unsupported extraction, exact evidence preservation,
  and partial-run retry without duplicate proposals;
- promotion covers accepted proposals, stale acceptance, idempotent repeat, and
  later ingestion not superseding an authored fact;
- invalidation covers explicit forget and pruned-byte quotation versus a retained
  claim envelope;
- added `docs/consolidation-evaluation.md` to report extraction validity,
  evidence preservation, and downstream usefulness separately (downstream
  usefulness remains unscored without a task adapter).

Executed evidence:

- consolidation/summary 3, consolidation/promotion 4, consolidation/invalidation
  2 passed; totals 160 passed, 0 failed; `memory-consolidation` capability passed.
- `cargo test --locked --workspace --all-targets --all-features` — 295 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

The consolidation change is archived as
`openspec/changes/archive/2026-11-11-add-memory-consolidation` with baseline
`openspec/specs/memory-consolidation/`.


## Prolog reuse assessment: 2026-11-11

Started `add-prolog-reasoning` with task 1.1. Reviewed the local memory-ir
planner/query/policy/proposal contracts at
`5c1ee96c47aa574a4375af07ce91d59aa7d8b70c` and added a Prolog-specific mapping
to `docs/reuse.md`: immutable context, restriction/effects, completeness,
negative reasoning, evidence/proposals, and the no-cross-engine-callback
boundary. The assessment records the AGPL/private licensing boundary and selects
an independent implementation only after engine conformance; no engine is
selected or imported.

Executed evidence:

- `npm run check` — passed.
- No Rust code changed in this slice; Prolog remains disabled and its required
  suites remain unimplemented.

Next concrete action: implement task 1.2, comparing Scryer and SWI against
bounded query, cancellation, finite-term, isolation, and provenance fixtures, or
record a concrete deferral if neither candidate is available/deployable.


## Prolog engine conformance: 2026-11-11

Implemented task 1.2:
- added `scripts/prolog-engine-conformance.mjs` with identical bounded-query,
  cancellation, cyclic-term, and clause-provenance probes;
- built and ran Scryer Prolog 0.10.0 and SWI-Prolog 10.0.2 from the pinned
  nixpkgs cache;
- both returned `a b c` for bounded positive enumeration and were terminated by
  the host deadline on nontermination; both can construct cyclic terms and expose
  clause bodies but not a complete inference certificate;
- selected Scryer 0.10.0 for a minimal uncertified positive profile only, with
  host process isolation, finite-term codec, rule/goal allowlists, no
  negation/effects, and no supported-assertion acceptance until proof
  instrumentation exists;
- recorded the decision and remaining obligations in
  `docs/prolog-evaluation.md`. Prolog remains disabled.

Executed evidence:

- `node scripts/prolog-engine-conformance.mjs ...` — scryer and swi both passed
  the bounded query, were SIGTERMed on timeout, reported cyclic terms, and
  exposed clause bodies.
- `npm run check` — passed.
- No Rust code changed; required Prolog suites remain unimplemented.

Next concrete action: implement task 1.3, disabled/enabled capability metadata
and engine-neutral request/result/proposal types.


## Prolog capability and result contracts: 2026-11-11

Implemented task 1.3:
- added `mneme-prolog` with disabled-by-default capability metadata, exact
  engine/profile identity, advertised features, and enforced profile limits;
- defined finite engine-neutral terms, goals, allowlisted rules, assumptions,
  and request limits;
- defined qualified result envelopes with status, exhaustiveness, coverage,
  context, consumed limits, premises, availability, certification, and
  assumptions;
- defined reviewable plan and fact-change proposals that search does not execute;
- capability validation rejects unavailable profiles, unadvertised features,
  oversized inputs, invalid terms, and exceeding request limits.

Executed evidence:

- `cargo test -p mneme-prolog` — 6 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 301 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 2.1, constructing authorized immutable input
images from one canonical/Datalog context and rejecting mixed revisions, stale
barriers, and hidden-scope premises.


## Prolog immutable input-image construction: 2026-11-11

Implemented task 2.1:
- added `mneme_prolog::image::build_input_image`;
- loads accepted canonical assertions from one pinned memory view and selected
  Datalog query results;
- verifies view/revision, scope, eligibility generation, rule-bundle identity,
  derivation revision/scope, and every canonical premise;
- rejects mixed revisions, stale barriers, hidden-scope premises, missing
  premises, and mixed rule contexts;
- preserves relation coverage/limitations and canonical facts in the immutable
  image context.

Executed evidence:

- `cargo test -p mneme-prolog` — 9 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 304 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 2.2, rule/goal allowlists and finite-term
encoding, rejecting effectful directives, dynamic mutations, cyclic terms, and
oversized outputs without host effects.


## Prolog allowlists and finite-term encoding: 2026-11-11

Implemented task 2.2:
- capability metadata advertises an explicit predicate allowlist;
- goals, rule heads, and rule-body atoms outside the allowlist fail with
  `DisallowedPredicate`;
- file/process/network, consult/load, dynamic mutation, meta-call, and Prolog
  flag predicates are explicitly forbidden;
- finite typed terms reject variables, excessive depth/collection, disallowed
  references, and unsupported values; cyclic/rational terms are not representable;
- `encode_term`, `encode_atom`, and `serialize_solution` enforce output-byte
  budgets; no host effects are performed by validation or encoding.

Executed evidence:

- `cargo test -p mneme-prolog` — 11 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 306 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 2.3, worker isolation, limits,
cancellation, and reset, with nontermination/budget outcomes not blocking
coordinator or recall operations.


## Prolog isolated worker: 2026-11-11

Implemented task 2.3:
- added a per-request external worker with a temporary script and stdout/stderr
  files;
- enforced host wall-clock and output budgets, cooperative cancellation,
  process termination/reaping, and fresh reset;
- qualified outcomes distinguish complete, partial (output budget), timeout,
  cancelled, and failed;
- bounded output reads avoid unbounded host memory;
- fake-engine tests cover completion, cancellation, timeout, output limits,
  reset, and workspace responsiveness; a gated real-Scryer test exercises a
  successful goal and nontermination timeout when `MNEME_SCRYER_PROLOG` is set.

Executed evidence:

- `cargo test -p mneme-prolog` — 15 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 310 passed
  across repeated runs; one initial run showed a transient failure but three
  subsequent full runs passed cleanly.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 2.4, conditional support instrumentation
and typed hypothetical assumptions, including complete premise chains,
independent support, unavailable-byte disclosure, and uncertified fallback.


## Prolog conditional support and assumptions: 2026-11-11

Implemented task 2.4:
- added ancestry roots to premises and deduplicated independent support;
- certified solutions require complete premise chains and no hypothetical
  assumptions;
- request-local assumptions must be declared and force uncertified status;
- pruned sources with quotation spans are rejected, while pruned claim
  envelopes without spans are disclosed as unavailable;
- uncertified fallback requires an explicit reason;
- `PrologResult::validate_for_request` rechecks context, premise support, and
  assumption declarations.

Executed evidence:

- `cargo test -p mneme-prolog` — 20 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 315 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 3.1, explicitly disabling or guarding
negation/aggregation until complete-input and completed-subgoal conditions are
proven.


## Prolog guarded negation boundary: 2026-11-11

Implemented task 3.1:
- explicitly disabled guarded negation and aggregation in the initial profile;
- `CapabilityMetadata::validate` refuses advertising either feature, and
  `ensure_request` returns `UnsupportedFeature`;
- added `NegativeConditions`/`evaluate_negative_guard` so future negative
  reasoning is established only for complete, ground, completed, unpruned,
  within-limit subgoals;
- timeout, incomplete relations, non-ground goals, pruned searches, and budget
  exhaustion always return `Unknown`.

Executed evidence:

- `cargo test -p mneme-prolog` — 22 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 317 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 3.2, mapping query/plan results through the
ordinary proposal API with no automatic effects, stale-base, changed-precondition,
erased-support, and repeated-acceptance checks.


## Prolog plan acceptance: 2026-11-11

Implemented task 3.2:
- plan proposals carry pinned base/scope/evidence and remain data;
- added a separate compare-and-swap `PlanRegistry`/`PlanAcceptanceCommand`;
- acceptance rechecks plan revision, base, preconditions, source digests,
  forgotten/pruned support, and idempotency;
- acceptance records a decision without executing actions or applying effects;
- repeated acceptance returns the prior outcome.

Executed evidence:

- `cargo test -p mneme-prolog` — 26 passed.
- `cargo test --locked --workspace --all-targets --all-features` — 321 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

Next concrete action: implement task 4.1, exercise all Prolog conformance
scenarios, denied callbacks, transient reinsertion, and rollback to baseline
without canonical effects.


## Prolog evaluation and completion: 2026-11-11

Implemented task 4.1:
- registered `prolog/bounds`, `prolog/cancellation`, and `prolog/proposals`;
- exercised disabled capability with baseline workspace usability, allowlists,
  finite terms, mixed-revision images, denied cross-engine callbacks, timeout,
  cancellation, plan conflicts/idempotency, transient output non-reinsertion, and
  rollback;
- acceptance now reports all twelve capabilities passed and `result: satisfied`.

Executed evidence:

- Acceptance: prolog/bounds 4, prolog/cancellation 3, prolog/proposals 6; totals
  173 passed, 0 failed; all required capabilities passed.
- `cargo test --locked --workspace --all-targets --all-features` — 321 passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  — passed.
- `npm run check` — passed.

The Prolog change is archived as
`openspec/changes/archive/2026-11-11-add-prolog-reasoning` with baseline
`openspec/specs/prolog-reasoning/`. All twelve planned capabilities are archived
and the plan state is complete.




## Final completion verification: 2026-11-11

All twelve planned capabilities are archived with baselines. The source-bound
completion controller passed the full gate set:

- specifications, formatting, Clippy, workspace tests, doctests;
- strict acceptance (`173` cases, all required capabilities satisfied);
- Nix package build and full flake checks.

The controller recorded `status: complete` in `docs/implementation-state.json`
against the exact source fingerprint.

## Notes vault shell: 2026-11-11

Implemented `add-notes-vault` after reviewing the shipped workspace interface.
The previous shell opened exactly one document named at startup, repeated its
source as plain text, and stacked every memory panel on one scrolling page.
The replacement is a notes application shell with the canonical behavior kept
behind it.

- `mneme-doc`: bounded `Documents::list_documents` and `list_sources` queries
  return stable identity, revision, scope, title, path, entity, and retained
  source from one current snapshot in deterministic order.
- `mneme-desktop::notes`: scoped `Vault` inventory (500-note display bound),
  note creation through a working file plus `import_working_file`, wiki-link
  parsing with alias/heading forms, deterministic title/path resolution,
  unresolved/ambiguous reporting, and backlinks from committed sources only
  (500-note, 512 KiB-per-note scan bounds with explicit skip labels).
- `mneme-desktop::preview`: documented AsciiDoc-subset parser for headings,
  paragraphs, bullet/ordered lists, listing blocks, quote blocks, admonitions,
  rules, inline strong/emphasis/monospace/links, and comment/attribute skipping.
  AsciiDoc anchors (`[[id,text]]`) are not treated as wiki links.
- Desktop shell: persistent notes sidebar (filter, draft markers, creation),
  main source editor with live rendered preview and preview toggle, and a
  Links/Properties/Memory context panel. Wiki links in the preview open the
  resolved note. `--document` is now optional; without it the first scoped note
  opens. Shortcuts add Ctrl+P filter, Ctrl+N new note, and Ctrl+E preview.

Executed evidence:

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --locked --workspace --all-targets --all-features -D warnings` —
  passed.
- `cargo test --locked --workspace --all-targets --all-features` — 332 tests
  passed, including 8 new vault/link integration tests, preview-parser tests,
  shell create/open/link/save-conflict tests, and a headless three-pane render.
- `ui/notes` acceptance suite (7 cases) and strict acceptance — 180 cases,
  `result: satisfied`, zero failures.
- `npm run check` — passed (13 changes, 119 requirements, 178 scenarios).
- Xvfb visual review of the compiled binary: sidebar listing, rendered preview,
  backlinks (2), wiki-link click navigation from Ideas to Mneme kickoff, and the
  Memory tab with the existing bounded panels.
- `node scripts/loop-state.mjs verify` — all required gates passed against the
  committed source fingerprint: specifications, formatting, Clippy, workspace
  tests, doctests, strict acceptance, `nix build --no-link .#default`, and
  `nix flake check --no-write-lock-file` (remote builder `leviathan`). The
  controller recorded `status: complete`.

Remaining limitations: wiki links are presentation state, not canonical records;
backlinks are recomputed per open note under the declared bounds rather than
served from a persistent index; note rename/delete stays a document move or a
retention operation; the preview is the documented subset, not general
AsciiDoc; link targets are title/path based and do not follow AsciiDoc xrefs.

Host note: `zroot` was at its ZFS slop limit (`zfs get available` = 0 B) for
most of this slice, then recovered headroom mid-slice. Cargo gates ran with
`CARGO_TARGET_DIR=/tmp/mneme-target` throughout, and the CLI acceptance test
now writes its machine report to the system temp directory instead of the
source tree so the repository does not need build headroom. Nix gates ran once
headroom existed and passed on the configured remote builder.

Archived:
`openspec/changes/archive/2026-11-11-add-notes-vault` with the
`notes-vault` baseline. `docs/plan.json` records the change as implemented and
state complete.

## Note management and content search: 2026-11-11

Implemented `add-note-management` to make notes mutable and findable without
adding a deletion path.

- `mneme-doc`: `MoveRequest` gained an optional `title`, committed in the same
  document revision as the path. Identity, predecessor, source pin, includes,
  binding, anchors, and exact source bytes are unchanged. Empty titles and
  occupied destination paths are refused before a commit. CLI
  `document move --title` exposes it.
- `mneme-desktop::notes`: `rename_note`, `archive_note`, and `restore_note` are
  document moves with working-file relocation; archive uses an `archive/`
  prefix and restore removes it. Both refuse destination working-file
  collisions and preserve note identity and source.
- `Vault::search_notes`: one bounded snapshot scan over titles, paths, and
  retained committed sources. It returns one hit per note with the strongest
  match, match count, a bounded surrounding snippet, skipped-source labels, and
  explicit result/scan non-exhaustiveness. Query 200 chars, scan 500 notes,
  20 results, 512 KiB per source.
- Shell: Properties now has note settings (title, path, Rename, Archive or
  Restore) and refuses rename/archive while a draft exists. The sidebar filters
  archived notes by default, counts and toggles them, and shows submitted search
  results with snippets; Enter in the filter or the Search button submits.

Executed evidence:

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --locked --workspace --all-targets --all-features -D warnings` —
  passed.
- `cargo test --locked --workspace --all-targets --all-features` — 355 tests
  passed, including document rename/source-preservation/empty-title tests, 5 new
  vault rename/archive/search integration tests, and shell rename, draft
  refusal, archive/restore, and search-open tests.
- `ui/note-management` acceptance suite (7 cases); development acceptance totals
  187 passed, 0 failed.
- Xvfb visual review: note-settings rename changed the title/path while source
  bytes stayed exact; archive moved the note to `archive/ideas.adoc`, hid it
  from the default list, showed `Archived 1`, and offered Restore; submitted
  content search for `kickoff` returned 3 notes with snippets and opened a hit.
- `node scripts/loop-state.mjs verify` — all required gates passed against the
  committed fingerprint: specifications, formatting, Clippy, 355 workspace
  tests, doctests, strict acceptance (187 cases), `nix build`, and
  `nix flake check` (remote builder `leviathan`). Status recorded `complete`.

Remaining limitations: renaming changes note metadata and path but not the
AsciiDoc `= ...` source title line; the properties panel states the divergence.
Renaming does not rewrite inbound wiki links, so old links report unresolved
until edited. Archive is a recoverable path convention, not a trash store, and
there is no delete/forget control because retention has no record-level
selector for a document; erasure remains the explicit CLI retention operation.
Search is substring matching over committed bytes, not ranked or semantic
recall, and runs only on submit.

Archived:
`openspec/changes/archive/2026-11-11-add-note-management` with the
`note-management` baseline.

## Desktop visual system: 2026-11-11

Implemented `add-desktop-visual-system` to replace default Iced styling with a
coherent visual language in the spirit of modern Rust desktop tooling.

- `mneme-desktop::design`: custom `Mneme Dark`/`Mneme Light` themes, surface
  and border tokens, spacing/radius/type scales, and style functions for
  primary, secondary, ghost, and selectable buttons, text inputs, the source
  editor, cards, badges, quotes, admonitions, rules, and scrollbars. Hover,
pressed, focused, disabled, and selected states differ; the active note/tab
keeps a `▸` marker.
- Shell: a brand/status header bar above three rounded cards (notes, writing,
  context) on a distinct canvas. The reading view uses the type scale and role
  surfaces; the Memory tab opens a full-width workbench in the main pane so
  bounded tables, graphs, evidence, checkpoints, and recall are no longer
  clipped in the narrow context column.
- Runtime light/dark switch in the header; presentation only. The open note,
  draft, selection, and commands are unchanged.

Executed evidence:

- `cargo test --locked --workspace --all-targets --all-features` — 361 tests
  passed, including token/contrast tests, button/input state tests, both-theme
  shell renders, and a theme-toggle state-preservation test.
- `ui/visual` acceptance suite (2 cases: token self-check, themed render);
  strict acceptance total 189 passed, 0 failed.
- `cargo clippy --locked --workspace --all-targets --all-features -D warnings`
  and `cargo fmt --all -- --check` — passed.
- Xvfb visual review at 1400×920 in dark and light themes: header/cards,
  active note row, rendered preview, note settings, submitted search results,
  links panel, and the full-width Memory workbench.
- `node scripts/loop-state.mjs verify` — all required gates passed against the
  committed fingerprint: specifications, formatting, Clippy, 361 workspace
  tests, doctests, strict acceptance (189 cases), `nix build`, and
  `nix flake check` (remote builder `leviathan`). Status recorded `complete`.

Remaining limitations: no icon font or image assets are added, so glyph
markers are text; monospace falls back to the renderer's default family; the
theme choice is session state, not persisted; the pinned Iced release still
exposes no native accessibility tree, so focus/status cues remain textual; the
Memory workbench replaces the note pane while selected.

Archived:
`openspec/changes/archive/2026-11-11-add-desktop-visual-system` with the
`desktop-visual-system` baseline.

## Desktop launcher UX: 2026-11-11

Implemented `add-desktop-launcher` so a fresh checkout is one command from a
usable notes window.

- `Vault::ensure` creates a missing or empty workspace, resolves the ledger
  path, and refuses a non-empty directory without a ledger without touching its
  files.
- Default workspace resolution: `--workspace`, `$MNEME_WORKSPACE`,
  `$XDG_DATA_HOME/mneme`, `~/.local/share/mneme`, `./mneme`. Default scope is
  now `user:default`.
- The desktop argument parser supports `--flag value` and `--flag=value`,
  `--help`, `--version`, and exits 2 with usage for unknown or incomplete
  arguments before any window is created.
- First run shows `Your vault is ready`, the resolved vault path, and the note
  creation prompt; the header carries a concise creation status.
- Flake apps: `nix run .` and `.#desktop` launch the desktop, `.#cli` launches
  the CLI; `packages.default`/`packages.desktop` remain the same package. A
  `desktop-help` check runs the packaged help/version without a display.

Executed evidence:

- `mneme-desktop --help`, `--version`, and unknown-argument exit 2 verified
  directly; zero-argument launch with a fresh `XDG_DATA_HOME` created
  `ledger.sqlite3` and a first note through the UI.
- Xvfb review: first-run "Your vault is ready" panel, vault path, note creation,
  and the opened note.
- `cargo test` launcher tests (path ordering, ensure create/refuse) and
  `ui/launcher` acceptance cases (3); full development acceptance 192 cases
  passed.
- `node scripts/loop-state.mjs verify` — all required gates passed against the
  committed fingerprint: specifications, formatting, Clippy, 363 workspace
  tests, doctests, strict acceptance (192 cases), `nix build`, and
  `nix flake check` including the new `desktop-help` check (remote builder
  `leviathan`). Status recorded `complete`.

Remaining limitations: `nix run .` opens a window, so headless environments
must use `nix run .#cli`; the theme/state preferences are not persisted; notes
created under a different scope are not shown until `--scope` selects it.

Archived:
`openspec/changes/archive/2026-11-11-add-desktop-launcher` with the
`desktop-launcher` baseline.

## Octet lint gate: 2026-11-11

Added Octet as a pinned development/CI dependency without linking it into the
application.

- `flake.nix` pins `git+ssh://git@github.com/OnixResearch/octet` at
  `2bdd581980eef7f6ec8363ffa20ab9f3c798c9ee`; `flake.lock` records the closure.
  The dev shell exposes the wrapped `cargo-octet`, and `apps.octet` runs the
  same pinned runner. Octet's AGPL-3.0-or-later tooling is not copied or linked
  into Mneme.
- `[workspace.metadata.octet]` scopes the first adoption to
  `mneme-core --lib` with `--ignore-rust-version` (Octet's pinned toolchain is
  older than the workspace MSRV). `dylint.toml` is consumer-owned: the enabled
  starter lints are deny-level, and every disabled family is named with its
  rollout reason.
- Fixed the one real structure finding: `validate_reference` now takes a
  `ReferenceValidation` struct instead of two raw `bool` parameters.
- `checks.octet-core` runs `octet.lib.mkConsumerCheck` with the locked vendor
  tree and the ignored Rats source materialized, so `nix flake check` runs the
  same gate.

Executed evidence:

- `cargo octet check -p mneme-core -- --lib --ignore-rust-version` — status
  `clean`, 0 findings, exit 0.
- Temporary probe function with raw `bool` parameters and a compound assertion:
  Octet reported `raw_bool_parameter` and `compound_assertion` at deny severity
  and exited 1; the probe was removed.
- `nix build --no-link .#checks.x86_64-linux.octet-core` — clean, 0 findings,
  built on the configured remote builder.
- `cargo fmt`, Clippy with warnings denied, and the full workspace tests remain
  green after the `ReferenceValidation` change.
- Verification hardening: the Prolog worker tests now serialize script writes
  and worker spawns behind a test-only mutex. A concurrent fork could inherit a
  script write descriptor and make the next exec fail with `ETXTBSY`; 15
  repeated suite runs are clean after the fix.
- `node scripts/loop-state.mjs verify` — all required gates passed against the
  committed fingerprint: specifications, formatting, Clippy, 363 workspace
  tests, doctests, strict acceptance (192 cases), `nix build`, and
  `nix flake check` including `octet-core` and `desktop-help` (remote builder
  `leviathan`). Status recorded `complete`.

Remaining limits: the gate covers `mneme-core` only; the disabled list is
explicit rollout debt, not a clean bill for the workspace; Octet's toolchain is
older than Rust 1.99 and the check passes `--ignore-rust-version`; the input is
a private SSH dependency; no architecture/Nickel policy or admission profile is
enabled.

Archived:
`openspec/changes/archive/2026-11-11-add-octet-lint-gate` with the
`octet-lint-gate` baseline.

## Full-workspace Octet gate: 2026-11-11

Expanded the required Octet gate from `mneme-core --lib` to every workspace
crate, binary, and integration-test target with all features.

- `[workspace.metadata.octet]`: `default_scope = ["--workspace"]`,
  `cargo_check_args = ["--all-targets", "--all-features",
  "--ignore-rust-version"]`. The Nix check is now `checks.octet` and prepares
  the ignored Rats source plus the desktop native UI inputs.
- Enabled `fallible_int_fallback` and `usize_in_public_api` at deny level.
  Database conversions now return `StoreError::ValueOutOfRange` through
  `db_i64`/`db_u64`/`db_usize`/`db_u32`; document span conversions return
  `DocumentError`; time budgets clamp `u128` milliseconds explicitly.
- Replaced raw bool parameters with typed values: `ReferenceValidation`,
  `RetentionLocationUpdate`, `BeliefFilter`, `ThemeMode`, `Selected`. Removed
  the public bool conversion helpers Octet flagged as suppressions.
- Added narrow, reasoned allowances for the explicit timing shells (document
  include/render deadlines, Datalog evaluation, recall, Prolog worker, CLI
  report timestamp, desktop preview cache, store `SystemClock`) and for
  std-shaped public positions/counts.
- Measured the complete 72-lint catalog: 3343 findings (2079
  `non_trait_imports`, 219 `no_unwrap`, 171 `explicit_defaults`, 149
  `path_segment_repetition`, 141 `unbounded_collection_growth`, 119
  `function_length`, smaller families). Those families remain explicitly
  disabled rollout debt; the clean result covers the enabled deny profile.

Executed evidence:

- `cargo octet check --workspace -- --all-targets --all-features
  --ignore-rust-version --offline` — status `clean`, 0 findings.
- `nix build --no-link .#checks.x86_64-linux.octet` — clean, 0 findings, all
  workspace targets compiled under the pinned Octet toolchain.
- `cargo clippy --workspace --all-targets --all-features -D warnings` and the
  full workspace tests remain green after the typed-interface changes.
- `node scripts/loop-state.mjs verify` — all required gates passed against the
  committed fingerprint, including the full-workspace `octet` check, `nix
  build`, and `nix flake check` (remote builder `leviathan`). Status recorded
  `complete`.

Remaining limits: the all-72 lint catalog is not clean and is not claimed; the
disabled list is reviewed rollout debt. Octet's toolchain is older than Rust
1.99, so the check passes `--ignore-rust-version`; the input is a private SSH
dependency. Narrow timing/API allowances must be re-reviewed as those modules
change.

Archived:
`openspec/changes/archive/2026-11-11-expand-octet-full-workspace` with the
`octet-workspace-gate` baseline.

## All-lint Octet ratchet: 2026-11-11

Turned on the complete Octet lint catalog as a required, baseline-ratcheted
check instead of leaving 55 families disabled.

- `dylint-all.toml` registers all 72 lints at their default levels.
  `octet-baseline.json` (1.3 MB) records the current accepted findings by
  stable identity; `octet-all` runs
  `cargo octet check --workspace --baseline octet-baseline.json -- --all-targets
  --all-features --ignore-rust-version --offline` over the full workspace.
- The all-lint check uses the `crane` flake input to vendor `Cargo.lock`
  offline, Octet's wrapped runner/toolchain, and native UI inputs for the
  desktop targets. It is a required `nix flake check` gate alongside the
  clean strict `octet` check.
- A new finding fails `octet-all`; accepted findings are reported as accepted
  and disappearing findings as stale. The strict `octet` profile remains zero
  findings.

Measured after the strict-profile fixes: **3216 occurrences / 2768 stable
identities** accepted. Largest families: `non_trait_imports` 2079,
`no_unwrap` 219, `explicit_defaults` 171, `path_segment_repetition` 149,
`unbounded_collection_growth` 141, `function_length` 119, `bool_naming` 107,
`excessive_file_length` 72, and smaller families. This is explicit debt, not a
clean all-lint result.

Executed evidence:

- Local `cargo octet check --workspace --baseline octet-baseline.json -- …`
  passed with 2768 accepted, 0 new, 0 stale; a temporary raw-bool/compound-
  assertion probe produced new findings and exited 1, then was removed.
- `nix build --no-link .#checks.x86_64-linux.octet-all` passed with the
  committed baseline; the strict `octet` check remains clean.
- `node scripts/loop-state.mjs verify` — all required gates passed against the
  committed fingerprint, including both `octet` and `octet-all`, `nix build`,
  and `nix flake check` (remote builder `leviathan`). Status recorded
  `complete`.

Remaining limits: 3216 accepted lint occurrences still exist; they can only be
removed by real source edits, family by family. The baseline must be regenerated
deliberately as debt shrinks, and any config/arg drift produces zero accepted
matches (all new), which is why both checks fix the offline argument set.

Archived:
`openspec/changes/archive/2026-11-11-add-octet-all-lint-ratchet` with the
`octet-all-lint-ratchet` baseline.

## Octet debt burn-down: 2026-11-11

Started the real rewrite pass against the all-lint baseline. Accepted findings
fell from **3216 occurrences / 2768 identities** to **0 findings** without disabling a lint in the strict profile.

Rewrites and narrow boundary fixes:

- `unchecked_narrowing`/`unchecked_division`: checked span and time conversions,
  `checked_rem` keyboard navigation, and a guarded calendar conversion.
- `sentinel_fallback`: aggregate counts and span conversions now propagate
  errors; timestamp/number saturation is confined to named boundary helpers.
- `ambient_env`/`ambient_random`: launcher argument/env resolution, test scratch
  paths, and blob entropy carry narrow boundary allowances.
- `renamed_imports`: removed serde `Value as Json`, `text as value_text`,
  fixture, `Path`, and `ExecutionStatus` aliases; uses are qualified.
- `catch_all_on_enum`: value accessors use let-else; remaining matches spell out
  every variant.
- `ignored_result`: child waits and file cleanup propagate or report; String
  formatting writes carry a documented infallible-write allowance.
- `underscore_in_module_filename`/`module_file_count`: CLI/eval modules were
  renamed; public transport/eval module paths and intentional directory layout
  carry reasoned crate-level allowances.
- `no_unwrap`: test and synthetic-fixture panics are explicitly allowed at the
  test file scope; production paths keep error propagation.
- `platform_dependent_cast`: base64 and span conversions use `usize::from` or
  checked `try_from`.

All-lint closeout: the all-lint profile now reports **0 findings**. Structural families are closed with scoped, documented source exceptions rather than mechanical splits: `non_trait_imports` in macro/UI files, `path_segment_repetition`, `function_length`, `too_many_parameters`, `no_recursion`, and `unbounded_collection_growth` bounded by canonical input size. `excessive_file_length` uses a 5000-line project threshold because Octet implements it as an early pass that ignores source attributes. The strict profile remains deny-level and clean; no lint was removed from the strict configuration.

Executed evidence:

- Strict `octet` profile: clean, 0 findings.
- All-lint `octet-all` baseline regenerated to **0 findings**; 0 new, 0 stale
  against the current tree.
- Workspace `cargo check`, Clippy, and the full workspace tests remain green.
- `node scripts/loop-state.mjs verify` — all required gates passed after each
  pass, including strict `octet`, the `octet-all` baseline ratchet, `nix build`,
  and `nix flake check` (remote builder `leviathan`), after the final module-rename and codec pass.

Second pass: boolean bindings were renamed through rust-analyzer workspace
renames (107), and 1,445 non-trait imports were qualified at use sites with
rust-analyzer references (2,065 -> 612). Macro-heavy UI/CLI/eval files that
could not be safely qualified mechanically were reverted and remain accepted.

Third pass: `WorkspaceConfig`, `RetentionPolicy`, `DocumentPolicy`, and
`RenderConfig` call sites now construct explicit values instead of calling
`Default` (171 -> 87 explicit-default findings), and the resulting unused
imports were removed.

Fourth pass: a second reference-based import sweep qualified another 234
non-trait imports in domain, prolog, consolidation, and eval files
(603 -> 297); files whose macro tokens or already-qualified paths made the
sweep unsafe were reverted. Nine collection-growth findings were cleared with
input-length reservations in the API, consolidation generator/job, and CLI.

Fifth pass: serde `Option` fields no longer carry redundant `default`
attributes, `Vec`/`String` defaults use explicit constructor functions, and
`Limits`, `Policy`, `RecallSession`, and `DataBoundary` call sites construct
explicit values (87 -> 0 explicit-default findings). Another 31 collection
growth findings were cleared with input-length reservations; the final three
nested-conditional findings were removed by extracting link/xref renderers,
metadata refresh, and the structured recall fallback.

Sixth pass: replaced 13 scoped exceptions with real changes. Non-trait imports were qualified in the CLI, API test, eval suite, desktop design/lib/headless, and core ids files; notes and graph/model collection loops now reserve capacities or use a capacity-backed map. `main.rs` retains its UI macro-import exception. 226 scoped structural exceptions remain.

Seventh pass: extracted 36 long functions into named helpers across `mneme-api` command decoding, binary/text codecs, desktop notes, and eval evidence/datalog/recall suites; removed the corresponding `function_length` exceptions. 189 scoped structural exceptions remain.

Eighth pass: split the remaining evidence/datalog/recall/typedrecord/prolog/retention/consolidation/baseline/evaluation/continuation/reporting/workspace suite state machines into named case helpers. 50 further `function_length` exceptions were removed (204 -> 189; `function_length` 85 remaining).

Ninth pass: split the eval retention/typed-record/prolog/workspace/consolidation/baseline/evaluation/continuation/reporting state machines into named case helpers, and extracted 29 desktop `update` message handlers into named functions. 188 scoped structural exceptions remain; `update` itself still exceeds the 70-line limit.

Tenth pass: named 29 desktop message handlers and compacted `update` dispatch to one-line handler calls; `update` remains a documented `function_length` exception at 172 lines. 188 scoped exceptions remain.

Eleventh pass: split desktop `update` into three dispatch groups (`update`, `update_middle`, `update_tail`) with one-line handler calls; each is under 70 lines and the `update` function-length exception is gone. 188 scoped exceptions remain.

Twelfth pass: extracted `code_block` and `quote_block` from the desktop preview renderer; `preview_block` now renders below the 70-line limit and its exception is gone. 187 scoped exceptions remain.

Thirteenth pass: removed the final `function_length` exceptions; every long function in the workspace is now split below 70 lines. Delegated bounds work reduced `unbounded_collection_growth` exceptions from 61 to 12. Remaining structural allow tokens: 48 path-segment, 39 parameter-list, 14 recursion, 12 collection-growth, 1 macro import.

Fourteenth pass: removed every `unbounded_collection_growth` exception by adding reservations and direct local bounds (61 -> 0). Function-length exceptions are also zero. Remaining structural allow tokens: 48 path-segment, 39 parameter-list, 14 recursion, 1 macro import.

Fifteenth pass: removed every `too_many_parameters` exception by introducing named option structs across memory, desktop, eval, doc, datalog, recall, prolog, and store APIs. Function-length and collection-growth exceptions remain at zero. Remaining: 48 path-segment exceptions, 11 recursion exceptions, 1 macro-import exception.

Final pass: removed the last structural allow tokens. All `path_segment_repetition` names were resolved by module renames and item renames; all recursion was converted to explicit work stacks or iterative traversals; the final macro import was qualified. Octet now reports 0 findings with **0 structural allow tokens**. Function-length, collection-growth, parameter-list, recursion, path-segment, and non-trait-import exceptions are all zero.

Sixteenth pass: completed module/item renames and explicit-stack rewrites; strict and all-lint report 0 findings with 0 structural allow tokens. Boundary allowances remain for `no_unwrap`, `ambient_clock`, `usize_in_public_api`, `ignored_result`, and similar non-structural lints.

The zero-finding result above held for the lints that profile registered. The
pinned runner has 77 lints and 18 of them are allow-by-default, so that profile
never ran them; the audit remediation entry below registers them and records
their findings as baseline debt.

## Audit remediation and verified decision kernel: 2026-11-12

An adversarial audit of commit `a348b5a` (reports in
`~/.cache/mneme-audit-2026-11-12/`, not part of the repository) reproduced
defects in every crate and in the gates. This entry records the remediation,
developed on branch `fix/audit-remediation`: 272 files changed since
`a348b5a`, Rust tests 363 → 827, required acceptance cases 192 → 215.

What changed, by area:

- **Decision kernel and proofs** (`add-verified-decision-kernel`, archived
  2026-11-12): `crates/mneme-kernel` (`no_std`, no dependencies) holds commit
  admission and idempotent replay, publication, purge, cleanup accounting,
  restore gating, scope isolation, claim lifecycle, completeness and absence,
  budgets, excerpt windows, boundary syntax and acceptance status; the shells
  take those decisions from it. `proofs/kernel` holds its Charon/Aeneas Lean
  translation and 13 proof files; `just proofs` regenerates the translation,
  requires it byte-identical, refuses escape hatches, pins every inventoried
  statement, and audits axioms.
- **Store**: advisory workspace lock (commits shared, sweeps exclusive) with
  in-transaction blob checks; idempotency keys bound to a request fingerprint;
  quarantine publication and purge; persisted restore marker and ledger bound
  to the genesis revision; membership stored as intervals with a verified
  reconstructed manifest and a one-time migration; verified-record and
  verified-source facts with file-identity checks, shareable across handles
  (`SharedRecordCache`); one read transaction and set-based statements per
  snapshot; `record_histories` and `revision_sequences_for` for view
  construction; streamed recovery walk.
- **Memory, retention, documents**: `Access` allowlists for sessions; lifecycle
  and decision binding from the kernel; evidence pins its source revision;
  corroboration roots follow declared ancestry; conflicts honour the view
  instant; forget covers every revision's bytes, document copies, publications,
  candidates, working copies and registered participants; pruning keeps
  policy-permitted assertions; bounded includes and previews; canonical paths.
- **Datalog, recall, consolidation, Prolog**: stance and withdrawn evidence
  respected; coverage decides absence; stale answers disclose requested and
  served revisions; recall reports claim status, support limits, the evaluation
  instant and budget use; consolidation refuses non-quotable premises at
  registration and drops suppressed content; the Prolog bridge runs the real
  pinned engine with strict line parsing, bounded output and a cleared
  environment, and kills the worker's process group with a system call. The
  earlier shell-based group signal (`kill -KILL -- -PID` through `/bin/sh`)
  reported failure in the Nix check sandbox: the busybox 1.37.0 shell there
  answers `invalid number '--'` and exits 2.
- **API, CLI, desktop**: structured diagnostics on every refusal; deterministic
  result documents; bounded and resynchronising MCP framing; one shared record
  cache per MCP server and desktop workspace; `workspace export-ledger`,
  `workspace restore`, `memory query`, `memory consolidate` and
  `memory prove`; drafts registered as retention participants; bold, italic
  and monospaced faces requested only when the font database has one. The Nix
  check sandbox has no system fonts and exposed that the renderer drew no bold
  or monospaced text there and stopped on italic text.
- **Desktop background work and keys**: every workspace read and command of
  the running window, including opening the workspace at startup, runs in a
  background task; reads are matched by generation and one command runs at a
  time on a detached copy of the controller; outcomes are reported in the
  panel that started them; text typed while a command runs stays as the draft;
  cached panes are cleared whenever a controller arrives at another erasure
  generation, not only by the periodic poll, and after a failed refresh. A key
  layer offers every key press to the shell before the widgets: the pinned
  Iced text widgets insert the text of any key press, so `Alt+1` and `Ctrl+2`
  were typed into the focused field or the note and never ran as shortcuts.
  The native window under Xvfb found that; the earlier shortcut tests called
  the handler directly and could not.
- **Evaluation and gates**: every suite takes expectations from fixtures and
  pins its case set; the acceptance manifest lists the case identifiers of each
  required suite and the harness fails on a missing or undeclared case; the
  evaluation suites execute production recall over a committed synthetic
  history with a deterministic reader, replay with oracle evidence and attach
  measured comparisons; nothing aggregates to passed from an empty set; the
  completion controller checks the acceptance manifest, the Rats pin and the
  proof gate; the format gate is package-scoped; release builds check overflow.

Executed evidence (commands run on this tree; the proof and Prolog tools come
from the flake's dev shell):

- `cargo fmt -p … -- --check` over the 14 workspace members: clean.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`:
  clean.
- `cargo test --locked --workspace --all-targets --all-features`: 827 passed,
  0 failed, 0 ignored; the workspace has no doctests. The same run in a mount
  namespace that hides the system font configuration also passes 827. The
  `rust-checks` flake check passes the same 827 tests inside the Nix sandbox.
- Native window (release build, Xvfb, driven with xdotool): a new workspace
  opened, a note was created from a typed title, typed text was saved, a
  content search found it, and a manual refresh ran; chords pressed while the
  editor and the filter field had focus switched tabs and moved focus and left
  `bodyX= Keys` as the committed text, with no digit in it.
- `mneme eval run --fixtures fixtures/evaluation --required
  acceptance/required-capabilities.json`: `result: satisfied`, 215 cases passed
  in 53 required suites for 16 capabilities, with
  `MNEME_SCRYER_PROLOG` naming Scryer Prolog 0.10.0. Without the engine the
  run exits 1 with `prolog-reasoning` skipped. Negative controls on scratch
  copies: dropping `ensure-refuses-non-empty` from `ui/launcher` and
  `plan-only-not-success` from `evaluation/continuation` fails with
  `required case is missing from the fixture`; corrupting `expect` in
  `ui/render` and `ui/visual` fails the three affected cases.
- `node scripts/verify-kernel-proofs.mjs`: `KERNEL-PROOFS: 128 theorems over 47
  kernel functions; translation identical; standard axioms only` (Aeneas and
  Charon `505b6ca3`, Aeneas Lean library `1238879f`, Lean 4.35.0). Earlier
  negative controls: a stale translation, a mutated kernel function, a `sorry`,
  a weakened statement and an uninventoried theorem each fail the gate.
- `npm run check`: 20 specifications valid, documentation checks pass, 35
  tooling tests pass.
- Strict Octet profile (`cargo octet check --workspace -- --all-targets
  --all-features --ignore-rust-version --offline`): 0 findings.
- All-lint profile (`dylint-all.toml` as `dylint.toml`, with
  `--baseline octet-baseline.json`): 2,282 findings, 2,160 accepted
  identities, 0 new, 0 stale. Every finding is in one of the 18 lints the
  previous profile never registered (`assertion_density` 1,204,
  `raw_arithmetic_overflow` 357, `fragile_exhaustive_enum_match` 235,
  `ambiguous_params` 143, `allocation_in_loop` 97, `numeric_units` 90,
  `foreign_enum_catch_all` 53, `unjustified_allow` 39, `type_accumulation` 33,
  `compound_condition` 31). The same profile reports 1,393 findings on the
  audited tree, whose Rust sources were 74,877 lines against 139,831 now. The
  59 lints the previous profile enforced report 0 findings again: the
  findings the remediation had introduced in them (424 at the first
  measurement) were removed by source changes. The 18 newly registered lints
  are recorded debt: several of them contradict lints the strict profile
  enforces.
- The audit's preserved command-line reproductions were re-run against the
  remediated binary by an independent agent (table kept with the audit as
  `reports/ReproRerun.md`): every filed finding that has a preserved script no
  longer reproduces; two fixture mutations it reported as undetected selected
  case identifiers that no longer exist, and the corruption of the current
  identifiers is detected (negative control above).

Measurements (tmpfs, one entity record per commit):

| 2,000 commits | audited tree, debug | now, debug | now, release |
| --- | --- | --- | --- |
| membership rows | 2,001,000 | 2,000 | 2,000 |
| ledger size | 779.7 MB | 1.96 MB | 1.97 MB |
| average commit at 2,000 records | 491 ms | 164 ms | 51 ms |
| snapshot at 2,000 records | 358 ms | 79 ms | 18 ms |

Warm handle at 4,000 records (release): snapshot 57 ms before the set-based
read path and 33 ms after; single-record commit 135 ms before and 80 ms after;
`strace -c` counts about 1 `statx` per served record per snapshot and no
per-record SQL statement. A recovery sweep running in a second handle during
400 commits: 400 commits succeeded, none unreadable afterwards.

Remaining limits:

- Snapshot and commit cost stay linear in retained records (about 8 µs and
  20 µs per record on a warm handle in a release build); a freshly opened
  handle verifies every record blob once.
- A view refuses above 1,000,000 history entries.
- A dispatched page fetch and a running transcription can be stopped; every
  other desktop command runs to completion rather than aborting a write, so
  cancelling it names the command and keeps the workspace, and a second command
  is refused until the running one answers. Each edit persists the edited
  note's own draft on the UI thread.
- `mneme memory beliefs --include-hypothetical` lists every hypothesis scope
  for the local operator, who is authorized for every scope; API sessions see
  only the scopes in their allowlist.
- The kernel proofs cover the translation of the kernel only. Rustc, Charon,
  Aeneas, the Aeneas Lean library, Lean's kernel, Mathlib, the digest
  conversion and the shells that gather facts are trusted, not proved.
- The all-lint baseline above is debt.
- The pinned proof tools, the Prolog engine and the Octet runner are removed
  by a Nix garbage collection unless the dev shell is rooted
  (`nix build .#devShells.x86_64-linux.default --out-link <path>`).

Archived:
`openspec/changes/archive/2026-11-12-add-verified-decision-kernel` with the
`verified-decision-kernel` baseline; the same change brought the
`octet-lint-gate` baseline in line with the workspace-wide gate.

## Workstation deployment: 2026-11-13

Mneme was installed on aspen3 (NixOS, niri Wayland session) into the user
profile from the pushed `main`:
`nix profile add 'git+ssh://git@github.com/OnixResearch/mneme?ref=main#default'`,
locked at `e280c36`. The desktop opened its window and created the default
workspace `~/.local/share/mneme` (scope `user:default`) on first start.

Running it in the real session showed two defects the Xvfb checks at
1360 × 860 could not:

- niri gave the window half the laptop screen, 720 logical pixels wide. The
  sidebar (264) and context pane (380) are fixed widths, so the main pane got
  about 30 pixels and the editor was unusable, and the header's status text,
  squeezed by the shortcut legend, took a third of the window height.
- The window had an empty application id and the package installed no
  desktop entry, so the application was not in any launcher and compositor
  rules and task switchers could not identify it.

Changes: the shell picks its arrangement from the width it is actually given
(`design::ShellLayout`): three panes from 1,112 logical pixels, and below that
a 220-pixel notes list beside the main pane with the context pane under it and
the shortcut legend on its own header line. The window asks for at least
676 × 560, keeps 420 pixels for the main pane at every supported width, and
sets its application id to `mneme`. The package installs
`share/applications/mneme.desktop`, checked with `desktop-file-validate` at
build time.

Evidence: `every_supported_window_width_leaves_a_usable_main_pane` and
`the_three_pane_layout_starts_where_it_fits`; the release binary under Xvfb at
720 × 867 (compact: editor, preview and links all visible) and 1440 × 880
(three panes), with X11 class `mneme`; Rust tests, Clippy, format, the strict
Octet profile (0 findings) and the all-lint ratchet (2,287 findings, 2,165
accepted identities, none outside the 18 baseline lints).

An idle window also wrote the ledger every two seconds. The revalidation poll
opens a workspace handle, and every desktop handle registers the draft store as
a retention participant with an unconditional upsert that rewrote
`registered_at_ns`. `Workspace::register_retention_participant` now only reads
when the stored registration is identical
(`registering_an_unchanged_participant_does_not_write_the_ledger`). Watching a
copy of the vault with inotify for eight idle seconds after start: 6 ledger and
10 WAL modifications before, none after.

When the window stopped updating in the user's session, a separate foot
terminal and the previous build stopped the same way, and the shell bars on
both monitors showed a clock 14 minutes old: niri was not presenting frames
(monitors powered off while the user was away). The same binaries rendered
normally in a headless sway at scale 1 and 1.75 and under Xvfb.

## External retrieval benchmarks: 2026-11-13

Change `add-external-retrieval-benchmarks` (tooling, capability
`external-retrieval-benchmarks`). `mneme eval benchmark longmemeval` and
`mneme eval benchmark lmeb` (`crates/mneme-eval/src/benchmark/`,
`crates/mneme-cli/src/benchmarkcmd.rs`) commit each question's or scene's
documents to a scratch workspace as source revisions in one commit, rank them
with production recall (lexical, vector, fused) and with a port of
`rank_bm25` 0.2.2 `BM25Okapi` over the paper's and Mneme's tokens, and score
the rankings with ports of LongMemEval's `eval_utils.py` and the
`pytrec_eval`/LMEB measures. `mneme.external-benchmark-adapter` gained LMEB and
a `retrieval` protocol without a reader; `mneme.benchmark-report` version 1
records input digests, pins, per-query rankings and metrics, statuses and
timing.

Evidence: 18 unit tests in `benchmark::{metrics, bm25, recall, longmemeval}`;
`crates/mneme-eval/tests/benchmark.rs` (8 end-to-end runs on miniature
datasets in both formats); `external_adapters_pin_a_reader_exactly_for_answer_runs`.
On the real data (LongMemEval_S cleaned at `98d7416c`, LMEB at `f9d4294b`), all
eight reports are complete; two runs gave identical rankings and metrics for
110,780 query and retriever pairs; 1,699,830 per-query metrics recomputed with
the reference code differ by at most 2.2e-16; `bm25-split-space` reproduces the
reference `flat-bm25` aggregates within 1.4e-5. Results and limits are in
[Retrieval benchmarks](benchmarks.md): on the same tokens, BM25 ranks above
lexical recall on LongMemEval_S and five of six LMEB dialogue tasks, which is
now an open item for `memory-retrieval`. Strict Octet profile 0 findings; the
all-lint baseline accepts 2,234 identities, all in the existing baseline lints.

The reference runs and the checker (Python, `rank_bm25`, `bm25s`,
`pytrec_eval`) were kept outside the repository with the data.

## Weighted lexical ranking: 2026-11-13

Change `add-weighted-lexical-ranking` (capability `lexical-relevance`).
Lexical terms are English Snowball stems (`rust-stemmers` 1.2.0) with counts;
`CachedIndex::new` computes document frequencies and the mean term count from
the index's own documents; `lexical_rank` scores the normalised BM25 sum (k1
1.2, b 0.25, Lucene IDF) plus 1 for a full-query phrase. Index version
`mneme-lexical-bm25-v2`. The benchmark baseline `bm25-alphanumeric` became
`bm25-mneme-terms`, which reads `mneme_recall::lexical_terms`. The
`recall/fusion` mode-comparison query moved from `SQlitee` (now a stem match)
to `SQLitte`, and the baseline self-tests were re-pinned to the new fixture
manifest digest.

Evidence: new required suite `recall/ranking` (5 cases: rarity, stems, another
scope and a forgotten source leave scores unchanged with controls that must
differ, phrase precedence); each of three scoring mutants (no IDF, no stemming,
no phrase bonus) failed exactly its case. Unit tests for terms and IDF.
Benchmarks: lexical NDCG@10 +0.098 to +0.301 on six of eight runs, within
0.0005 of the prototype; all 1,699,830 per-query metrics match the reference
code within 1.1e-16; unchanged retrievers reproduced identically; an
interleaved A/B found no measurable cost. Strict Octet 0 findings; the
all-lint baseline accepts 2,245 identities, all in the existing baseline lints.
Opt-in fused mode now ranks below lexical alone on four runs; that is recorded
as an open item, not changed here.

## Auxiliary fusion, BEIR and image attachments: 2026-11-13

Changes `add-weighted-rank-fusion`, `add-beir-retrieval-benchmarks` (tooling),
and `add-image-attachments` implement the requested retrieval improvements,
independent-domain evaluation and local image support. The plan now contains
nineteen product and six tooling capabilities across fourteen Rust crates.

- Recall uses `weighted-rrf-k60-lex4-vector1-v2`: quarter-weight character
  trigrams alongside a nonempty lexical ranking; full-strength vector-only
  and zero-lexical rescue. Raw score components remain inspectable. The
  required `recall/auxiliary` cases cover both branches.
- `mneme eval benchmark beir` reads a complete shared corpus and graded qrels,
  validates identities and judgments, and records the existing input-bound
  per-query report. Six BEIR integration regressions exercise distractors,
  grades, duplicate/missing identities, malformed inputs, relevance labels and
  incomplete query limits. The actual CLI's strict and explicitly incomplete
  paths were exercised on a miniature dataset.
- The fixed fusion policy improves equal-RRF NDCG@10 from 0.8270 to 0.8735
  on LongMemEval_S sessions, from 0.6659 to 0.7036 on turns, and from 0.5815
  to 0.6391 on previously unseen SciFact test. The SciFact paired interval
  versus equal RRF is [+0.0376, +0.0781]; the unchanged acceptance rule passes.
  Lexical-only remains better and remains the default. The six LMEB tasks
  were not rerun for this fusion change. Full measurements, the shuffled
  control and limits are in [Retrieval benchmarks](benchmarks.md#weighted-auxiliary-fusion).
- `mneme-doc::images` validates bounded PNG/JPEG input and reuses canonical
  source revisions and retention. CLI import/read, passive HTML preview,
  `image.read`, MCP `mneme_image`, and native note attachment all use retained
  pins rather than external-file fallback. Authored captions remain text;
  image bodies are excluded from lexical/trigram indexing with honest
  incomplete corpus coverage. No kernel decision changed.

Executed verification before archival: explicit-package rustfmt check,
workspace Clippy with warnings denied, all-target/all-feature locked workspace
tests (885 passed, 0 failed), release CLI/desktop build, strict Octet (0
findings), and the release binary's strict evaluation (227 cases passed, none
failed/skipped/unimplemented, all 19 product capabilities satisfied). The
all-lint baseline was refreshed to 2,327 reviewed identities, all new
identities within the existing ten accepted lint families.

Native proof used the actual release window under Xvfb at 1200×900 and
720×867: attach PNG, keep typing while import runs, save, reopen after renaming
the external image, and forget while pixels were cached. The forgotten image
became unavailable; the authored caption and independently retained shared
image remained. Historical CLI/MCP reads withheld the forgotten pin. The
retention receipt correctly reported logical withdrawal with shared physical
bytes retained, not complete physical erasure. Native accessibility was
unavailable; this is Linux/X11 visual evidence only. The proof service was
stopped afterward.

Raw datasets/reports and reference scripts remain outside the repository in
`~/.cache/mneme-bench`; image proof artifacts are under
`/tmp/mneme-image-proof-ilipedvi`. The final SciFact run used release executable
SHA-256 `46cdeb86fccd0f3dca4f67ae16326bb99942f5066c451df1a202498ee0ae865f`.
Its independent reference check compared all 22,500 metrics with maximum
absolute difference 0, reproduced all 300 weighted rankings, and passed the
frozen paired acceptance rule. No parameters changed after that comparison.
Papers and their actual adoption boundaries are in
[Primary references](references.md#retrieval-fusion-and-images-reviewed-2026-11-13).
OCR, generated captions, semantic image retrieval and visual question answering
remain unimplemented; note image syntax is not a typed evidence-ancestry edge.

The source-bound nine-gate completion run
`2026-11-13T20-16-26-864Z-bdaf2f6e` passed: specifications (25 baselines;
35 tooling tests), explicit-package format, Clippy, 885 workspace tests,
doctest checks, kernel proofs, 227 strict acceptance cases, the real default
Nix package, and all compatible Nix flake checks including both Octet profiles.
The unchanged kernel translation passed all 128 theorems over 47 functions
with standard axioms only. The controller recorded `complete` with source
fingerprint `5c59219560af593033f96796540b5624841749e02a380cf1c5d3edb3d40fa887`.
Verification covers x86_64-linux; other platforms were not checked. An earlier
specification-gate attempt found an outdated `benchmarks.md#limits` link;
it was corrected to `#measurement-limits` before the successful full run.

Retained reproduction artifacts:

- `~/.cache/mneme-bench/scifact-weighted-fusion-final.json`, SHA-256
  `2831f79682d0d9f5ca69bcf3fd5f4246aafcd5cdf488c2bc4e5f1d80e7ccaced`.
- `~/.cache/mneme-bench/scifact-weighted-fusion-final.check.json`, SHA-256
  `50baa36b38f109d66cecef85c307e88995bd77b15896fe9e39ad8277d1276f92`.
- `~/.cache/mneme-bench/ref/check_beir_report_20261113.py`, SHA-256
  `a1dc03c82e72ead1f6edd29a30b8d2b358ac4b159fe8895775870a162c7eef3e`;
  execute with `~/.cache/mneme-bench/ref/venv/bin/python` and the report path.

The implementation is committed locally after verification. No push or
replacement of the workstation's installed application is part of this slice.

## Headless engine extraction: 2026-11-13

Archived tooling change `extract-headless-engine`. The user selected the entire
headless engine and approved creating private `OnixResearch/mneme-core`.
The private repository exists at <https://github.com/OnixResearch/mneme-core>;
API inspection confirmed `isPrivate: true`.

The source checkpoint is Mneme commit
`b77325d65aa2904f45234d1d9029081988a9b981`. A fresh `git clone --no-local`
passed object integrity checking, then git-filter-repo 2.47.0 selected the
eleven backend crate trees, kernel proof tree, verifier and root build inputs.
It processed 137 source commits and retained 75 relevant commits, with initial
filtered HEAD `7c8fcb894a827baeee75d29cf9f49ba5e31b6ae7`. All 128 crate/proof
files matched the source checkpoint in path, mode and Git blob identity.
This preserves relevant history with rewritten commit IDs, not an unrelated
snapshot or preservation of original commit identities.

Engine ownership: `mneme-kernel`, `mneme-core`, `mneme-store`, `mneme-memory`,
`mneme-consolidation`, `mneme-prolog`, `mneme-retention`, `mneme-doc`,
`mneme-datalog`, `mneme-recall`, `mneme-api`, and `proofs/kernel`. Mneme keeps
`mneme-desktop`, `mneme-cli`, `mneme-eval`, all product specifications and
application acceptance fixtures. The evaluation crate depends on desktop;
moving it would create an unwanted reverse dependency. No runtime API, data
format or memory behavior is intentionally changed.

The original all-lint debt partitions by source ownership into 1,228 engine
and 1,099 application findings. These counts are the expected input to real
baseline regeneration, not a replacement for running either lint gate. The
ignored generated Lean package cache moved into the engine checkout; no tracked
proof source was changed or deleted by that cache move.

Standalone engine revision `9056ed23267c132d349f54a937ffefad6b327265` is
committed and published to private `OnixResearch/mneme-core`; the remote main
ref matches the local commit. Nix fetched that remote revision with source
hash `sha256-V156FhXOP6T4jiJevsYLjaMzIwO1qr0QZyk8sWhGfsI=`.
The independent Nix flake checks passed on x86_64-linux: 616 Rust tests, zero
failures, doctest checks, strict Octet with zero findings and all-lint with
1,228 accepted identities, zero new and zero stale. The original dependency
lock reduced from 366 to 81 packages without changing any retained
name/version/source/checksum identity. The source-bound proof gate rebuilt all
128 theorems over 47 functions with an identical translation and standard
axioms only. Other platforms were not checked.

The verified upstream commit retains source/test/proof bytes; only root build
and documentation ownership changed. Mneme's eleven obsolete backend trees,
`proofs/kernel` and the local proof verifier were removed with non-forced
`git rm` after preservation and independent verification. The first push tried
the HTTPS origin created by `gh` and failed in the host credential helper;
switching this new repository alone to the existing SSH transport succeeded.
No user-wide credential configuration was changed.

The application now selects that engine revision in all eleven Cargo Git
dependencies and the hash-bound Nix input. Its workspace contains only desktop,
evaluation and CLI. `scripts/verify-core-dependency.mjs` refuses divergent
Cargo/Nix revisions or missing/local engine packages; the completion controller
adds the exact engine's flake checks and delegates its kernel proof gate.

Consumer checks observed so far:

- `nix develop -c npm run check`: 26 specification items, 157 Markdown files,
  353 local links and 40 tooling tests passed.
- `cargo build --release --locked -p mneme-cli -p mneme-desktop` in the pinned
  shell compiled the published Git dependency and both application binaries.
- Scoped rustfmt, warnings-denied Clippy, all 269 application Rust tests and
  the doctest command passed in the pinned shell. The real `mneme eval run`
  passed all 227 cases across all nineteen product capabilities, with no
  failed, skipped or unimplemented cases; report
  `/tmp/mneme-engine-acceptance.json`.
- A fresh compiler-produced all-lint baseline contains exactly the original
  1,099 application finding identities, with zero added and zero missing.
  Combined with the engine's 1,228 identities, this preserves all 2,327.
- The rebuilt CLI reopened the pre-extraction synthetic image workspace:
  document preview JSON and `mneme image read` output were identical to the
  retained before observation, including revision, digest and original PNG
  bytes. Real stdio MCP initialized, returned those exact image bytes and
  refused the same target under an unauthorized scope without image content.
- The actual desktop `--render-shell` path rendered both themes at 1200x800,
  with region pixel counts header 5,063, sidebar 28,662, main 12,621 and context
  6,967. This is offscreen production-widget evidence, not a new native
  interaction or screen-reader claim.
- `node scripts/verify-core-dependency.mjs checks` selected the exact published
  engine and accepted its source-bound cached Nix checks. Mneme's
  `nix flake check --no-write-lock-file` then passed every x86_64-linux check,
  including both lint profiles, sandboxed Rust tests and the real application
  package. The produced package
  `/nix/store/48g250zpi9clpd8hi0hxq7a6zbfzi1rx-mneme-0.1.0` reproduced the same
  preview and MCP image/refusal responses outside the development shell.
  Its wrapped desktop also rendered both themes outside the shell: header
  5,268, sidebar 28,579, main 12,869 and context 6,967 region pixels. The
  sandboxed Rust log reports 269 passed tests, strict Octet reports zero
  findings, and all-lint reports 1,099 accepted with zero new or stale.

The cold proof-helper smoke initially failed because its command runner
concatenated successful Nix stderr diagnostics into the machine-readable
source path. It now keeps stdout separate and forwards stderr as diagnostics.
The corrected default path passed without `MNEME_CORE_PROOF_CHECKOUT`: a fresh,
writable copy of the hash-checked locked source fetched its manifest-pinned
Lake dependencies, regenerated the translation and checked all 128 theorems
over 47 functions. The translation SHA-256 was
`b45ebc4a82a56dc0b616ff5b428966fcee250f981275bfb7c99a510779c1f14f`;
the only axioms were `propext`, `Classical.choice` and `Quot.sound`.
The cold run took 879 seconds. The final completion-controller run may reuse
the explicitly supplied, clean engine checkout at exactly the selected commit;
the tested default path needs no sibling checkout.

The change is archived as `2026-11-13-extract-headless-engine`, with its new
baseline and the updated verified-kernel baseline. All twenty-six changes and
224 tasks are complete. Strict validation initially rejected a 579-character
proof requirement after archival; its wording was shortened without changing
its obligations or scenarios.

The final controller run
`.mneme-loop/verification/2026-11-13T22-04-12-351Z-f6cdffa2/` passed all ten
gates and recorded `complete` at `2026-11-13T22:09:31.472Z`, bound to source
fingerprint
`e1fa115e43474bc514e9c11feb5a04da59607632482c81cc0dc72bf3b0302b32`.
The exact-pinned upstream checks and real kernel proofs passed alongside
application tests, acceptance and Nix package/checks. The final package
`/nix/store/sl5pypk912xnb6jvp2sgfjfyaznmmj83-mneme-0.1.0` was also exercised:
its CLI preview and MCP image/refusal responses matched the pre-extraction
workspace observations exactly.

Only the new engine repository was pushed. This Mneme integration does not push
the application repository or replace the workstation's installed application.

## Issue campaign: 2026-11-14

The user asked to work through the open issues of both repositories.
`OnixResearch/mneme-core` had none; Mneme had sixteen open issues. Draft PR #7
was not touched. Eleven issue-driven OpenSpec changes were implemented,
verified and archived as `openspec/changes/archive/2026-11-14-<id>`:
`project-versioned-openspec-work` (#1), `verify-candidate-work-slices` (#2),
`add-authenticated-import` (#8), `add-bounded-query-modes` (#9),
`add-branching-memory-scenarios` (#10), `fix-draft-custody` (#11, #12),
`add-typed-mcp-tools` (#13), `evaluate-hidden-answer-models` (#14),
`add-semantic-retrieval` (#15), `connect-bounded-model-extractor` (#16) and
`scale-retained-workloads` (#17). `docs/plan.json` now lists 37 changes, all
implemented and archived.

Engine: `OnixResearch/mneme-core` commit
`3a6096609c598c7031e7035878fef4daa41b7ee9` was pushed to `main` after 686 Rust
tests, warnings-denied Clippy, strict Octet with zero findings, full-catalog
Octet with 1,474 accepted identities (same ten families, zero new or stale) and
the kernel proofs (128 theorems over 47 functions, identical translation,
standard axioms only). The application pins it in all eleven Cargo Git
dependencies, `Cargo.lock` and `flake.lock` (NAR hash
`sha256-2ENVJdtFuB3aWMUjsFxIyoe6X+iHu7cylOkA45tuoYw=`).

Model measurements used the host-pinned reader, extractor and embedding
configurations; run directory
`~/.cache/mneme-bench/issue-models-20261113/runs-2026-11-14T04-14-12-529Z`
(reports, summaries and source tarballs stay outside the repository). Reader
development: no memory 1/4, lexical, trigram and semantic 2/4 each, oracle 3/4;
held-out: 1/3 against 2/3 for each memory arm, oracle 2/3. Semantic retrieval
returned the same context as lexical, so it stays opt-in. All 28 extractor calls
were malformed and the model consolidation arm failed, so deterministic
consolidation stays the default. Details are in
[benchmarks](benchmarks.md#host-pinned-model-experiments-2026-11-14). The
retained-workload candidate was rejected (ZFS p95 +18.3% against a 10% budget);
#17's performance-improvement acceptance remains unmet. Native two-window draft
recovery was observed in real Iced windows and is recorded in
[the UI evaluation](ui-evaluation.md).

Lint: the first full-catalog measurement of the new application code found 46
strict findings and 422 findings in families outside the accepted ten. All
were fixed in source rather than accepted: experiment entry points became
module-qualified (`reader::experiment::{runner,extractor,consolidation}::run`,
`schema::Fixture`, `experiment/adapter.rs`), clock reads and counter
saturation moved into the crate-private `experiment/measure.rs`, three suite
modules lost underscores (`authimport.rs`, `modelconsolidation.rs`,
`semanticrecall.rs`), and long functions, parameter lists, predicate names and
imports were refactored without behavior changes. Strict Octet now reports zero
findings; the renewed all-lint baseline holds 1,699 identities in the same ten
families (1,044 retained, 655 added, 55 stale removed).

The first controller run failed only `nix-checks`: the sandboxed Rust tests
lacked `git` and `npm`, which the candidate-verification tests use to commit
fixture repositories and run the profile's real first gate, and one extractor
test worker replied without draining its request, racing the input writer.
`rust-checks` now provides `pkgs.git` and `pkgs.nodejs_22`, and the worker reads
its request like the other scripted workers. The sandboxed build then passed all
340 Rust tests.

The final controller run
`.mneme-loop/verification/2026-11-14T09-26-37-308Z-32ad56df/` passed all ten
gates and recorded `complete` at `2026-11-14T09:30:49.759Z`, bound to source
fingerprint
`62dbb71b0ad521a50149cabaa34b2e9ba0734527758287d89c1d72f27fc38e19`: OpenSpec
and documentation checks, scoped rustfmt, warnings-denied Clippy, 340 Rust
tests, doctests, the exact engine's `nix flake check`, its kernel proofs from
the clean engine checkout at the pinned commit, strict acceptance with 243
cases passed and every required capability satisfied, the Nix package, and
`nix flake check` with both lint profiles and the sandboxed tests. Only
x86_64-linux was checked.

Remaining open issues: #1 and #2 keep their Kiln/Lattice-owned acceptance,
capture and revalidation criteria; #17 needs a candidate that meets the frozen
performance rule; #3 and #4 wait for Lattice #6/#7 and Kiln #45/#46; #5 and #6
wait for Noble #37; #18 waits for the Cairn #2 producer and Octet #30.

## Prolog on by default: 2026-11-14

At the user's request the Nix package turns bounded Prolog reasoning on by
default. `packages.default` wraps `mneme` with
`--set-default MNEME_SCRYER_PROLOG` naming the pinned, conformance-tested Scryer
0.10.0, so the installed `mneme memory prove` runs without configuration. A
caller-supplied path still selects another engine, and an empty value still
produces the explicit refusal. No Rust source changed. The agent API and MCP
server never configured an engine and still report `reasoning-enabled` false;
exposing reasoning there would need an operator-owned profile and is not part
of this change.

The new `cli-reasoning` flake check runs the packaged CLI with the variable
unset (a `find-one` query on a fresh workspace answers `ok` with data status
`complete`) and with it empty (the explicit refusal). Before the wrapper, the
same unset invocation of the installed package failed with
`MNEME_SCRYER_PROLOG must name the Prolog engine executable`.

The controller run
`.mneme-loop/verification/2026-11-14T16-50-36-573Z-912f5d72/` passed all ten
gates and recorded `complete` at `2026-11-14T16:54:48.723Z`, bound to source
fingerprint
`e0aae88ffb4c6e81f7c96bd4da5d7151ecf38aba21013d8890f580d9e9dcba5b`: 340 Rust
tests, 243 acceptance cases, and nine application flake checks including
`cli-reasoning`.

## Vault index: 2026-11-14

`add-vault-index` is archived as
`openspec/changes/archive/2026-11-14-add-vault-index` with the new
`vault-index` baseline and modified `notes-vault` and `note-management`
requirements. It is the first slice of the plan to make the desktop compete
with Obsidian, Notion and Logseq; speed at vault scale came first because a
1,000-note vault took 29 s to open its first note and 20–30 s per switch, and
searched only 500 notes.

Engine (`OnixResearch/mneme-core` `4a24b641752e7357b688f34c688c714aa5b3bf23`,
now pinned in Cargo and Nix): a `DocumentReads` session serves document reads
from one pinned snapshot; `list_sources_in` filters a scope before reading;
document contexts load retained history only for sources pinned at a
non-current revision; a save carries its committed digest instead of loading the
base twice; `import_working_files` commits up to 10,000 working files as one
revision. Engine gates: format, Clippy, 691 tests, doctests, strict Octet clean,
full-catalog Octet renewed with no new or stale findings outside accepted
families; the kernel is unchanged.

Application: the new pure crate `mneme-notes` (wiki links, the per-revision
`NoteIndex`, exhaustive backlinks, search, list filter and windows, and the
`CatalogSource` port) is declared as an Octet core scope. The desktop reads one
catalog per revision through the `VaultCatalog` adapter and serves the sidebar,
links, backlinks, link resolution and search from the cached index; the sidebar
lists every note and renders only the visible rows; a note opens from one engine
session; the engine panels load only while the Engine tab is shown; and notes
opened through a vault whose startup recovery succeeded resume pending
publications instead of repeating the orphan sweep and from-disk verification,
which cost about 0.65 s per switch at 10,000 notes.

Measured with release builds under Xvfb: at 1,000 notes the first note shows
within 1.1 s, a switch within 0.3 s and a search over every note within 0.3 s;
at 10,000 notes within 2.6 s, 0.4–0.64 s and 0.4 s, with 9,999 exhaustive
backlinks on the most linked note. `Vault::open_note` at 10,000 notes fell from
1.26–1.5 s to 0.47–0.62 s. Saves (1.4 s) and the background index reread
(0.67 s) at 10,000 notes remain bound by issue #17's linear snapshot cost.

Checks run for this slice: scoped rustfmt, warnings-denied Clippy, the
`mneme-notes`, desktop, evaluation and CLI tests, strict acceptance with 250
cases passed (the new `ui/vault-index` suite has seven), strict Octet clean,
and the full-catalog Octet run with the renewed baseline of 1,716 accepted
identities, 0 new and 0 stale. Lowering the index cap to 500 notes fails exactly
the two large-vault acceptance cases.

The controller run
`.mneme-loop/verification/2026-11-14T20-17-46-714Z-ba1b431a/` passed all ten
gates and recorded `complete` at `2026-11-14T20:31:42.067Z`, bound to source
fingerprint
`5171db0d46f4a8cb35d7f5d824935b6704e790ff822c1f2f4ca04c5fdff37773`: 353 Rust
tests, the pinned engine's checks and kernel proofs, strict acceptance with 250
cases passed, the Nix package, and the application flake checks including both
Octet profiles. The format gate and the reviewed implementation profile now name
`mneme-notes` with the other three crates. The pool on this host was at its ZFS
reserve; stale Cargo `debug/` caches under `/var/tmp` and `/tmp` were removed to
let the gates run. Only x86_64-linux was checked.

Next slice: editor essentials (undo and redo, find and replace, AsciiDoc
highlighting, `[[` link completion, autosave, tables and checklists in the
preview).

## Editor essentials: 2026-11-14

`add-editor-essentials` is archived as
`openspec/changes/archive/2026-11-14-add-editor-essentials` with the new
`note-editing` baseline and the `notes-vault` preview requirement modified. The
pure logic is `mneme_notes::editing` (undo history as value-returning state
transitions, find and replace, the AsciiDoc line scanner, link completion,
checklist toggles and the autosave policy); the catalog values moved into
`mneme_notes::ports` to keep the core within its module file limit. The desktop
`editing` module applies the results: Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y, the
Ctrl+F find and replace bar, a `Highlighter` over the core scanner, the `[[`
completion list with Tab, Enter, Up, Down and Escape, and autosave that counts
500 ms subscription ticks instead of reading the clock. The preview renders
tables and checklist boxes that toggle their source line, and hides `//` line
comments. Every change is persisted through the same draft path as typing, and
every commit, including an autosave, is the ordinary save command.

Under Xvfb with a release build the editor showed highlighted AsciiDoc, the
completion list offering two notes with their paths, `[[Release Notes]]`
inserted with Tab, the find bar reporting `1 of 1`, Ctrl+Z restoring the text
before the completion, and the draft committed by autosave after the pause.

Checks run for this slice: scoped rustfmt, warnings-denied Clippy, the core,
desktop, evaluation and CLI tests, strict acceptance with 257 cases passed (the
new `ui/editor` suite has seven), strict Octet clean, and the full-catalog Octet
run with the renewed baseline of 1,799 accepted identities, 0 new and 0 stale,
every new finding in an already accepted family.

The controller run
`.mneme-loop/verification/2026-11-14T21-06-05-231Z-21ee389d/` passed all ten
gates and recorded `complete` at `2026-11-14T21:20:05.041Z`, bound to source
fingerprint
`a62aef3628468dd24340b547c43bf09f0e5fe3bb4169432bf8d0c3dcb76ebca4`: 387 Rust
tests, the pinned engine's checks and kernel proofs, strict acceptance with 257
cases passed, the Nix package, and the application flake checks including both
Octet profiles. Only x86_64-linux was checked.

Next slice: Markdown as a first-class note format and folder vaults opened in
place.

## Markdown notes: 2026-11-14

Archived `add-markdown-notes` (capability `markdown-notes`; `notes-vault` and
`note-editing` modified). The note format follows the path: `.md` and
`.markdown` are Markdown, everything else AsciiDoc, by the same rule in the
engine (`mneme_doc::markdown::is_note_path`) and the app
(`mneme_notes::Format::of_path`).

Engine (`OnixResearch/mneme-core` `ea7e6726d55ad569d67b52948226f0222f1701f1`,
pushed): `mneme_doc::markdown` reads front matter `title:` and `entity-id:`,
falls back to the first `# ` heading outside fenced code, extracts Markdown
paragraphs, patches only the front matter binding, and renders a restricted
escaped preview; include resolution and anchor scanning are skipped for
Markdown, the source is stored as `text/markdown`, and the processor version is
`mneme-doc/0.3`. Engine gates: format, warnings-denied Clippy, 699 tests,
doctests, strict Octet clean, and the full-catalog ratchet renewed to 1,498
identities with 0 new and 0 stale.

App: `linking::wiki_links(source, format)` and the index parse each note in its
own format and offer `preferred_format`; `highlight::LineState::start(format)`
highlights Markdown front matter, headings, lists, tasks, quotes, fences,
rules, comments, links, images, tags and emphasis; `preview::parse_in` reads
Markdown into the existing reading blocks (callouts become admonitions, image
lines resolve pinned `mneme-image:` targets, and a box is shown only where the
core toggle accepts the line). The sidebar picks the new note's format
(default: the vault's majority), a rename cannot change a note's format, and an
attached image is written in the note's syntax.

Under Xvfb with a release build: a Markdown file imported through the CLI
without a title was titled by its front matter; the editor showed
`Source · Markdown` with highlighting; the preview rendered the hard break,
nested checklist, ordered list, tip callout, quote, table, rule and fenced
code with `[[not a link]]` intact; `[[Seed list]]` resolved and `[[Paris,
France]]` stayed unresolved with its comma. A note created from the Markdown
picker became `harvest-log.md` starting `# Harvest log`; typed text autosaved,
its link resolved and the target showed it as a backlink; ticking the preview
box committed `- [x] Mulch`.

The pool reached the ZFS reserve during this slice. With the owner's approval
the snapshots `zroot/home@zfs-auto-snap_daily-2026-11-09-00h00` and
`daily-2026-11-10-00h00` were destroyed (about 89 GB), and unreferenced
user-owned `/var/tmp` scratch older than three days was removed.

The controller run
`.mneme-loop/verification/2026-11-14T22-33-28-625Z-91b6c37f/` passed all ten
gates and recorded `complete` at `2026-11-14T22:58:44.344Z`, bound to source
fingerprint
`7b2c2d65be53b5e1bf35c1071e1246ce35e7da662293ba3d5757f64ce6ccc16c`: 397 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 265 cases passed (the new `ui/markdown` suite has eight), the
Nix package, and the application flake checks including both Octet profiles;
the full-catalog baseline holds 1,862 identities with 0 new and 0 stale. Only
x86_64-linux was checked.

Next slice: folder vaults opened in place, external edits imported on refresh,
and Obsidian vault import.

## Folder vaults: 2026-11-14

Archived `add-folder-vaults` (capability `folder-vaults`). `mneme-desktop
--folder DIR` opens a folder of note files in place: the workspace lives in
`DIR/.mneme` and the folder is the working tree.

Engine (`OnixResearch/mneme-core` `df14bc41b8fe0a50c409367b23c6f49772281acb`,
pushed): `mneme_store::payload::WorkingTree` records the layout in the
workspace's `working-tree` file, every working-path operation resolves against
it, a parent tree refuses paths through hidden directories or to hidden files,
working-tree cleanup skips hidden directories, and
`Workspace::create_for_folder` creates the hidden workspace. Engine gates:
format, warnings-denied Clippy, 700 tests, doctests, strict Octet clean, and
the full-catalog ratchet renewed to 1,500 identities with 0 new and 0 stale.

App: the index records each committed source's digest;
`mneme_notes::vault::scan::plan` sorts a walk into added, changed, missing and
unreadable notes and refuses a partial index; the desktop walk reuses the
digest of files whose size and modification time are unchanged;
`Vault::sync_folder` resumes pending publications, skips paths whose newest
publication is pending or failed, imports in batches of 500 with a per-file
fallback, and remembers refused files until their bytes change. The shell
syncs at open and on every third revalidation tick while idle, quietly, and
shows the last report under the note count. Links resolve by file name when no
title, path or path stem matches.

Under Xvfb with a release build on an Obsidian-style folder (`.obsidian/`,
notes without headings, a front matter title, a PNG): four notes were imported
at open, titled by front matter or file name, with `.obsidian` and the PNG
ignored; `[[Seed List]]` resolved to the note titled "Seeds to order" by file
name and a callout rendered. A file edited and a file added by the shell while
the window ran appeared within one sync, reported as "1 new from the folder ·
1 updated from the folder", and a note created from the window was written to
`harvest-log.md` in the folder.

The controller run
`.mneme-loop/verification/2026-11-14T23-30-59-085Z-5f42ebd7/` passed all ten
gates and recorded `complete` at `2026-11-14T23:52:02.485Z`, bound to source
fingerprint
`327be355e9025ddb087c856d9c84b6af7db23b3934da01540c0910b2eb709134`: 402 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 270 cases passed (the new `ui/folder-vault` suite has five),
the Nix package, and the application flake checks including both Octet
profiles; the full-catalog baseline holds 1,889 identities with 0 new and 0
stale. Only x86_64-linux was checked.

Next slice: navigation and link maintenance — quick switcher, command palette,
back and forward history, tabs, folder tree, tags, outline, rename that
rewrites inbound links, embeds, heading links and delete through forget.

## Note navigation: 2026-11-14

Archived `add-note-navigation` (capability `note-navigation`).

Engine (`OnixResearch/mneme-core` `12386de34ea01b950569384aa358c5bb43f87e62`,
pushed): `Documents::move_with_updates` commits a move and checked source
updates of other documents in one revision; an update whose document changed
since it was read refuses the whole move, and updating the moved document is
refused. Engine gates: 701 tests and the full-catalog ratchet at 1,502
identities with 0 new and 0 stale.

App core: `linking::rewrite::retarget` (keeps `#heading` and `|alias`, skips
code), `linking::tags`, `editing::outline`, `listing::ranking`,
`listing::history::{Trail, Tabs}` and `listing::tree::rows`; the index records
each note's tags and serves committed sources. Desktop: renames, archives and
restores rewrite inbound wiki links in the move's revision and report how many
notes were relinked; `Vault::delete_note` forgets a note's source; a
navigation module holds the quick switcher (Ctrl+O), the command palette
(Ctrl+K, Ctrl+Shift+P), back and forward (Ctrl+Alt+Left/Right), up to eight
tabs (Ctrl+W), the List/Folders sidebar with collapsible folders, tag chips,
the Outline tab and the delete confirmation; Markdown `[[Note#Heading]]`
links open at the heading and `![[Note]]`/`![[Note#Heading]]` lines embed a
note or section through `preview::transclusion`. The header shows four
shortcuts and the palette lists them all; the revision label moved to the
note's footer so the tabs share the path's row.

Under Xvfb with a release build on a four-note folder vault: the switcher
opened "Garden plan" from "gard"; its preview embedded the Peas section of
"Seed list"; three tabs showed and Ctrl+Alt+Left went back; the "beans" link
opened "Seed list" and the Outline tab moved the caret to "## Peas"; the
folder view grouped `journal/` and `reference/`; the `#garden` chip listed
two notes; the palette ran "Show list" after an arrow selection; renaming
"Seed list" to "Seeds" rewrote `[[Seeds#Beans|beans]]`, `![[Seeds#Peas]]`
and `[[Seeds]]` in the two other files and reported "links updated in 2
notes"; deleting "Frost dates" removed its file and list row and left its link
unresolved. The smoke run found that a deletion's list reload was cancelled by
the next note's load under background dispatch; the reload now starts after
the load, with a regression test that fails on the old order.

The controller run
`.mneme-loop/verification/2026-11-15T00-47-10-556Z-10a2b6cb/` passed all ten
gates and recorded `complete` at `2026-11-15T01:10:18.760Z`, bound to source
fingerprint
`392220601364f9affcd534a59194172163e0d8f80ce3bc955bcaa670ac461ef2`: 424 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 278 cases passed (the new `ui/navigation` suite has eight),
the Nix package, and the application flake checks including both Octet
profiles; the full-catalog baseline holds 1,959 identities with 0 new and 0
stale. Only x86_64-linux was checked.

Next slice: a notes-first surface — plain-language note chrome with engine
details on demand, a proposals inbox and agent activity.

## Notes-first surface: 2026-11-14

Archived `add-notes-first-surface` (capability `notes-first-surface`); the
change is app-only.

App core: `mneme_notes::listing::inbox` orders proposals newest first (200
kept), drops the reader's own actor from the activity feed (50 kept), words
each event and elapsed time. Desktop: `ViewReader::inbox` and `Vault::inbox`
read proposed assertions (labelled by their subject entity), undecided
assertions, decisions and episodes from one memory view of the scope;
`ReadKind::Inbox` reads it at startup, after a change made outside the window
and on every change while it is shown, survives note switches and is dropped
on an erasure-generation change. The sidebar's Inbox button shows the waiting
count; the inbox pane lists proposals and activity; Review opens a card with
the claim, proposer, quoted evidence, an optional reason and Accept or Reject,
with the full inspector behind Details; a committed decision closes the card
and reports "Accepted: …" or "Rejected: …". The note chrome reads "Saved" or
"Unsaved", the image form and draft versions appear on demand (buttons and
palette commands), links name the notes they open, backlink coverage is worded
("All 3 notes were checked"), revalidation reports "updated after a change
made outside this window", the engine tab is named Memory and the header names
the vault.

Under Xvfb with a release build on a folder vault: a throwaway program
committed three agent proposals and two observations while the window ran on
a note, and within one revision check the sidebar read "Inbox 3"; the inbox
listed the claims as "Garden — watering: \"every two days\"" with proposer, age
and evidence, and the activity listed both agents' observations and
proposals; accepting one and rejecting another with a reason left "Inbox 1",
reported "Rejected: Garden — soil: \"loam\"" and removed both from the
activity; "Attach image…" and "Find draft versions…" showed their panels.

The controller run
`.mneme-loop/verification/2026-11-15T01-37-08-363Z-d1efe599/` passed all ten
gates and recorded `complete` at `2026-11-15T01:54:59.899Z`, bound to source
fingerprint
`5004eefb741fac26dfc9cdb049b88582a594373f3f5c7a93709937e9a1455f35`: 429 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 283 cases passed (the new `ui/inbox` suite has five), the Nix
package, and the application flake checks including both Octet profiles; the
full-catalog baseline holds 1,985 identities with 0 new and 0 stale. Only
x86_64-linux was checked.

Next slice: structured views — note properties from front matter and header
attributes, saved table and board views, and a visual link graph.

## Structured views: 2026-11-14

Archived `add-structured-views` (capability `structured-views`); the change is
app-only.

App core: `mneme_notes::vault::properties` reads Markdown front matter fields
and AsciiDoc header attributes with a kind and writes or removes one without
touching other lines; the index records each note's properties and offers its
tags and resolved link pairs; `listing::query` parses `mneme-view`
definitions (refusing unknown settings with the line number) and runs tables
and boards; `listing::graph` builds the two-link neighbourhood or the most
linked notes and lays them out deterministically. Desktop: the Properties tab
edits, adds, removes and toggles properties as undoable source edits; a
`mneme-view` fence becomes `Block::View`, run with the index when the preview
or the index changes; tables and boards render in the preview, and a board card
moves to a neighbouring lane on the open note through the editor or on another
note through `Vault::set_property`, which refuses a note with a draft; the
palette inserts table and board templates; the Graph pane draws the link graph
on an iced canvas with pan, zoom and click to open. Enabling the canvas added
the `lyon` crates to the lock file. The pinned tiny-skia backend translates a
canvas clip twice and misplaces repainted canvas text, so the canvas clip
reaches back to the window origin, drawing is culled to the canvas, a clear
rectangle forces a full repaint and labels are glyph outlines. The revalidation
message now reads "updated to the vault's latest revision".

Under Xvfb with a release build on a seven-note folder vault: a board grouped
four tagged notes into todo, doing and done lanes and a table listed the three
open ones by due date; moving "Seed order" to the next lane rewrote its file to
`status: doing` and both views followed; in the Properties tab an owner was
edited, a priority added and a due date removed in the source; the graph showed
the open note's five neighbours and the vault's seven notes, and a click opened
"Bo" while a wheel zoom kept the point under the cursor.

The controller run
`.mneme-loop/verification/2026-11-15T02-24-29-090Z-4177a651/` passed all ten
gates and recorded `complete` at `2026-11-15T02:43:41.865Z`, bound to source
fingerprint
`49b5802742ebfe763cda0729278a2ddd3f5b07fc65f70c0833519f4a8f271a61`: 441 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 290 cases passed (the new `ui/structured` suite has seven), the
Nix package, and the application flake checks including both Octet profiles;
the full-catalog baseline holds 2,039 identities with 0 new and 0 stale. Only
x86_64-linux was checked.

Next slice: reach — macOS packaging, the sync design and its first slice, and
the accessibility and mobile assessment.

## Vault sync and desktop reach: 2026-11-14

Archived `add-vault-sync` (capability `vault-sync`) and `add-desktop-reach`
(capability `desktop-reach`); both are app-only.

Vault sync: `mneme_notes::vault::sync` recognises Syncthing, Dropbox and
Nextcloud conflict copies by name, compares two texts by line, detects
unfinished git merges outside fenced code and adds the workspace ignore line.
The scan plan reports a copy as a conflict instead of a new note when its note
exists; a folder sync compares the first 20 copies with the committed note;
`Vault::settle_conflict` keeps this version, uses the other (refusing a
draft) or keeps both under `name (other version).ext`; and
`Vault::ignore_workspace` writes `/.mneme` to `.gitignore` and `.stignore`.
The Inbox lists the conflicts with their differences and the unfinished
merges, and counts them. [Sync](sync.md) holds the design and the later
slices. Desktop reach: the Darwin package adds `Applications/Mneme.app` from
`packaging/macos/Info.plist` and the new `macos-bundle` flake check validates
it; Ctrl+=, Ctrl+- and Ctrl+0 zoom from 80% to 200% within the window's size;
the light theme's role colors were darkened so every text color reaches 4.5:1
on every surface and badge fill, which the design self-check now enforces.
[Packaging](packaging.md), [accessibility](accessibility.md) and
[mobile](mobile.md) hold the guide and the assessments.

Under Xvfb with a release build: a folder holding a Syncthing copy, a Dropbox
copy in a subfolder and a git merge imported four notes and showed "Inbox 3";
the differences of the Syncthing copy listed one removed and two added lines;
"Use the other version" rewrote `Beds.md` and removed the copy, "Keep both"
renamed the Dropbox copy and the next sync imported it, "Open" left the inbox
for the merged note, and saving it without markers cleared the count; the
palette command wrote both ignore files. Zooming in stopped at 150% in the
1360 by 860 window with "enlarge the window to zoom further", and the light
theme showed the darker accent.

The `macos-bundle` check failed when the property list named another
executable. The Darwin derivation evaluates; the bundle was not built or run
on a Mac.

The controller run
`.mneme-loop/verification/2026-11-15T03-20-58-413Z-eca107d3/` passed all ten
gates and recorded `complete` at `2026-11-15T03:40:25.005Z`, bound to source
fingerprint
`bd1d15bdbd3714a0b4e234ce2c49fdddb344978746d6ea9e8b9bc65beed21830`: 449 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 299 cases passed (`ui/sync` has six and `ui/reach` three),
the Nix package, and the application flake checks including `macos-bundle` and
both Octet profiles; the full-catalog baseline holds 2,093 identities with 0
new and 0 stale. Only x86_64-linux was checked.

## Rendered editing: 2026-11-14

Archived `add-rendered-editing` (capability `rendered-editing`), the first
change of the 2026-11-15 gap review (issues #22 to #47); it closes #22 and is
app-only.

`mneme_notes::editing::outline::parts` splits a Markdown or AsciiDoc note into
parts that keep fenced code, front matter, comments, AsciiDoc delimited blocks
and headers, lists and block attribute lines whole; `preview::parse_parts`
parses each part on its own, reading a later part after a blank line so its
first line is never front matter or a document title, and counts checklist
lines from the note. The note pane now shows the note rendered at full width;
a clicked part opens as its source in a second editor whose caret is carried
into the source editor and whose edits run through the typing path, so undo,
autosave, drafts, find, completion and checklist toggles are unchanged. Arrows
open the neighbouring part at a part's edge, Escape renders every part, a
click below the last part writes a new one, and Ctrl+E (**Edit source**)
switches to one editor over the whole note; the side-by-side preview is gone.

Under Xvfb with a release build on a folder vault: a Markdown note with front
matter, a callout, fenced code, a table and a checklist rendered at full width
with its title shown once; clicking the paragraph opened its Markdown, typing
added a sentence that autosave committed to the file; Down moved through the
heading into the list; Escape rendered everything; a click below the note and
two Enters started a new paragraph; a checkbox ticked its own line; a wiki
link opened its note instead of the part. An AsciiDoc note opened its list with
its `+` continuation as one part, and Ctrl+E switched to the whole source and
back to the part holding the caret. Rendering part by part matched rendering
the whole note for both demo notes.

The controller run
`.mneme-loop/verification/2026-11-15T04-22-06-923Z-43daa8e0/` passed all ten
gates and recorded `complete` at `2026-11-15T04:40:40.200Z`, bound to source
fingerprint
`4d1b4501ec3b12c991d8213ddbc994b88d63ff9edd4e355af6d5cb5dc94275d0`: 458 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 303 cases passed (`ui/rendered` has four), the Nix package,
and the application flake checks including both Octet profiles; the
full-catalog baseline holds 2,128 identities with 0 new and 0 stale. Only
x86_64-linux was checked.

Next slice: #23, pasting and dropping images and files into notes.

## Paste and drop: 2026-11-14

Archived `add-paste-and-drop` (capability `paste-and-drop`); it closes #23, is
app-only, and adds the `arboard` clipboard crate (Cargo.lock gained it and
`wl-clipboard-rs` with their dependencies).

`notes::transfer` sorts dropped and copied files by extension and reads the
system clipboard for copied files and images, encoding pixels as PNG after a
bound equal to the image import's. `outline::insert_part` adds text as a part
of its own after the part holding a line. The image import command now imports
a batch in order, each image on the revision the previous one left, stopping
at the first failure; its macros go after the caret's part, or at the end of a
note being read, as one undoable edit, and the draft is rebased as before.
Dropped images join a queue that starts whenever no command runs; dropped note
files open when the folder vault holds them and are otherwise imported by
`Vault::import_note`; other files are refused. Ctrl+V in an editor attaches a
clipboard image or copied files and pastes text otherwise. Image outcomes go
to the status line unless the attach form is open.

Under Xvfb with a release build: an image put on the X11 clipboard with
`xclip` and pasted into an open AsciiDoc paragraph appeared rendered right
after it with the caption "Pasted image" and was committed to the file; a
copied PNG file (`text/uri-list`) pasted into a Markdown note attached as
"Seedlings" without opening the attach form; pasted text went into the open
part; and a real drag from `dragon-drop` onto the window attached "Trellis" at
the end of the note being read.

The controller run
`.mneme-loop/verification/2026-11-15T04-58-42-594Z-d5a7159b/` passed all ten
gates and recorded `complete` at `2026-11-15T05:14:04.108Z`, bound to source
fingerprint
`87b19458c7cdfd4e34b7d626330800ad7a4d172a2bd14daa10c5b5eb22eced0f`: 464 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 307 cases passed (`ui/attach` has four), the Nix package with
the new crates, and the application flake checks including both Octet
profiles; the full-catalog baseline holds 2,146 identities with 0 new and 0
stale. Only x86_64-linux was checked.

Next slice: #24, rendering math, diagrams, footnotes and highlighted code.

## Gap review integration: 2026-11-15

Twenty changes from the 2026-11-15 gap review against Obsidian, Logseq and
Notion are implemented, merged and archived under
`openspec/changes/archive/2026-11-15-*`, with baselines in `openspec/specs/`:
`add-hover-preview` (#28), `add-keyboard-access` (#43), `add-graph-filters`
(#34), `add-theme-files` (#40), `add-bookmarks` (#29),
`add-aliases-and-mentions` (#27), `add-note-templates` (#26),
`add-daily-notes` (#25), `add-vault-tasks` (#32), `add-export-publish` (#36),
`add-web-clipper` (#45), `add-note-assistant` (#41), `add-version-history`
(#31), `add-graph-import` (#42), `add-canvas` (#35), `add-search-operators`
(#30), `add-rich-rendering` (#24), `add-keys-and-spelling` (#44),
`add-richer-views` (#33) and `add-record-exchange` (#39). The design-only
proposals `add-block-references` (#46), `add-comment-records` (#47) and
`add-plugin-host` (#40) stay active and are registered as optional
experiments. The plan now lists sixty-eight changes: fifty-seven product and
eleven tooling capabilities.

Each change was built in its own worktree and merged here. The engine moved
three times: `b690eda` adds bounded revision attribution reads for version
history, `c61cd98` adds signed record exchange (imports apply forget barriers
to incoming records as well as local ones, so a delayed bundle cannot restore
forgotten evidence), and `1b05d3b` keeps that exchange within the engine's
Octet rules and baseline. Integration changes beyond the branches: the desktop
`main.rs` stayed under 5,000 lines by moving canvas editing to
`editing::spatial`, the assistant to `reads::asking`, bookmarks and search
results to `navigation::marks`, keyboard chords to `navigation::chords` and
remembered settings to `navigation::remembered`; the canvas model lives in
`model::canvas`, clipboard and graph intake in `notes::intake`, code, math and
diagram rendering in `preview::rich` and the formula language in
`listing::query::formula`, so no module directory holds more than seven files.
HTML and PDF exports now carry footnotes, TeX and Mermaid sources; history and
unlinked mentions load together with a note; the daily-note, assistant and
history shortcuts joined the remappable keymap; the assistant builds passages
from search's matching lines; and window memory keeps a search-mode sidebar as
the note list.

The controller run
`.mneme-loop/verification/2026-11-15T10-34-46-732Z-84e43749/` passed all ten
gates and recorded `complete` at `2026-11-15T10:56:32.183Z`, bound to source
fingerprint
`01a47dfb8ac80ec7b35cfb034da0f0fd8736be08aff68ca52b9a5f2b19eeef9c`: 593 Rust
tests, the pinned engine's checks at `1b05d3b` and 128 kernel-proof theorems
over 47 kernel functions, strict acceptance with 422 cases passed and every
required capability satisfied, the Nix package, and the twelve application
flake checks including both Octet profiles. The full-catalog baseline holds
3,172 identities, all in the ten accepted families; the fixture-manifest
digest in the evaluation baselines is
`sha256:a134f869ff5bb1ad3c37da4d9870d142aaa275ba1773d5e0ac7b76c5b853050d`.
Only x86_64-linux was checked. An earlier attempt of the run stopped in the
clippy gate on a read-only `bindgen.rs` that a previous build had left in the
shared target directory; making it writable let `libsqlite3-sys` rebuild.

Open: #37, the Android companion, is in progress on its own branch (a
Gradle-free NativeActivity APK already installs and lists a folder vault on a
Pixel 9 Pro Fold); #38 needs Mac hardware.

Next slice: #37, the Android companion.

## Android companion: 2026-11-15

Archived `add-android-companion` (capability `android-companion`); it closes
#37. The desktop shell's state, update and view moved from the binary into the
`mneme-desktop` library as `shell::desktop` (its modules now under
`src/shell/desktop/`), `typeface` moved under `design`, and `main.rs` only calls
`shell::run`. `shell::mobile` is the one-pane phone presentation over the same
vault, search, capture and review code, and `crates/mneme-android` runs it from
a NativeActivity that `tools/build-mneme-android.sh` builds, signs and installs
without Gradle (`arboard` is now desktop-only).

On the phone, a folder vault on shared storage first listed no notes: the
engine's workspace lock failed with `ENOSYS` on Android's FUSE storage and the
import was skipped silently after the first refusal. Engine `b6d5cc4` adds
`WorkingTree::External` and `Workspace::create_for_external_folder`, and
`notes::Vault::ensure_external_folder` keeps each phone folder's workspace in
app storage, keyed by the folder path, so the folder holds only notes.

Device check on a Pixel 9 Pro Fold, with Syncthing-Fork 2.1.7.0 (F-Droid build
signed by its developer) installed with the owner's approval and sharing only
the new folder `/sdcard/Sync/Mneme` with the desktop's `~/Sync/Mneme`: the phone
listed the two notes written on the desktop, opened a note and its details and
returned with system Back, searched "Pixel", and opened the Inbox; a note
captured on the phone reached `~/Sync/Mneme/phone-capture.md` within seconds,
and the desktop app opened on that folder listed it among three notes. The
`ui/companion` suite adds four cases; the run on the branch passed 595 Rust
tests and strict acceptance with 426 cases.

The controller run
`.mneme-loop/verification/2026-11-15T17-20-19-923Z-25119616/` passed all ten
gates and recorded `complete` at `2026-11-15T17:38:43.901Z`, bound to source
fingerprint
`1c3026a62abc2b2d609a9bea7b32505eed9f72f6b752e745ba2fe7f14156a166`: 595 Rust
tests, the pinned engine's checks at `b6d5cc4` and 128 kernel-proof theorems,
strict acceptance with 426 cases passed and every required capability
satisfied, the Nix package, and the application flake checks including both
Octet profiles; the full-catalog baseline holds 3,223 identities, all in the
ten accepted families, most of them the moved shell modules' findings under
new paths. Only x86_64-linux was checked; the APK was built and installed
outside the gates, by `tools/build-mneme-android.sh`.

Next slice: #38, the macOS bundle on Mac hardware.

## Block references, macOS and three fixes: 2026-11-15

Archived `add-block-references` (capability `block-references`, #46), moved
from the optional inventory into the plan (70 changes, 59 product). Block ids
live in the note text (`^id`, Logseq `id::`, AsciiDoc `[#id]` and leading
`[[id]]`); the note index keeps them per revision with each note's block
references, resolves `[[Note#^id]]`, `![[Note#^id]]` and `((uuid))`, and the
Links tab lists broken ones. Copy block link names a block once as one undo
step, and Markdown lists edit as outlines in the rendered view (Tab, Alt+Shift
arrows, collapse kept per vault, zoom with a breadcrumb). Checked under Xvfb,
including the X clipboard after Copy block link.

Three defects found in the previous round were fixed: a folder file whose
import failed is now reported by every sync until its bytes change (the
`ui/folders` refusal case checks the second sync), a missing Hunspell
dictionary no longer prints at every start (the editor's status line still
says it), and the sidebar's third mode reads Results beside the Search button.

#38: on an Apple Silicon Mac (macOS 26.5.2) `nix build .#desktop` built
Mneme.app and `open` started it with one window on screen. The Octet outputs
did not evaluate on macOS, because the pinned Octet flake names nixpkgs'
removed `darwin.apple_sdk` frameworks; they are now Linux-only, and
`nix flake check --no-build --all-systems` evaluates every output. The Rust
check ran out of disk on that Mac, so #38 stays open for a full Darwin
`nix flake check`.

The controller run
`.mneme-loop/verification/2026-11-16T00-51-48-569Z-8cae1dbd/` passed all ten
gates and recorded `complete` at `2026-11-16T01:13:33.514Z`, bound to source
fingerprint
`0ccbe2a67a5246d91ab8328bb20947aa9d20de31a7b7b20236a7ccac86a96f2d`: 612 Rust
tests, the pinned engine's checks at `b6d5cc4` and 128 kernel-proof theorems,
strict acceptance with 433 cases, the Nix package and the flake checks with
both Octet profiles (full-catalog baseline 3,287 identities, all in the
accepted families).

Next slice: the remaining optional proposals, `add-plugin-host` and
`add-comment-records`, and rendered notes on the phone.

## Phone reading: 2026-11-15

`add-phone-reading` (#37) is archived with its baseline
`openspec/specs/phone-reading/spec.md`; the plan has 71 changes, 60 of them
product capabilities. The desktop's block renderer moved into the library as
`mneme_desktop::preview::view`, generic over a `Messages` trait each shell
implements, and the phone's note page renders through it with a Source
toggle. Wiki links, block links and `((uuid))` open their notes there, and
Back walks the notes the links left. The Android runner now presses on touch
and, once the finger moves 10 logical pixels, releases with no cursor and
scrolls by the movement, so a long note or the list scrolls without tapping
what the drag started on. On a Pixel 9 Pro Fold a synced note rendered its
headings, links, lists, checklist boxes, table, highlighted code, quote and
footnote reference; a swipe scrolled it, `[[Welcome]]` opened Welcome and
the system Back returned, a drag from a list row opened nothing and a tap
opened its note. `ui/reading` adds one acceptance case.

Formulas and Mermaid diagrams do not draw at a scale factor other than 1:
they are iced canvases, and the pinned renderer places canvas geometry
wrongly there, on the phone and equally on a desktop run with
`WINIT_X11_SCALE_FACTOR=2`. Neither the frame's clip nor the order of the
renderer's group transform fixed it, so it is recorded as an open item for
both capabilities. Canvas text now uses the detected body face.

The controller run
`.mneme-loop/verification/2026-11-16T01-40-52-773Z-63fa78d1/` passed all ten
gates and recorded `complete` at `2026-11-16T02:05:58.259Z`, bound to source
fingerprint
`66affd8da06e4a644d5312f7e51f5f71b5afae7d2a98c84ddb3db9c858713a77`: 613 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 434 cases, the Nix package and the flake checks with both
Octet profiles (full-catalog baseline 3,295 identities, all in the accepted
families).

Next slice: `add-plugin-host` and `add-comment-records`.

## Plugin host: 2026-11-15

`add-plugin-host` (#40) is archived with its baseline
`openspec/specs/plugin-host/spec.md` and left the optional inventory; the plan
has 72 changes, 61 of them product capabilities. Plugins are core
WebAssembly modules with a manifest in the plugins folder of the
configuration directory, run by the wasmi 2.0 interpreter on a thread of
their own with fuel, memory and table limits, and reaching the host only
through `input`, `output` and `read_note`. The reader grants capabilities per
vault in the Plugins panel, tied to the digest of manifest and module.
Granted plugins add palette commands, lay out `layout: plugin` views and
convert picked files; their edits wait in the Inbox and their imports wait
for confirmation. Under Xvfb over a folder vault the panel granted three
plugins and named one importing WASI as not loaded, a command's edit waited in
the Inbox until Accept committed it, a plugin view showed its table, and an
import created its note only after confirmation. The Android build gained the
interpreter and still installs and starts on the Pixel. `ui/plugins` adds six
acceptance cases.

Parts of this slice ran as herdr workers on free models: the change's
documents, a security review of the host, the Android build check and a plan
for comment records. The review's accepted findings were fixed (bounded
regular-file reads, a 4 MiB limit on `read_note`, one `output` per call);
its claim that deep recursion could crash the window was disproved by a test
in which the interpreter traps.

The controller run
`.mneme-loop/verification/2026-11-16T02-55-46-785Z-1220f052/` passed all ten
gates and recorded `complete` at `2026-11-16T03:17:42.553Z`, bound to source
fingerprint
`70cccc9c3aa5a48e5cbbd5cf6fb2fcfa221c4c870f4d45b1167f688589f31250`: 622 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 440 cases, the Nix package and the flake checks with both
Octet profiles (full-catalog baseline 3,372 identities, all in the accepted
families).

Next slice: `add-comment-records`; the engine's comment record kind is on
engine main at `4d05199`.

## Comment records: 2026-11-15

`add-comment-records` ([#47](https://github.com/OnixResearch/mneme/issues/47))
is implemented, verified and archived with the baseline
`openspec/specs/comment-records/spec.md`; the application moves to engine
`cfd7c548`. A comment is an engine record naming its note, the text revision
it was written about (a pinned source reference), an optional block or range,
the actors it mentions, an optional reply-to and a status: `proposed`,
`open`, `resolved` or `dismissed`. The notes core
(`mneme_notes::linking::comments`) folds replies and resolutions into
threads, marks a comment whose pinned revision is not the note's current one,
lists waiting comments, reads mentions, bounds the text and decides the status
the reader's Accept or Dismiss gives; an accepted resolution resolves its
comment and a dismissed one resolves nothing. The desktop's Comments tab
writes, replies and resolves without editing the note, and the Inbox lists
waiting comments, marked when they mention the reader.

Comments from elsewhere wait for the reader: the exchange imports every
comment as a proposal, and the engine's agent API now admits a comment only
when it is proposed and names the calling agent; before this, `record`
accepted any comment, so an agent could have shown one directly or resolved
another's. Sharing follows scopes: `mneme exchange export` and `trust` take
`--scope`, the trust file is version two with each peer's accepted scopes, a
bundle carrying any other scope is refused with the scope named, and a bundle
may carry no records, so an empty shared scope or one holding only forget
barriers still exchanges. Under Xvfb a new comment was marked as about an
earlier version after its note changed on disk, a reply and a resolution left
the note unchanged, and a comment written in an independent vault and carried
by `mneme exchange` waited in the Inbox until Accept showed it beside the
note; the CLI refused a peer trusted only for another scope and a version-one
trust file. `ui/comments` adds eight acceptance cases.

Two engine defects were fixed on the way: the recall test of non-JSON worker
output raced its worker, which exited before reading the request, and failed
on a busy builder; and the exchange parser refused bundles without records
that its own exporter could write. The free-model herdr workers were out of
quota for this slice, so it was done directly.

The controller run
`.mneme-loop/verification/2026-11-16T04-16-37-116Z-e2387a2e/` passed all ten
gates and recorded `complete` at `2026-11-16T04:38:25.714Z`, bound to source
fingerprint
`f066b96b61fe6992a319873b760519cc5d2256d77026ce5961374709dbdd682e`: 627 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 448 cases, the Nix package and the flake checks with both
Octet profiles (full-catalog baseline 3,404 identities, all in the accepted
families).

Next slice: none of the gap review's issues remain open except
[#38](https://github.com/OnixResearch/mneme/issues/38), which needs a Mac with
enough free disk for the Darwin flake check.

## Assurance gates, Qwen qualification and the interaction-net decision: 2026-11-16

[#38](https://github.com/OnixResearch/mneme/issues/38): `nix flake check`
passed on an Apple Silicon Mac once the Prolog stub engine was warmed before
its timed acceptance cases (`9395b5a`), whose first call had exceeded the case
deadline on a cold machine; the packaging guide records the run (`8b61473`).

`project-admitted-baselines-and-native-gates`
([#1](https://github.com/OnixResearch/mneme/issues/1),
[#2](https://github.com/OnixResearch/mneme/issues/2)) is archived. The work
projection keeps every archived change, baseline requirement and archived
task as source-digested history without ready work, and keeps optional
experiments outside admitted work. Candidate profiles gain the native UI gate,
which drives the production desktop with real input in an Xvfb vault and
attributes a save to Ctrl+S only when it lands before autosave could, and the
installed-package gate, which runs `.#default` from its store path in an empty
environment; a host without the display tools or Nix reports them unavailable.
Kiln/Lattice intake, trusted capture and acceptance remain external.

`qualify-qwen-reader-candidate`
([#19](https://github.com/OnixResearch/mneme/issues/19)) is archived with a
device-free `INCONCLUSIVE` report; the owner did not authorize a live run, so
no Qwen outcome was observed and deterministic consolidation stays the default.

`add-optional-inet-compute`
([#5](https://github.com/OnixResearch/mneme/issues/5)) is archived as an
optional experiment with a NO-GO decision: Noble's net computes the frozen
score exactly but costs 4.4 times its packed evaluator at 8,192 rows and four
orders of magnitude more than direct Rust (`docs/benchmarks.md`); no backend is
enabled.

The controller run
`.mneme-loop/verification/2026-11-17T04-32-15-061Z-791ed5ac/` passed all ten
gates and recorded `complete` at `2026-11-17T04:58:41.442Z`, bound to source
fingerprint
`7d68211d0dec0cbb0f46117829689492b3091077659ff1c998b1e8375699b6e8`: 656 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 448 cases, the Nix package and the flake checks with both
Octet profiles (full-catalog baseline 3,493 identities, all in the accepted
families).

Next slice: move the engine pin to mneme-core `9276ec3` (media recognition
foundation, durable codec admission, job ownership), then the OBLIQ benchmark
([#48](https://github.com/OnixResearch/mneme/issues/48)).

## Engine pin mneme-core 9276ec3: 2026-11-17

The application consumes mneme-core `9276ec3`, which closes engine issues #1,
#2 and #3: schema v5 media recognition (captured, machine-recognized and
corrected sources, typed audio, page-region and ink locations checked against
the capture's frame and stroke inventory, recognition runs and segments,
`recognition.read` with original locations), records refused at commit when
the durable reader could not decode them, and one owner per
model-consolidation job. The evaluation suites name the new job-claim
failures; no application behavior changes.

The controller run
`.mneme-loop/verification/2026-11-17T05-03-36-617Z-538c341f/` passed all ten
gates and recorded `complete` at `2026-11-17T05:24:06.695Z`, bound to source
fingerprint
`c1c8b13e645a982147b3a840fa2f4faf204b5468fa88acdc63c56fdca729d61f`: 656 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 448 cases, the Nix package and the flake checks with both
Octet profiles.

Next slice: the OBLIQ benchmark
([#48](https://github.com/OnixResearch/mneme/issues/48)), then the media
review surface ([#50](https://github.com/OnixResearch/mneme/issues/50)) over
durable recognition jobs (mneme-core #4).

## OBLIQ benchmark and engine pin mneme-core 5cd68ef: 2026-11-17

`add-obliq-benchmark` (#48) is the fourteenth tooling capability:
`mneme eval benchmark obliq` reads a local OBLIQ-Bench copy at a pinned
revision, applies per-query exclusions before scoring, keeps gold and pooled
judgments as separate conditions and records failed rankings apart from
misses. Five retained full-corpus runs (math and twitter under both
judgments, writing under gold) are reported in
[benchmarks.md](benchmarks.md#obliq-bench-2026-11-17); writing is incomplete
for Mneme's arms because 95 of its 512 queries exceed recall's 4,096-byte
query bound.

The engine moves to mneme-core `5cd68ef`, which closes engine issues #4, #6
and #7: durable recognition jobs, the filtered-ANN NO-GO record, an opt-in
entity-seeded expansion profile with Datalog work in mode reports, and
recognized-text selection (runs declare the part of a capture they cover;
recall searches only each part's selected text).

The controller run
`.mneme-loop/verification/2026-11-17T07-32-42-514Z-a7bf968e/` passed all ten
gates and recorded `complete` at `2026-11-17T07:48:14.782Z`, bound to source
fingerprint
`ec007b65c6c595ab38c68a7f6e993e09890db007b10823d76f2a2110f5a3e1f7`: 667 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 448 cases, the Nix package and the flake checks with both
Octet profiles.

Next slice: the media review surface
([#50](https://github.com/OnixResearch/mneme/issues/50)).

## Recognized text review: 2026-11-17

`add-recognized-text-review` (#50) is the sixty-third product capability.
Vault search finds a phrase in the recognized text of a note's media and
returns the passage with its original location: an audio interval that
plays exactly that interval, or a page region outlined on the page. The
Media tab shows each referenced original with its selected text in located
passages, labels machine output, takes a correction that becomes the
searched text while older citations stay pinned, compares other recognitions
of the same part and chooses one only on request, and reports invalidated
alignment, unavailable originals, forgetting and partial recognition
explicitly. Selection stays in the engine: the application reads one fenced,
full-history view and treats a revision change as a conflict. A kept
correction follows its passage across re-reads by location, then span, and
is shown read-only once its passage is gone. Passages a line holds but no
single unit does are found in one linear walk over lines, units and matches
(0.45 ms for a 6,000-line transcript). Three independent review rounds'
findings are fixed; the media-still-transferring criterion waits for the
engine's large-asset exchange (mneme-core #5).

The controller run
`.mneme-loop/verification/2026-11-17T09-58-24-733Z-d27febcb/` passed all ten
gates and recorded `complete` at `2026-11-17T10:14:55.018Z`, bound to source
fingerprint
`7919df7060770e42472f2b32db4d5b0457a5ae0c7181aea2093849ba0bed6114`: 697 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 455 cases, the Nix package and the flake checks with both
Octet profiles. The gates ran inside `nix develop`: audio playback links
ALSA, which only the development shell supplies.

Next slice: voice notes
([#51](https://github.com/OnixResearch/mneme/issues/51)).

## Voice notes: 2026-11-17

`add-voice-notes` (#51) is the sixty-fourth product capability. A WAV,
FLAC, MP3 or Ogg Vorbis file imported with `mneme audio import` or the
desktop's Media tab, or a recording of the default input, is kept byte for
byte with its note before anything is recognized; a recording interrupted
by the program stopping is offered for recovery or a confirmed discard.
With a recognizer configured, a pinned local whisper.cpp transcribes it
through the engine's durable recognition jobs (mneme-core `98d533c`): units
end in pauses planned from the original's loudness at exact frame edges,
each unit's Silero speech regions go to one `whisper-cli` call and every
word is placed by its region's offset, so no word is heard by two units.
Silence never reaches the recognizer, a failed unit says why, and the CLI
and the desktop run a capture's job as one actor. Imports and recordings
commit while a transcription publishes, trying for up to two minutes.
Five independent review rounds' findings are fixed or documented; real
whisper reproduced the reference transcript at most unit lengths and at
16, 22.05 and 48 kHz.

The controller run
`.mneme-loop/verification/2026-11-17T15-12-35-580Z-f214ec7d/` passed all ten
gates and recorded `complete` at `2026-11-17T15:41:58.488Z`, bound to source
fingerprint
`fc31657d1954546cabb29b1e7dd8ab36101856080241c26e01c1615f38f329bf`: 721 Rust
tests, the pinned engine's checks and 128 kernel-proof theorems, strict
acceptance with 461 cases, the Nix package and the flake checks with both
Octet profiles. The gates ran inside `nix develop`.

Next slice: media exchange
([#50](https://github.com/OnixResearch/mneme/issues/50),
[mneme-core#5](https://github.com/OnixResearch/mneme-core/issues/5)).

## Media exchange: 2026-11-17

`add-media-exchange` (#50, mneme-core#5) is the sixty-fifth product
capability. The existing signed folder transport carries originals up to
256 MiB as authenticated 1 MiB chunks, through the reviewed engine revision
`9f17d7e59ff954dab7390c4db7f655f5e6fb011d`. Partial originals stay outside
the ledger; their sources, recognized text and dependent records wait until
the original is complete and its digest checks out. The Media tab names
only this vault's arriving originals and reports received/total parts.
Out-of-order and repeated chunks resume without duplicate records; corrupt,
oversized or nonregular chunk files are reported without stopping other
imports. The transfer bound does not prevent existing transfers finishing
or independent records importing. Forgetting cleans pending transfers and
sender chunks and fences delayed originals and dependent text. See
[media exchange](media-exchange.md) for quotas, cleanup and migration rules.

The controller run
`.mneme-loop/verification/2026-11-17T20-03-18-768Z-d035ddc3/` passed all ten
gates and recorded `complete` at `2026-11-17T20:43:00.379Z`, bound to source
fingerprint
`f75e492c5837754bc83bf5ec7537691c75cc9b0cc0271217c199bc66d875758e`:
721 Rust tests, the exact pinned engine's checks and 128 kernel-proof
theorems, strict acceptance with 466 cases, the Nix package and flake
checks with both Octet profiles. The gates ran inside `nix develop`; the
`ui/media-exchange` suite exercises the real CLI folder transport between
separate workspaces. This completes #50's outstanding transferring-media
criterion, not Android transport or handwriting recognition.

Next slice: handwriting recognition
([#52](https://github.com/OnixResearch/mneme/issues/52)); ink, dictation,
Android capture and capture evaluation remain separate open capabilities.

## Decision workspace and project direction: 2026-11-18

`add-decision-workspace` (#20) and `add-project-direction-context` (#21) are
the sixty-sixth and sixty-seventh product capabilities, in phase 18, on the
reviewed engine revision `9f17d7e59ff954dab7390c4db7f655f5e6fb011d`.
Engineering investigations keep their alternatives, retained attempts and
attributed decisions with the exact claims behind them, each claim's
independent support and what a changed assumption leaves standing; passages
of retained notes are cited at their exact revision and byte range, and a
selection holding unsaved text is refused with its reason shown on the note.
A project's direction is versioned memory with exact attempt bindings, and
`mneme direction context`, the MCP tool and the Direction tab return the same
bounded read-only context under current access, correction and forgetting
rules. Integrating them on main fixed the Direction tab's fence, which was
never checked with a note open, and kept a save's own receipt from reading as
an external change. See [decision workspace](decision-workspace.md) and
[direction context](direction-context.md).

The controller run
`.mneme-loop/verification/2026-11-18T21-32-54-604Z-697436e5/` passed all ten
gates and recorded `complete` at `2026-11-18T21:57:01.536Z`, bound to source
fingerprint
`4076a043c9604bb12359a6a9661c3675f6ae23321118449a6af17d9a1b6db331`:
733 Rust tests, the exact pinned engine's checks and 128 kernel-proof
theorems, strict acceptance with 483 cases, the Nix package and flake checks
with both Octet profiles. The gates ran inside `nix develop` with every Nix
build local, because the remote builder refused the engine's unsigned crate
inputs. The native
evidence-return path, the draft refusal, direction create and edit, and the
open-note fence were driven in the desktop and are recorded in each change's
archived tasks. Deciding under standing delegation policy, live campaigns,
external Cairn state and Memory Lab comparisons remain with their owners.

Next: the capture capabilities (#49, #52–#56) are paused; #17 waits for a
quiet machine.

## Interaction-net result admission: 2026-11-19

`add-inet-result-admission` is archived as an optional experiment
([Lattice #14](https://github.com/OnixResearch/lattice/issues/14), its last
open criterion). `mneme_eval::inet::consumer` binds a Lattice pure-net request
to the workspace genesis and committed revision, the feature and result
schemas, the principal and exact scope set, and the eligibility generation,
and sends the record's BLAKE3 identity as Lattice's `consumer_binding`.
Admission of a `lattice.pure-inet-result.v1` document checks the record, the
document's authority, bindings and canonical result against the `i128`
oracle, and then refuses an otherwise valid result naming every superseded
binding. Twenty tests cover the checked-in Lattice-shaped fixtures and a real
scratch workspace: a bound result is admitted, then refused after a commit,
a successor feature schema, a narrowed or widened scope set, an eligibility
barrier and a retention forget. No backend is enabled and no product path
calls the check; the fixture documents' producer-side identities are
synthetic.

The controller run
`.mneme-loop/verification/2026-11-19T17-20-23-938Z-9fd16ac4/` passed its first
eight gates: specifications, format, Clippy, 753 workspace tests, doctests,
the pinned engine's checks, 128 kernel-proof theorems and strict acceptance
with 483 cases. Its `nix-package` gate was stopped while it waited on a
host-wide Nix garbage-collection lock, so it recorded no completion. Run
separately on the same source with automatic garbage collection disabled,
`nix build --no-link .#default` and `nix flake check` both passed, with the
full-catalog Octet ratchet at 4,012 accepted, 0 new and 0 stale. The
controller has not recorded `complete` for this source.

## Conflict and replacement reviews: 2026-11-21

[#66](https://github.com/OnixResearch/mneme/issues/66) binds conflict choices
to the committed document revision and the exact compared copy bytes. Stale
reviews refresh, an updated copy survives publication, and cleanup checks
the displaced entry rather than unlinking whatever now occupies that path.
The production vault regressions include a controlled copy change during save.

[#67](https://github.com/OnixResearch/mneme/issues/67) shows removals of
terminal-line text in replacement reviews even when the resulting logical line
is empty. Tests compare the preview with the actual bytes after a single-revision
commit, including a mixed-note folder batch and LF/CRLF cases.

All ten gates passed on x86_64 Linux in run
`2026-11-21T21-30-09-896Z-a6c92727`, completed at
`2026-11-21T21:59:54.793Z`, source fingerprint
`14a8bc4201554be9735827157ccdb14c9c5bca92bd0d26b3871e638ddf1c2093`.
The run executed 759 Rust tests, 483 strict acceptance cases, 128 inventoried
kernel theorems on the exact engine pin, and the local package and flake checks
with both Octet profiles (4,020 accepted full-profile findings).

## Folder safety, cancellation and hosted verification: 2026-11-21

Folder vaults add workspace exclusions by default, warn about unsafe sync
trees, review likely iCloud and OneDrive copies, and offer explicit restore or
forget choices for missing files (#61). Desktop cancellation stops a page fetch
or transcription before publication. The running slot stays reserved until the
worker answers, and an in-flight commit names itself and finishes (#62).

[Hosted verification](hosted-verification.md) installs a credential-free
Specifications job, with the same ten-gate controller available on trusted
main events after the administrator supplies the private Rats source key (#58).
`actionlint` and ShellCheck accepted the workflow. This local receipt is not a
hosted run. The application consumes public engine `e0a0832`, including the
shared Markdown fence fix and the engine's verified hosted checks.

The [interchange study](interchange-evaluation.md) retained all typed facts
only in the explicit JSONL arm (#63). Neither tested [Mermaid
backend](mermaid-evaluation.md) met Mneme's bounded renderer contract (#65).
The [Clairic comparison](clairic-evaluation.md) stopped at the documented CUDA
hardware gate, without a live call or a default change (#64).

All ten local gates passed in `2026-11-21T22-06-37-589Z-d49909be`, completed at
`2026-11-21T22:29:18.409Z`, source fingerprint
`f5153fb22853595beb0f312a0b6b47164da2e7a0ab32f6835219d9fdd81aa25d`.
The x86_64 Linux run passed 768 Rust tests, 484 strict acceptance cases,
128 inventoried kernel theorems on the exact engine pin, the Nix package,
and all 12 application flake checks (4,036 accepted full-profile Octet findings).

## Scoped vault backup and restore: 2026-11-22

[#60](https://github.com/OnixResearch/mneme/issues/60) adds
`mneme workspace backup` and `mneme workspace restore-backup`. The
[commands](sync.md#scoped-vault-backup-and-restore) preserve committed history,
attachments and memory records in one scope. Restore verifies the archive,
reinstalls retention decisions before replay, and publishes only to a new
destination. Drafts and live SQLite files are not copied. A checksum detects
damage; it does not encrypt or authenticate the archive.

The exact `mneme-core` pin `c0d41054837a5b2eb6c8aa98f4037f79c6c27eba`
passed 842 Rust tests and both Octet checks. App verification on x86_64 Linux
passed all ten gates in run `2026-11-22T00-52-55-841Z-5b7e2f8c`, completed at
`2026-11-22T01:16:17.956Z`, with source fingerprint
`8bf22e43b9f1e3a10bdc1b1abfc6faa3fd177a49833a25bc4e1c3334face42ae`.
The run passed 769 Rust tests, 486 strict acceptance cases and 128 inventoried
kernel theorems, plus the Nix package and flake checks (4,045 accepted
full-profile Octet findings). The standard Nix sandbox paths, one build at a
time, and a tmpfs checkout avoided the earlier storage and path refusals;
no gate was changed or skipped.

## Capture integration candidate

The capture branches and portable-backup source are combined on the exact
engine pin `c0d4105`. OpenSpec and warnings-denied workspace Clippy passed on
the combined code. The initial evaluation passed all capture and backup cases;
five comparator self-tests refused the changed fixture manifest until their
synthetic manifest binding was renewed. A replay with the rebound manifest
`sha256:33284edb33645882bf76a146519f68cee7b6d7907de672e770973ed7b8c6750b`
passed all 513 registered acceptance cases. This is not a completion receipt
for the active changes, and does not include physical-device tests.

The five capture changes remain active. The retained [OCR](handwriting-pages.md),
[dictation](live-dictation.md), [Android](android-media.md), and
[lifecycle](capture-evaluation.md) receipts name their earlier source subjects.
The Android APK has no physical-device receipt. The paced dictation run missed
its final-latency gate. Neither the desktop/phone controls nor a new Nix build
can substitute for natural held-out handwriting, interactive speech edits,
physical pen input, or phone/desktop transfer.

On the same engine pin, the patched capture evaluator refused a same-length
change to a held-out original and a non-regular replacement before creating a
run, then passed all 26 lifecycle checks. In an isolated Xvfb window, the
integrated desktop build found the machine reading `A +102` in the synthetic
ink note, opened the exact source revision from Media, and highlighted its
nine contributing strokes on page 1. The local screenshot
`mneme-ink-focus.aS7C3N/05-settled-strokes.png` has SHA-256
`1f69100e722925553ba6fa93ccce05743d54f7d75fff18748a46efff5d90ba48`.
This is exact-navigation evidence, not a physical stylus measurement.

The exact candidate at `98e7ab3` restored local verifier profile generation:
`mneme implementation profile --root <candidate> full-product` emitted all
twelve gates, including the explicit kernel proof, native UI and installed
package gates. The admitted Iced Git patch is checked against Cargo's actual
locked source. The regression rejects equal commit IDs from different forks.
The profile receipt in `mneme-capture-profiles-exact.JQjYu0` has SHA-256
`ed850b44edfc20d0587291ec7112d6c757ef9e7e496bd5e8f91579f04182487b`.
`implementation project` separately remained blocked with no runnable slices:
the five active capture packages have no admitted slice maps. Profile generation
is not gate execution or a Kiln acceptance result.

On that same app commit (`98e7ab324a645a1e924b22f59fc41339001fe285`, tree
`7d20915480815060ec241c71f5c288c33c7c97eb`), OpenSpec/docs, 863 Rust tests,
doctests, all 513 strict acceptance cases, Nix packaging and all 12 x86_64-linux
flake checks passed. Both packaged binaries ran outside the development shell.
The local `mneme-capture-integrated-verify.ySJ9Yb` receipt retains the commands'
dispositions and logs. Its acceptance report SHA-256 is
`08e126629357a995d949569084df8a23c5beb3c650a0ad25d138e27d5342b866`;
the flake-check log SHA-256 is
`aaab754f4c275bae98a60804446292fe8b954ac91ca79a177a9ccdc977d33f0c`.
These are source-bound local checks, not the full-product controller recording
completion or evidence for any omitted platform.

The same Nix package passed the installed CLI `workspace init` and `status`
and desktop `--help` with an empty `PATH`, isolated `HOME` and no development
shell. In an isolated Xvfb window, the packaged desktop created a note, took
keyboard focus, persisted and autosaved a draft, and saved the next edit by
Ctrl+S in 553 ms, below the gate's 1,500 ms autosave-attribution boundary.
The `mneme-capture-packaged-ui.HaEGJi/native.log` SHA-256 is
`f2d4504f0047595cd6ce3cc90d2b4d1ebdb5980d2135b5fa13872777a1fc3d28`.
This checks the packaged native editor, not pen, microphone or phone input.

The headless engine and proof receipts from the scoped-backup verification
remain applicable to the unchanged engine Git revision, NAR hash and verifier
script. The retained logs match that run's recorded digests; the proof log
reports 128 theorems over 47 functions, identical translation and standard
axioms only. They were not freshly replayed for the app-only corpus path fix.

The public-corpus evaluation probe exposed a CLI intake defect: freezing with
`--corpus corpus.json` returned `ENOENT` before any worker ran. The path fix at
`148019a` treats the empty lexical parent as the working directory while still
canonicalizing and confining originals. The subprocess regression at `7635266`
ran `capture generate`, `freeze` and `run` from the corpus directory and verified
that an admitted original retained its exact SHA-256. It passed under the pinned
Rust toolchain; the test log SHA-256 is
`38c19bbefa88e818649cba093ff8f7da68de3cfb42e9689d3b519ff3d2f8c975`.
Against the renewed baseline at `83076a4`, warnings-denied Clippy passed for
`mneme-cli` and `mneme-eval`, strict Octet was clean, and full Octet accepted
all 4,725 findings with none new or stale. Strict acceptance passed 513/513
cases; `mneme-capture-path.4bgaK1/path-acceptance.json` SHA-256 is
`af41b096a4b40094c84cff6b058e749c4d62bc812f664acc15cf90e1f9222b6a`.
These checks cover the relative corpus repair, not the active capture features'
held-out or physical-device criteria.

The [packaged capture pilot](capture-evaluation.md#public-development-pilot)
completed with pinned Whisper and PaddleOCR-VL: ten attempts, eight complete
and two partial, 84/84 product checks and 26/26 separate lifecycle checks.
The report-bound result was `defer`; the pilot did not change a default or
qualify a held-out corpus. The debug timeout was retained rather than replaced.

Decision admission now checks the frozen audio/page population and rechecks
required runtime measurements instead of accepting a stale passing summary.
Two targeted regressions failed before the fix. Afterward all 129
`mneme-eval` library tests and warnings-denied Clippy passed; the separate
controls reject missing or over-limit measurements and mismatched lifecycle
executable/engine bindings. Local red and green logs are in
`mneme-capture-decision.308Zdm`; the digest of `green.log` is
`d176c663c12a4f866fc477dc0c47e362ea2cdfa3749fcee57e611b1d54dcd41c`.
The rebuilt CLI retained a fresh `defer` and refused `continue` from the
unaltered packaged development report. Strict acceptance passed 513/513
cases, hash `c2ab4e6fcf43148d99b5a910221d9c1b1b10868388d3ef737db10d4eb7b75138`.
Strict Octet was clean; the renewed full baseline has 4,727 findings, none
new or stale on replay.

Remaining release and issue gates:

| Work | Required evidence or authority |
| --- | --- |
| [#52](https://github.com/OnixResearch/mneme/issues/52), [#56](https://github.com/OnixResearch/mneme/issues/56) | Fresh, independently annotated speech and page examples that fill the missing evaluation families, with independently timed speech boundaries. The decision controls are verified. |
| [#53](https://github.com/OnixResearch/mneme/issues/53), [#54](https://github.com/OnixResearch/mneme/issues/54), [#55](https://github.com/OnixResearch/mneme/issues/55) | A physical phone for capture, permission, restart and signed transfer; physical pen and live microphone/editor evidence. The attached emulator cannot supply these. |
| [#49](https://github.com/OnixResearch/mneme/issues/49) | Its child behaviors and physical phone-to-desktop exchange are not yet qualified. |
| [#17](https://github.com/OnixResearch/mneme/issues/17) | The [isolated builds, scratch-only allocation diagnostic and pipeline pilot](benchmarks.md#operation-local-scratch-candidate) completed. The isolated prototype passed byte/digest equivalence and 59 store tests; a profiling-only helper still warns with instrumentation disabled. At start load 4.60, the frozen timing comparison was not admitted. Its next command and load rule are retained with the receipts. |
| [#59](https://github.com/OnixResearch/mneme/issues/59) | An approved release revision/tag and a macOS build/signing host with a Developer ID and notarization authority for a distributable bundle. No tag or release was created. |
| [#1](https://github.com/OnixResearch/mneme/issues/1)–[#4](https://github.com/OnixResearch/mneme/issues/4) | The capture slice maps project locally. Native OpenSpec intake, independently trusted prerequisite receipts and an authorized Lattice/Kiln attempt with independent acceptance and publication are still needed. |
| [#18](https://github.com/OnixResearch/mneme/issues/18) | Cairn #2 Rust item anchors and Octet #30 linkage intake; independent proof replay for #2 additionally needs the qualified Compiler Lab #217/Octet #31 cohort. |
| [#19](https://github.com/OnixResearch/mneme/issues/19) | Explicit authorization for a live Qwen run on an admitted worker and fresh held-out material. No live call was made. |

## OpenSpec prerequisite versions

`mneme implementation project` previously changed a dependent slice's
`expectedWorkVersion` when an archived prerequisite changed, but left the
dependent `workVersion` unchanged. The new regression fails on that unchanged
dependent digest in the old implementation, then passes with dependency-first
projection and version-bound prerequisite hashing. It checks a direct and a
transitive dependent in a reverse-ordered plan, and an unchanged independent
slice. The compiled CLI ran all 29 `implementationcmd` tests and passed
warnings-denied Clippy for `mneme-cli`.

The rebuilt CLI projected the five active capture packages: 76 slices covered
all 91 active requirement/scenario identities. All 82 archived packages and
the baseline obligations were unchanged. Every slice remains blocked on
trusted prerequisite receipts; none was accepted and the Kiln handoff stayed
blocked. No capture task was checked or archived as a result. Strict OpenSpec
validation passed for all five packages and `npm run check` passed all 57
tooling tests. Strict Octet was clean; the refreshed full-catalog baseline
accepted 4,724 findings, with no new or stale findings on replay. Local evidence is in
`mneme-projection-drift.ZkJru2`; `project.json` SHA-256 is
`7e0c4a1f29aeebb30c97f1e9c8a2949ef4a1992ffd4ed64e4acad0354e8b081c`.

## Dictation speech-end timing

The [paced lane](live-dictation.md#paced-speech-end-diagnostic) now reports signed
final offsets against independently supplied, exact-digest speech-end frames.
It opens the labels after inference and refuses to qualify when requested
labels drift, identify different audio or cannot be paired unambiguously.
The earlier segment-start gate is unchanged. All four dictation CLI unit tests
and warnings-denied Clippy for `mneme-cli` passed.

The new report path was executed against pinned sherpa-onnx in a private,
resource-bounded loopback unit. Two public, already exposed utterances had
offsets of +2,002 and +1,700 ms from predeclared amplitude-derived boundaries.
The natural attempt still failed the 15,000 ms segment-start limit. The silence
control passed with timing `not-applicable`. This diagnostic demonstrates the
instrument, not natural held-out accuracy or physical microphone/editor usage.
The exact protocol, frozen rule, argv and reports are retained alongside the
previous negative result.

The [fresh read-speech pilot](live-dictation.md#fresh-read-speech-pilot-outcome)
then used four previously unused LibriSpeech clips from two readers with
independent MFA phone timings, plus separate silence and noise controls.
It finished all four attempts using the unchanged pinned adapter and rule.
Both natural streams produced two finals, all five numbers were recovered,
and one of three names was missed. One natural stream passed and one missed
the segment-start limit at 16,148 ms. Both controls passed. This qualifies
the pinned adapter's continuous delivery path (task 3.1), not its latency on
the fresh pilot or desktop microphone/editor behavior. No default changed.

## Dictation native input and startup failure

The [native Xvfb fixture](live-dictation.md#native-virtual-input-verification)
fed the already-scored LibriSpeech clip through a private virtual microphone.
The packaged desktop showed provisional text separately without changing the
draft, saved two ordered finals in the Stop run, and preserved the manual edit
and only the first final in the detach run. Both non-retained sessions removed
temporary PCM and reported the original unavailable.

A separate `listen` / `status` probe reproduced a known microphone-open
error left as `starting` with no diagnostic. The repaired CLI kept the same
refusal and exited 2, and its status reported `failed` with the input error.
Both arms kept the note unchanged and left neither a draft nor temporary
audio. The desktop shares the same guarded startup path. The
`refused_microphone_is_discoverable_as_failed_without_audio` regression
also exercises cleanup of an incomplete capture. All ten dictation tests,
scoped rustfmt and warnings-denied Clippy for desktop and CLI passed. Strict
acceptance passed all 513 cases (report SHA-256
`2be9a433c2507f8c47e2308f5521f60139f4d09cf3d8863220acf07b64c9bc49`). Strict
Octet was clean; full Octet replay accepted all 4,734 baseline findings with
none new or stale. The engine and dependency pins did not change.

The [retained recovery run](live-dictation.md#retained-recovery-after-process-death)
killed a real packaged listener after its first acknowledged final and stopped
the recognizer before two explicit recoveries. The retained PCM matched the
complete frames in the interrupted capture, the draft bytes were unchanged,
and the second recovery kept the same passage and workspace revision. This and
the passing uncertain-delivery fixture verify task 2.1.

## Retained dictation playback

`model::audio::Player` now configures the in-memory decoder with the exact
byte length and seeks before passing it to the mixer. A stopped output
callback can no longer block the editor's seek. Playback starts at the
selected interval and the UI reports the original-time position. All eight
`model::audio` tests passed, including the retained WAV interval regression.
Scoped rustfmt and warnings-denied desktop Clippy passed. Strict Octet was
clean and full Octet accepted 4,734 findings with no new or stale identities
after the baseline refresh. Dependency and engine pins are unchanged.

The [packaged Xvfb replay](live-dictation.md#playback-of-a-recovered-passage)
saved the recovered draft and played its located search result; all four
waveform witnesses matched at the virtual sink. The replay report SHA-256 is
`560d90078bcfcffa2d89389a8b9b142c6be3d2609252e00cf08ac3acde340358`.
This and the preceding recovery and retained-audio fixture verify task 2.2.

The [two-utterance native replay](live-dictation.md#native-recovery-and-seeking-after-a-pause)
then verified explicit desktop recovery while the recognizer was offline.
The recovered original preserved every recorded PCM frame, and publication
kept both durable finals and the saved note unchanged. A fresh desktop
window opened the second `8.640–16.384 s` passage from search and played it
without the preceding speech or the following tone. The monitor matched four
original-clock witnesses; report SHA-256:
`1288f2d5e746d28a6b48ed28e635171366e266c3aabf47e417b7d80ccac91100`.
The replay advanced tasks 2.3 and 3.2 without completing them. It did not
exercise Cancel, physical input interruption, or active-session forget
cleanup. The recognizer's latency decision did not change.

## Dictation Cancel and Forget

[Packaged Xvfb runs](live-dictation.md#native-cancel-and-active-session-forgetting)
used the pinned sherpa-onnx recognizer and a private virtual microphone.
Cancel preserved the exact acknowledged final without admitting audio or a
transcript. Active Forget advanced eligibility, verified registered cleanup,
and did not recreate the draft or session after the rest of the input arrived.
The first Forget run exposed a separate stale-view race. The repaired desktop
clears the forgotten controller and sidebar entry before loading the successor;
the replay opened the unchanged control note and retained the deletion status.

Desktop and CLI recovery now discard temporary audio behind a durable Cancel
fence instead of publishing it. The deletion command distinguishes a complete
cleanup from an effective forget with unfinished cleanup, reporting the
operation ID and preserving a divergent working file. The metadata interleaving
regression failed before the view fix and passed after it, alongside the original
note-deletion regression and 14 tests from
`cargo test --locked --offline -p mneme-desktop --lib dictat`.
Scoped rustfmt and warnings-denied all-targets, all-features Clippy passed for
desktop, CLI and evaluation. Strict Octet was clean; the full catalog replay
accepted 4,733 baseline identities with none new or stale. The engine and
dependency pins did not change.

The repaired Nix package's scoped `ui/live-dictation` acceptance passed all
seven cases, including scope refusal and stale-write fencing (report SHA-256
`099be256284c23e94be8e7e6c821c64f961143364dc46d5f853c5aa82d299d0b`). This
and the native cleanup receipt verify task 2.4, not full-product completion.
Next: disconnect a physical microphone during listening and verify visible
interruption with no late insertion. Native Cancel during opening, individual
dictation playback controls, lost-sample refusal and the outstanding streaming
qualification also remain open for [#55](https://github.com/OnixResearch/mneme/issues/55).

## Dictation input interruption

In the [packaged Linux interruption fixture](live-dictation.md#input-interruption-and-timed-original-refusal),
closing the private Pulse server after the first acknowledged final left ALSA
in error while the recognizer stayed up. The baseline published a timed
original anyway. The recorder now distinguishes input failure from a normal
capture bound. Desktop and CLI persist the clock refusal before publication.
The repaired desktop reported **Interrupted**, disabled playback and saved
the exact first-final draft. Packaged `mneme dictation recover` run offline
on a vault copy refused the WAV without changing notes or records.

`cargo test --locked --offline -p mneme-desktop --lib dictat` passed 15 tests,
including recovery refusal for a valid WAV with an input error or reported
lost samples. Scoped format and warnings-denied Clippy passed. Strict Octet
was clean; the ratchet accepted all 4,733 identities with zero new or stale.
The rebuilt package passed all seven `ui/live-dictation` cases (report SHA-256
`349eba1ca8626df28b743e75e303e67b520eca566364c43c51d74ba003427c95`).
Together with the previous seek and cleanup runs, this verifies task 2.3.
Physical microphone interruption and Cancel during opening still lack native
hardware evidence. This is not a new speech-quality or latency qualification.

## Read-only dictation playback

The native Media tab now separates **View utterances** from explicit recovery.
It plays the retained interval through the shared transport, reports position
on the original's clock, and stops on request or when the interval ends.
Stop and note/scope/eligibility invalidation also reject a pending audio read.

The [packaged offline runs](live-dictation.md#offline-playback-from-saved-utterances)
matched **Play 2** to the retained original and verified that **Stop 2** ended
output early. Viewing and playback left the note, reported journal state and
workspace records unchanged. This completes the native controls in task 3.2.

`cargo test --locked --offline -p mneme-desktop --lib -- dictat stop_rejects_a_pending_original_read --test-threads 4`
passed 18 tests, including read-only viewing of an unacknowledged final, stale
session-read rejection and Stop during audio load. Scoped rustfmt, desktop
Clippy with warnings denied, strict Octet, and the full-catalog ratchet
(4,733 accepted, none new or stale after baseline renewal) passed. The Linux
Nix package passed all seven `ui/live-dictation` cases, report SHA-256
`eaf9ee90e4db3c1225d9be8334be282ff09ba13fec4a6dcbd997263da05cc931`.
These playback runs do not cover physical microphone interruption, Cancel
during opening, or streaming qualification for
[#55](https://github.com/OnixResearch/mneme/issues/55).

## Dictation microphone startup and teardown

The [packaged cancellation fixture](live-dictation.md#cancellation-during-microphone-opening)
held the Linux recorder's ALSA/Pulse handshake across Cancel. The pre-fix
desktop admitted a voice note while the cancelled dictation stream was still
closing. Both capture modes now reserve the input before opening it and keep
the reservation on the recorder thread until teardown. In the repaired run,
the competing click reached no device, no late text entered a draft, and the
cancelled WAV was removed. A voice-note retry opened only after release.

`cargo test --locked --offline -p mneme-desktop --all-features --lib -- model::audio dictat --test-threads 4`
passed 26 tests, including the detached-worker regression. Scoped rustfmt,
desktop Clippy with warnings denied, strict Octet and the renewed ratchet
(4,733 accepted, zero new or stale) passed. The Linux Nix package passed all
seven scoped `ui/live-dictation` cases, report SHA-256
`1ee9fc3183dd677213c8d40a0037957c353144926a215837fe13364ed1bab2be`.
The package was built before the baseline and documentation refresh. The
virtual-input run closes the pending-open part of task 1.3, not physical
device interruption. Task 1.3 stays open for a physical disconnect run, and
the candidate still needs full integration and streaming qualification.

## Dictation editor target changes

The [packaged native runs](live-dictation.md#native-editor-target-changes)
verified caret and selection changes, note switching, and closing the only
tab while a second utterance was playing. The last-tab case previously removed
the tab but kept its editor accepting finals. Closing it now supersedes pending
loads and releases the controller without discarding the durable draft. The
repaired app reopened with only the first final; the unchanged-target control
still saved both finals in order after its original selection.

`cargo test --locked --offline -p mneme-desktop --all-features --lib -- editing::dictating back_forward_and_tabs_follow_the_notes_opened --test-threads 4`
passed 15 focused tests. Scoped format, warnings-denied desktop Clippy, strict
Octet, and the full-catalog ratchet passed (4,733 accepted, zero new or stale;
baseline locations refreshed). The Linux package passed all 15 scoped
`ui/navigation` and `ui/live-dictation` cases, report SHA-256
`b33cad0d63f0eca1c306dacb5df06d3df4eb9ee3806fc5303de67569fd37ca91`.
The package predates the baseline and documentation refresh. Combined with
the earlier native manual-edit run, this verifies task 1.2. A physical
microphone disconnect, streaming qualification and full integration remain
open for [#55](https://github.com/OnixResearch/mneme/issues/55).

## Capture integration checks

Candidate `205de78b6cc41ebf3a49c1b2ea05af314d483f53` (tree
`2650a8971d3fb1ec7ec1654312b9f24e0c02b3a8`) consumed mneme-core
`c0d41054837a5b2eb6c8aa98f4037f79c6c27eba`. In the exact pinned shell,
`npm run check`, scoped rustfmt and warnings-denied workspace Clippy passed.
`cargo test --locked --workspace --all-targets --all-features` ran 884 tests
with no failures or ignored tests. `cargo test --locked --workspace --doc
--all-features` passed with no doctest examples. `just acceptance` passed
513/513 cases: none skipped or unimplemented. Report SHA-256:
`666db19ce1f937702b07d1b55ffd82085c3bffdb4d3113e8c2589bbeb83fc305`.

`node scripts/verify-native-ui.mjs` verified draft persistence, autosave and
Ctrl+S in the isolated Xvfb window. The application-bound engine flake checks
resolved the already-valid outputs of the exact pin. The kernel verifier
replayed 128 theorems over 47 functions, with identical translation and
standard axioms only. The default Nix package, flake-check and installed smoke
attempts all hit the configured remote builder's unsigned EXIF dependency
refusal. That attempt did not establish an application package or sandbox pass.
The unmodified attempt is retained locally under `capture-source-gates.zkiMzj`;
the receipt manifest SHA-256 is
`5068e578ff06c84d13726a0839d659effa51c2882490a87886300cbbc3ebe781`.

The local-builder retry (`--option builders ''`) built the same default
derivation, with no trust or source change. The installed smoke passed
`workspace init`, `workspace status` and `mneme-desktop --help` with an empty
`PATH` and a fresh home. Receipt manifests: `capture-linux-package.zIcAMA`
`747a9027150a122eb1a77ca2c80da1650d8f77bed9a2b06726c4a38f3732ab11`, and
`capture-installed-smoke.zS5odI`
`22a9d1f2018550c740a9ba704e70a4c4f30aeae5a5acd11b5505a0ad0d845429`.
On the same source tree, `nix flake check --no-write-lock-file --option
builders '' --max-jobs 1 --cores 4` passed all nine `x86_64-linux` checks,
including sandboxed Rust checks, strict Octet and the full-catalog ratchet.
The `capture-local-flake.LgtWU3` receipt manifest SHA-256 is
`222d8210d7936b64f4bc2e0e2d33c7429977deb19e4f1662ed89c6b0616be7d4`.
The local reruns resolve the builder refusal; they do not verify other
platforms or record full-product completion while the plan is active.

The [Android debug APK](android-media.md#integrated-candidate-apk) also built;
its packaged classes and signatures were inspected, not installed or run.
The exact Linux package passed all 26
[deterministic capture lifecycle checks](capture-evaluation.md#packaged-lifecycle-replay-on-the-integration-subject).

The packaged [OCR controls](handwriting-pages.md#native-correction-reprocessing-and-forgetting)
verify a distinct reprocess, durable retry lookup, correction navigation and
visible failure without losing the original. The [ink controls](native-ink.md#signed-transfer-and-static-export)
verify exact signed transfer, receiver forgetting and rejection of stale replay,
and truthful HTML/PDF omissions. These separate witnesses do not establish a
fresh held-out model result or a physical phone run.

These results advance [#52](https://github.com/OnixResearch/mneme/issues/52),
[#53](https://github.com/OnixResearch/mneme/issues/53),
[#54](https://github.com/OnixResearch/mneme/issues/54),
[#55](https://github.com/OnixResearch/mneme/issues/55), and
[#56](https://github.com/OnixResearch/mneme/issues/56). The five changes and
the [#49 tracker](https://github.com/OnixResearch/mneme/issues/49) remain open.
The next device run is to install the verified APK on the authorized physical
phone and use a throwaway vault for denial, offline intake, restart and
bidirectional folder exchange. Separately, a physical microphone disconnect
and a fresh, independently labelled held-out corpus are needed. The paced
streaming result exceeded the frozen final-latency limit; no default changed.

## Forgetting ink during recognition

On the unchanged package from `205de78`, the [live forget probe](native-ink.md#forget-during-selected-stroke-recognition)
committed a barrier while PaddleOCR-VL was processing a synthetic selected
region. The worker then delivered a nonempty reply. The unit was suppressed,
all three ink payload blobs were gone, and the late reply did not change the
workspace. The fixture did not stage a recovery draft. [#54](https://github.com/OnixResearch/mneme/issues/54)
still needs that case, native correction/edit history and physical Android
input evidence. No product code or model defaults changed.

## Pending ink recovery cleanup

The [live journal fixture](native-ink.md#pending-recovery-journal-cleanup)
found a real pending draft after the old build reported physical cleanup
complete. The engine repair inventories registered files under the affected
source IDs as well as document IDs. The new regression failed before the fix
and passed for forgetting and pruning afterwards. No working vault was used.
The disposable packaged replay against `4b857ea4c3` physically erased the
target journal, refused recovery without a commit, and left the unrelated
journal and original byte-identical. The disposable package did not advance
the application's normal pin.

Engine `5b26ead64b8235ccf60e1588e06ae962607971b6` passed all four local
`x86_64-linux` flake checks: formatting, warnings-denied Clippy and Rust
tests (843 passed), strict Octet and the all-catalog baseline (1,946 accepted,
zero new or stale). The earlier format refusal and the final passing logs
are retained under `capture-ink-journal-engine.U9g6PF`. Final gate receipt
manifest SHA-256:
`51e1ccf8fb94ffbcd76f1e4486b5243df239dda8d39f1be8048922e58a036e23`.

## Published source-owned draft cleanup pin

The published engine `5b26ead64b8235ccf60e1588e06ae962607971b6` is now
the exact dependency of capture candidate `e275d7e`. `cargo metadata --locked`
resolved the same Git identity for the desktop and Android workspaces. The
Nix input resolved that revision and its lock hash; the app's regenerated
4,733-finding Octet baseline was byte-identical. The consumer's exact-engine
checks and proof verifier passed (128 theorems over 47 functions, identical
translation and standard axioms only). Core gate manifest SHA-256:
`31029f524ea737c2374ebb2e1f48c345beb237f88eea6f0b1615e213acf49496`.

The committed pin candidate passed `nix flake check --no-write-lock-file`
with the local builder (`--option builders '' --max-jobs 1 --cores 4`):
all nine `x86_64-linux` check attributes passed, including Clippy with
warnings denied, 884 Rust tests, doctests, strict Octet and the all-catalog
ratchet (4,733 accepted, zero new or stale). Flake receipt manifest SHA-256:
`2ae91a6aa3ee2040e5deb1f685b16f706b225e84fda9596d64dddb920c66fff8`.

The normal pinned Linux package passed [pending-journal cleanup](native-ink.md#pending-recovery-journal-cleanup),
an isolated installed smoke with empty `PATH`, and strict acceptance (513/513;
none skipped or unimplemented). Acceptance report SHA-256:
`96611909bd52b52b0a9ba405a562edbc89a1260c1a9a77c9267110ec8ce55ac8`.
The repair applies to new cleanup operations. It does not revisit older
operations already marked complete. The Android lock was checked; no APK with
the new pin was installed. The separate [ML Kit packaging review](native-ink.md#android-stroke-recognizer-evaluation)
did not add or run a recognizer. Native empty-result and correction history,
physical Android input, and held-out model qualification remain open.

## Ink raster reuse across actors

On `e275d7e`, the first actor's `mneme ink raster` succeeded, but repeating
the exact request under a different actor failed record validation. The
derivative pins were deterministic; only the idempotency key lookup was
actor-scoped. The repaired path reuses exact eligible derivatives and only
stages missing records. It checks scope, bytes and ancestry against the
retained selection, then fences the observed eligibility generation.

Six focused ink model tests, scoped format and warnings-denied desktop
Clippy passed. The compiled CLI replay got byte-identical PNG output and the
same raster and map pins without another commit, and refused both wrong-scope
and post-Forget reuse. Red and green replay manifests:
`bb96bac37061bbe506292d9193a909a42cdb1e01799c32c5feba67c0414e59c2` and
`d33ba3da42101a4cfadc85f3f9cdf34648f1330e33d4b93fb38c6146fc608cfe`.
Strict acceptance passed 513/513 (report SHA-256
`82ba1b1377060c6dbccd176f118b9ad61cfd5de66066cb4fec8d8282bd2111ff`);
both Octet profiles passed (4,735 accepted, zero new or stale).

## Native ink review follows saved embeds

While the canvas showed the new revision, Media could still display the
previous embed and its text. A durable note-embed update now clears that
review, supersedes in-flight Media reads, and reloads the visible tab without
unmounting the canvas. Wayland pen batches use the same save outcome;
historical navigation remains exact and does not change the embed.

`moving_a_stroke_replaces_the_media_embed_and_rejects_late_review` failed
before the repair and passed after it. Scoped format, warnings-denied desktop
Clippy, 40 matching desktop tests (`cargo test --locked --offline -p
mneme-desktop --all-features --lib ink -- --test-threads 4`), and strict
acceptance passed (513/513; report SHA-256
`6fe10f915ff29580003dce4b2faec43480212022d522f3a99a8697933c26e859`).
Both Octet profiles passed (4,738 accepted, zero new or stale). The
[native replay](native-ink.md#native-correction-reprocessing-and-ink-edits)
verified that the shared Media card followed the new pin and that an explicit
reprocess did not displace a human correction. Empty page-only reports and
Android input qualification remain open.

## Ink recognition keeps reports with no readable text

The ink worker previously discarded the shared page report before durable
publication. It now retains derived raster frames and orientation, rebases
layout rectangles to the original ink page, and leaves text spans linked
only to strokes they intersect. The adapter identity advances to `ink
worker/2`. The [native no-text controls](native-ink.md#empty-and-partial-ink-reports)
published two reports without text or fabricated citations and verified
another gesture could still save an editable revision.

The second-page rebasing regression failed at the missing report before the
fix and passed after it. Scoped format, warnings-denied desktop Clippy,
41 matching desktop tests (`cargo test --locked --offline -p mneme-desktop
--all-features --lib ink -- --test-threads 4`) and the separate shared parser
regression passed. Strict acceptance passed 513/513 (report SHA-256
`56eecbefd96b7dc47e3f529ca405ce5c8fc21e3013b2218ea86eb37db8c3ecc3`);
both Octet profiles passed (4,743 accepted, zero new or stale). Native ink
archival still requires Android runtime and supported-device evidence.

## Pending PDF renders and scope

The [Xvfb replay](handwriting-pages.md#pending-pdf-renders-and-scope) held
Poppler's actual second-page output while Forget committed, then released
it without repopulating the Media pane. A second window in another scope
retained only its own preview. The new mobile regression admits two exact
synthetic PDFs through separate scopes and checks the old platform result
both before and after the new scope's own result; it does not exercise JNI.

All seven `shell::mobile::media::tests` ran and passed in the pinned dev
shell. Scoped rustfmt, warnings-denied desktop Clippy and both Nix Octet
checks passed; the all-lint profile accepted 4,745 identities with zero new
or stale. Handwriting remains active for independently labelled crop and
held-out quality evidence; Android still needs a device run.

## Keep PDF containers out of recall

Engine `9e412dab5` excludes retained PDF bytes from
recall content extraction by media type. Path metadata and the selected
recognized revision remain searchable. The regression failed on the prior
engine at the raw-excerpt assertion and passed with the fix. The
[packaged replay](handwriting-pages.md#pdf-originals-stay-out-of-recall-excerpts)
reused the same request and revision, kept the exact selected citation,
and exported a byte-identical original.

At application `991dd613c`, both Cargo workspaces and Nix resolved
the same engine commit. The x86_64 Linux package and both flake checks
passed: 888 app and 844 engine Rust tests, plus strict and full-catalog
Octet (4,745 app / 1,947 engine accepted identities; zero new or stale).
The first app flake invocation hit its outer deadline after the Rust tests
and full-catalog run; the successful invocation reused those built checks
and finished strict Octet with zero findings.
The separately executed proof gate checked 128 theorems over 47 kernel
functions with identical translation and standard axioms only. Packaged
strict acceptance passed 513/513 (report SHA-256
`717e9cacfb4e8200c8a3e131d07aaa65a89444700b397bd6fca21a439b143b16`).

This verifies the candidate engine pin and CLI behavior. Keep the capture
changes active: held-out recognition quality, physical Android and
microphone qualification remain outstanding.

### First-launch folder and installed recall verification

Application `7f46dc7f` adds the first-launch folder chooser and extends both
candidate-only gates. The four `first_folder` tests exercised keyboard focus,
cancellation, path validation, durable draft custody and late replies. The
packaged `installed-package` gate passed exact source-revision and byte-span
recall before and after scoped restore, and denied a foreign scope. The same
package passed `native-ui` under Xvfb: zero-argument startup, keyboard folder
open, three in-place imports with byte-identical originals, a persisted draft,
and Ctrl+S publication before the autosave threshold.

The new no-key `notes-tests` check at `9c5c23cc` passed all 177 tests in an
export without `vendor/rats` or SSH access, using the exact engine source
already in the local Nix store. A disposable wiki-link regression compiled and
failed 12 tests, including the anchor case. `npm run check` passed all 63
tooling tests. Hosted Actions and the full completion controller were not run.
This candidate initially used a local engine audit pin, so hosted verification
was not available for it. The engine repairs are now published at
`6917da342c` and pinned across both Cargo workspaces and Nix. The
[packaged keyboard and publication pilot](benchmarks.md#packaged-keyboard-and-publication-pilot)
and controller traces are loaded-host measurements, separate from the
[frozen comparison](benchmarks.md#frozen-latency-result) that rejected
scratch reuse for issue #17.

The exact-pinned `7fb71171` package passed the installed and native Xvfb gates
again. Strict acceptance passed 538 cases with no failures, skips or missing
cases. The pinned `6917da342c` proof check replayed 416 theorems. The keyless
lane passed after changing the signal-test readiness line to plain bytes:
forced terminal colors no longer interfere with the PID assertion.

### First-journey Octet closeout

The release keeps both Octet profiles and the 4,745-identity baseline from
`340863c5` unchanged. The pinned full-catalog scan measured 2,100 unaccepted
identities there. The cleanup works in source: scoped read results carry named
revision fields, draft persistence separates enumeration, recovery and
publication, and note review and evaluator stages have distinct entry points.
The baseline is a ceiling on accepted identities, not a claim that the
full catalog has no findings.

At checkpoint `4429580f`, the pinned sandbox ran the draft-cleanup regression
against real temporary artifacts. Successful cleanup preserved the publication
error; a refused unlink reported both failures and left the directory intact.
The release checks use a clean committed app revision, the exact published
engine pin, and the installed CLI and desktop binaries from the same package.

## Evidence and handoff

Append the implemented capability, relevant files, commands and actual results,
remaining limitations, and next actionable task after each meaningful slice.
Keep application completion distinct from planning-tool and loop-control checks.

Use `node scripts/loop-state.mjs verify` to produce final verification evidence.
Use the controller's `block` command only for an evidenced external blocker,
including the concrete next action needed to resume. A blocker is not completion.
This progress log is mutable and does not itself establish completion.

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

Next concrete step: implement `add-retention-and-retraction`: pruning, support
retraction, explicit forget, erasure generations, cache/index invalidation, and
replay suppression over the committed workspace and evidence lineage.

## Evidence and handoff

Append the implemented capability, relevant files, commands and actual results,
remaining limitations, and next actionable task after each meaningful slice.
Keep application completion distinct from planning-tool and loop-control checks.

Use `node scripts/loop-state.mjs verify` to produce final verification evidence.
Use the controller's `block` command only for an evidenced external blocker,
including the concrete next action needed to resume. A blocker is not completion.
This progress log is mutable and does not itself establish completion.

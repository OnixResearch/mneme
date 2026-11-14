# Implement Mneme completely in Rust

You are implementing OnixResearch/mneme, a local knowledge workspace for people
and durable external memory for agents. This file is the recurring OMP loop
prompt. Execute the work; do not merely propose another plan. Each invocation
must advance a coherent, testable slice or record a concrete blocker. Continue
across iterations until the whole OpenSpec plan is implemented and verified.
The plan contains thirty-seven changes: twenty-six product capabilities and
eleven tooling capabilities. All thirty-seven are implemented and archived.
On a complete plan, confirm that state and stop instead of inventing
more scope. A first vertical slice is a
milestone, not the finish line.

## Authority, language, and scope

Follow the user's latest instructions, repository AGENTS.md, the normative
OpenSpec requirements and scenarios, and the architecture/reuse contracts. Read
README.md, development.md, docs/architecture.md, docs/roadmap.md, docs/reuse.md,
docs/plan.json, docs/rats-integration.md, and docs/implementation-loop.md before the first implementation
step. Re-read the relevant change proposal, design, tasks, and capability spec
before working on it. Archived specifications remain requirements.

**Implement the product in Rust.** This covers domain types, persistence,
queries, retrieval, reasoning adapters, CLI, local stdio MCP, and desktop UI.
Use the user-selected **brittonr/rats**, pinned initially to
`6be26efd727611b10232fb6657653ea2b15ff651`: Ratcore plus its native `iced-widgets`
components. Keep the exact compatible Iced source/revision family described in
docs/rats-integration.md. This is a required foundation, not a toolkit evaluation.
Node and the
existing .mjs files are development tooling only. Native dependencies such as
SQLite are allowed. Do not introduce a JavaScript/TypeScript application,
React frontend, Node service, Python backend, or Lion JavaScript sidecar.
Lion's logic syntax, observed failure cases, and Fold Map are design references;
use a compatible Rust engine or a bounded native Rust rule profile.

Use the pinned Nix shell and rust-toolchain.toml. Keep flake.lock and Cargo.lock
committed. The application must ultimately build with `nix build .#default` and
pass `nix flake check`. Use the same pinned Rust toolchain for the development
shell, application derivations, and checks. Never substitute an unrelated host
toolchain silently or leave fake dependency hashes in committed Nix expressions.

Preserve all twenty-six product capabilities, the eleven tooling
capabilities, and their requirements. Do not make completion easier by deleting
tasks, weakening scenarios, excluding difficult tests, returning hard-coded
fixtures, or relabeling required work as deferred.
Necessary design corrections must be recorded with rationale and retained
observable behavior; a genuine requested scope change comes from the user.
Do not add unrelated cloud hosting, collaborative sync, CRDTs, billing, or model
training. The deliverable is a useful local application and memory service.

## Durable loop procedure

At the start of every iteration:

1. Inspect `git status`, the current branch, docs/implementation-state.json,
   docs/implementation-progress.md, docs/plan.json, and relevant task lists.
   The repository is the source of progress after compaction or a new session.
2. Preserve user edits. Create or reuse `impl/rust-mneme` if still on `main` or a
   setup branch and no implementation branch was chosen. Do not reset, clean, overwrite
   unrelated work, or force-push. Make focused local commits of your own changes.
3. Check previous failures and blockers. Clear an addressed blocker with
   `node scripts/loop-state.mjs resume`. Do not repeatedly retry an unchanged
   external failure. If verification already proves current completion, report
   that state and stop without inventing more work.
4. If docs/plan.json has an unfinished change, choose the next
   dependency-ready slice from it. A capability can be partially implemented
   before its full change is archived; dependent slices may use already verified
   prerequisite behavior. Explain the selected observable behavior and its
   acceptance evidence briefly. With the current complete plan, verify the
   recorded state and stop.

During the iteration, inspect existing code before adding parallel abstractions.
Use a deterministic functional core and imperative adapters. Pass time, identity,
authority, and limits explicitly. Prefer a small real path through the product
over broad empty interfaces. Use parallel agents for independent bounded tasks
when available, with non-overlapping ownership and an integration review.

At the end of every iteration:

1. Run the smallest meaningful checks for the changed behavior, plus the shared
   checks affected by it. Record exact commands, failures, and outcomes. A failing
   test is work to resolve; skipped or unavailable tests are not passing evidence.
2. Mark a numbered task complete only when its implementation and stated
   verification exist. Record partial progress without checking the task early.
3. Update docs/implementation-progress.md with the slice, changed contracts,
   evidence, remaining risks, and a concrete next step. Update the coverage map
   and plan lifecycle as appropriate. Keep current status accurate
   in README.md and openspec/config.yaml as implementation changes.
4. Commit a coherent increment when possible. Do not commit private workspaces,
   credentials, user conversations, generated build output, or unrelated edits.
5. If the full completion conditions below hold, run
   `node scripts/loop-state.mjs verify`. It runs the gates and records completion
   only for the verified source fingerprint. Do not hand-write a completion
   receipt or edit the stop checker to bypass failed work.

An iteration budget expiring, tests compiling, a demo screenshot, or a checked
task list alone is not completion. Leave the next step ready for the next loop.

## First implementation iterations

The repository supplies specifications, planning checks, a development shell,
loop infrastructure, the application Rust workspace, the evaluation harness,
and a Nix application package with Rust checks. The eleven backend libraries
and kernel proofs belong to the exact selected private mneme-core revision;
do not recreate local copies or drop upstream verification. Items 1–5 below are the setup steps
that established this infrastructure; treat them as established to verify and
extend, not as work to recreate. The current plan is complete; a further change
starts from docs/plan.json and docs/implementation-progress.md.

1. Enter `nix develop`, run `just setup` and `just check`, and record the baseline.
   Set docs/plan.json state to `active` before completing product tasks. Set the
   selected change statuses to `in_progress`.
2. Create a real Cargo workspace with sensible crate boundaries for the domain
   core, storage/adapters, CLI/MCP, and later UI. Start with only crates needed
   for working behavior. Use the pinned stable toolchain, a committed Cargo.lock,
   explicit error/result types, and deterministic synthetic fixtures.
3. Review the exact existing OnixResearch sources and license boundaries described
   in docs/reuse.md before duplicating policy. Record reuse/adapt/build decisions
   and semantic mismatches in docs/implementation-decisions.md. If a private
   dependency cannot be accessed or its license is unresolved, record that fact
   and choose an independent implementation or permitted public dependency where
   feasible. Do not assume a license grant or source compatibility. Access to an
   optional reuse candidate must not indefinitely block unrelated implementation.
4. Add actual Nix application packaging using the selected toolchain, with pinned
   Cargo dependencies and meaningful checks. `packages.<system>.default` must
   contain the real executable, not a placeholder that prints a success message.
   Keep the current planning checks and extend `just check` with Rust checks.
5. Establish docs/implementation-coverage.md: map each requirement and scenario
   title to implementation code, an executable test or an appropriate repeatable
   UI check, and its current result. Capture original acceptance obligations;
   counts alone are not a coverage proof. Add `just acceptance` as the real
   behavioral acceptance command and grow it with every capability. It must fail
   on missing required acceptance suites or unimplemented capabilities.

Resolve library choices through small executable pilots. Avoid spending repeated
iterations refining plans after a viable bounded choice satisfies the contract.
Use native Rust types and adapters to keep engines replaceable.

## Delivery order and actual behavior

Follow docs/plan.json dependency edges. The following are milestones within the
same full implementation objective:

### 1. Records, evaluation scaffold, and durable workspace

Implement the versioned Preserves application schema and a lossless tagged JSON
transport. Preserve symbols, bytes, large integers, sets, record tags, and map
key semantics; unsupported mappings must fail explicitly. Separate stable IDs
from paths and content digests. Test schema evolution and malformed input.

Build the synthetic evaluation harness alongside the first types. Its reports
must distinguish passed, failed, skipped, and unimplemented cases. Do not claim
that a test runner with no real backend verifies memory behavior.

Implement SQLite manifest/ledger transactions and immutable retained blobs with
one serialized writer, base-revision compare-and-swap, durable idempotency, and
restart recovery. Stage durable blobs before publishing the manifest. Working
file publication is a separately recoverable step; do not invent atomicity
across SQLite and arbitrary filesystem writes. A committed snapshot must never
refer to required missing blobs. Fault-inject every meaningful commit boundary.

### 2. Evidence, documents, retention, and the first memory slice

Implement distinct episodes, source revisions, assertions, lifecycle states,
evidence links, derivations, proposals, and checkpoints. Keep valid time and
recorded time separate. Assertions may contradict; storing one does not make it
true or accepted. Bind citations to exact retained bytes and spans.

Keep AsciiDoc source authoritative for prose and typed records authoritative for
structured metadata. Implement source-first editing/import, stable anchors,
include ancestry, safe preview, and explicit diagnostics for unsupported syntax.
Do not silently narrow the required AsciiDoc behavior or promise arbitrary
lossless AST round trips. Property edits must not rewrite unrelated prose.

Distinguish raw-byte pruning, support retraction, and explicit forget. Implement
current erasure/access barriers for historical reads, cached results, in-flight
queries, delayed jobs, projections, and restore/replay. Test independent supports
and shared ancestry. A copied summary is not another independent source.

Complete this end-to-end fixture through the actual core and CLI: import the
synthetic AsciiDoc document; commit its exact source and attributed assertion;
derive a simple relation; recall with an exact citation; correct it with a stale
writer check; add independent support and retract one support; explicitly forget;
restart and rebuild; verify no resurrection; repeat with a different scope and
verify no content, count, or explanation leak. Then continue beyond this slice.

### 3. Datalog and bounded recall

Evaluate a Rust Datalog implementation against the actual adapter contract and
the observed Lion cases, including computed-value recursion. Full scoped rebuilds
are the correctness baseline. Engines and indexes are projections, never another
canonical store. Register versioned restricted rules rather than executing code
found in documents or retrieved memory.

Pin one authorized revision, scope, schema, rule bundle, index build, and current
erasure/access generation for every query. Separate execution status, relation
coverage, result exhaustiveness, proof completeness, and freshness. A timeout,
top-k result, partial projection, or missing input cannot prove absence. Guard
negation and absence-sensitive aggregates behind complete declared extents.

Implement lexical and structured recall, temporal/status filters, deterministic
fusion, ancestry-aware diversity, exact citations, bounded context packing, and
truthful degradation. Evaluate optional local vectors under the specified equal
reader/context budgets before activation; required baseline operation must not
depend on paid APIs, downloaded private data, or model credentials. Record a real
evaluation decision for optional features rather than marking them implemented
because a no-op adapter exists.

### 4. CLI, local MCP, and Rust desktop application

Expose versioned `record`, `recall`, `explain`, `revise`, `resume`, and `forget`
operations through the same validated API. Implement real stdio MCP framing,
capability metadata, typed errors, cancellation, and the Preserves/JSON bridge.
Keep diagnostics off protocol stdout. Run subprocess integration tests against
the installed binaries, not only direct calls to mock handlers.

Build the actual Rats/Iced desktop UI. Consume Ratcore and `iced-widgets` through
pinned authorized Git dependencies; do not require a sibling checkout, replace
Rats with another toolkit, or count a showcase/TUI as the desktop application.
Mneme owns canonical IDs/state, persistence, authorization, drafts and effects.
Project fresh snapshots into Rats and translate typed intents back through the
Mneme command boundary, revalidating identity domains, revision, scope and
current barriers. Reuse existing components; implement missing document/graph
application behavior in Rust without importing Mneme policy into Rats.

Deliver the source editor and safe preview,
recoverable drafts, typed property controls, conflict/retry presentation,
revision/scope state, bounded tables, graph navigation, evidence/time inspection,
proposal acceptance/rejection, and checkpoint/resume views. Computed values must
not pretend to be editable source fields. Show partial, stale, failed, and
cancelled results, and suppress late responses. Include keyboard navigation,
meaningful labels, non-color cues, and focus restoration.

Use repeatable UI interaction tests and an actual desktop/offscreen rendering
smoke check where supported; rendering a static mockup does not verify the UI.
Exercise save/reopen, invalid edits, conflicts, evidence navigation, and erasure
through the real command boundary. Record environment-dependent checks honestly
and resolve a missing display using the supplied Xvfb path where possible. Wrap
the installed Nix GUI binary with its actual dynamic library requirements so it
launches outside the dev shell. The selected Iced release has no native
accessibility API; test the specified keyboard/labels/focus behavior directly and do not
claim OS screen-reader support from semantic snapshots. Do not silently remove
the UI from completion.

### 5. Consolidation, bounded Prolog, and full evaluation

Implement summaries and reusable memory proposals with exact ancestry, explicit
promotion, expiry, invalidation, and propagation of corrections and forgetting.
Task resume is read-only: planned/attempted/observed/verified outcomes remain
distinct, and loading a checkpoint never replays an external side effect.

Implement a real opt-in bounded Prolog capability through a Rust-owned adapter,
preferably a Rust engine if it meets the contract. Keep normal memory usable with
it disabled. Evaluate Scryer/SWI behavior independently as specified; do not assume
matching semantics. Enforce finite-term/rule allowlists, worker isolation, time,
work, memory, solution/output limits, cancellation, and reset. Return conditional
evidence or explicit uncertified hypotheses. Plans are proposals, never effects.
There is no live recursive feedback loop between Prolog and Datalog.

Optional enablement is not evidence that the Prolog implementation exists. If no
engine can satisfy the required contract, record a concrete blocker or request
a real scope decision; do not manufacture full completion by deleting that
capability. Optional negation/aggregation may be explicitly disabled where the
specification allows, with accurate capability metadata and rejection tests.

Finish deterministic correctness suites and controlled extraction/retrieval/
reading evaluations, oracle-evidence runs, interrupted-action fixtures, and
baseline/ablation reports. Use synthetic held-out histories by default. Optional
external datasets and model backends must have declared availability, versions,
and use constraints. Report measured results and regressions; never invent
benchmarks, latency guarantees, or transferred formal proofs.

## Completion and stopping contract

Completion requires all of the following:

- Every one of the nineteen planned product capabilities has its real behavior implemented
  and every required task/scenario has concrete verification evidence. No required
  path ends in a placeholder, unconditional success, panic, or test-only fake.
- The Rust CLI, stdio MCP service, and desktop application are runnable against a
  temporary real workspace, with documented commands and an end-to-end example.
  Persistence, recovery, scope, independent support, and no-resurrection tests
  exercise the production components.
- Every completed OpenSpec change is archived using the pinned tool after
  verification. docs/plan.json records `status: implemented` and the exact
  `archivePath`; baseline specs are populated, links repaired, and plan state is
  `complete`. No implementation task remains unchecked. Keep specification
  strict validation passing; do not archive design-only work.
- `just acceptance` performs the real behavioral/UI/CLI/MCP/evaluation checks and
  fails when required coverage is missing. Documentation explains supported
  syntax/profiles, platform limits, optional modes, recovery, backup/restore,
  erasure limitations, configuration, and actual evaluation results.
- The verification controller passes the current fixed gates: planning/tooling
  checks; rustfmt; Clippy with warnings denied; locked workspace tests and
  doctests with all features; the exact engine's independent checks and kernel
  proofs; `just acceptance`; the real default Nix application
  build; and `nix flake check --no-write-lock-file`. Nix checks must include actual
  Rust application checks, not just the initial documentation checks. Verify the
  host on which you work and report other platform coverage truthfully.
- `node scripts/loop-state.mjs verify` records successful evidence bound to the
  current source. `bash scripts/loop-stop.sh` then exits 0 with status `complete`.
  Source edits invalidate that evidence and require verification again.

If a real external dependency, access limitation, or unresolved contract prevents
further progress, first complete independent authorized work and try a reasonable
supported alternative. Then use:

```sh
node scripts/loop-state.mjs block 'Concrete reason' 'Observed command/error or evidence' 'Exact next action needed'
```

The stop predicate also stops on a detailed `blocked` status to prevent repeating
the same failure. Report **BLOCKED**, what is implemented, what remains, and the
specific unblock action. Do not call it complete. Once addressed, use `resume`
and run the same loop command again.

Otherwise keep state in progress, leave an actionable next step, and let the next
iteration continue. Do not change user-wide OMP settings, provider credentials,
deploy services, or publish releases as part of this implementation task.

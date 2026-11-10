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
with fault injection at each boundary.

## Evidence and handoff

Append the implemented capability, relevant files, commands and actual results,
remaining limitations, and next actionable task after each meaningful slice.
Keep application completion distinct from planning-tool and loop-control checks.

Use `node scripts/loop-state.mjs verify` to produce final verification evidence.
Use the controller's `block` command only for an evidenced external blocker,
including the concrete next action needed to resume. A blocker is not completion.
This progress log is mutable and does not itself establish completion.

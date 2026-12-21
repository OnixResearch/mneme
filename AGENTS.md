# Working on Mneme

Mneme is a Rust workspace in `crates/` with OpenSpec product specifications in
`openspec/`. The headless engine (backend libraries and kernel proofs) lives in
[OnixResearch/mneme-core](https://github.com/OnixResearch/mneme-core); this
repository consumes one exact engine revision, moved only with
`just pin-core <rev>` (which atomically updates `Cargo.toml`, `Cargo.lock`,
`crates/mneme-android/Cargo.lock`, `flake.nix`, `flake.lock`,
`.cairn/traceability/pilot-receipt.json`, and `docs/architecture.mneme`).
[`docs/plan.json`](docs/plan.json) records the planned changes and their status.

## Fast Shift-Left Loop & Dogfooding

Enter `nix develop` and enable the tracked hooks once (`just install-hooks` —
runs `<300ms` staged-only pre-commit checks for npm-manifest bans, `rustfmt`,
`openspec.mjs`, `docs/architecture.mneme`, and Tier-0 `cargo-octet guard` +
`seams`, plus a non-blocking `post-commit` incremental dogfood index refresh):

- `just planning` (~3.5s): zero-npm OpenSpec, docs, status sync, repo policy
  (0 bug-class suppressions, LoC ceilings, npm ban), and 123 tooling tests.
- `just guard` (~50ms): Tier-0 pure-syn Octet guard (auto-loads `dylint.toml`
  `core_source_scopes` for `crates/mneme-notes/src/`).
- `just check-arch` (~30ms): zero-write strict check of
  [`docs/architecture.mneme`](docs/architecture.mneme).
- `just check`: runs `planning`, `rust-lint`, and `check-arch`.
- `just test-sdks` (~1.7s): Python + TypeScript zero-dep SDK suites against live `mnemed`.
- `just dogfood-sync`: refreshes `.runtime/dogfood-vault` (code graph, `cargo-octet`
  guard/seams verdicts, operational playbooks in `project:mneme-ops`, and
  `mneme explore platonic`), registered as `mneme-dogfood` in the Vault Atlas.
- Query live repo runbooks in ~20ms before reinventing pin/CI/lint steps:
  `mneme playbook list --workspace .runtime/dogfood-vault --scope project:mneme-ops --json`.

# Bounded Mneme Implementation Campaign (Lattice + Kiln)

Mneme's durable implementation campaign orchestrates work-slice discovery, bounded
attempt dispatch, independent multi-profile verification, and fail-closed
admission or escalation routing as a typed Lattice Nickel DAG backed by narrow
Kiln claims.

This workflow implements Issues `#1` through `#4` and complements the local loop
controller documented in [implementation-loop.md](implementation-loop.md). Local
observations remain `local-observation-only` (`accepted: false`) and never grant
external acceptance authority on their own.

## Components

| Issue | Artifact | Role |
| --- | --- | --- |
| `#1` | [scripts/openspec-slice.mjs](../scripts/openspec-slice.mjs) | Deterministic, content-addressed `mneme.openspec-slice.v1` slice exporter & readiness evaluator |
| `#2` | [scripts/verify-profile.mjs](../scripts/verify-profile.mjs) | Independent `rust`, `nix`, `rats`, and `all` verification profiles emitting `mneme.verification-profile.v1` receipts |
| `#3` | [workflows/mneme-campaign.ncl](../workflows/mneme-campaign.ncl) | Typed Lattice Nickel DAG connecting readiness, attempt dispatch, parallel profiles, merge, and verdict routing |
| `#4` | [workflows/campaign-policy.ncl](../workflows/campaign-policy.ncl) | Contract-checked bounded campaign policy (`mneme.campaign-policy.v1`) imported by the DAG |
| Tests | [scripts/test-campaign-workflow.mjs](../scripts/test-campaign-workflow.mjs) | Automated `node:test` coverage wired into `node scripts/check-planning.mjs` |

## 1. Versioned OpenSpec & Cairn Slices (`#1`)

`scripts/openspec-slice.mjs` inspects [plan.json](plan.json),
[experiments.json](experiments.json), `.cairn/changes/`, `.cairn/archive/`, and
the 5 core pin files verified by
[scripts/verify-core-dependency.mjs](../scripts/verify-core-dependency.mjs).

```sh
# Export one change slice (OpenSpec or Cairn)
node scripts/openspec-slice.mjs --change add-handwriting-pages

# Export every dependency-ready slice in sorted change_id order
node scripts/openspec-slice.mjs --all-ready
```

Each `mneme.openspec-slice.v1` JSON object contains recursively sorted keys:

- `change_id`, `source_kind` (`openspec` or `cairn`), `capability`, `phase`
- `status` (`planned`, `in_progress`, or `implemented`)
- `readiness` (`ready`, `blocked`, or `archived`)
- `dependencies` and `blocking_dependencies`
- `artifact_paths` (sorted repository-relative paths)
- `core_pin_rev` (exact 40-character `OnixResearch/mneme-core` commit SHA)
- `slice_digest` (SHA-256 over canonical metadata plus every artifact's exact bytes)

Unknown change IDs, drifted core pins, missing artifact trees, malformed JSON,
and dependency cycles fail closed with a non-zero exit code.

## 2. Independent Verification Profiles (`#2`)

`scripts/verify-profile.mjs` runs independent verification profiles and emits
canonical `mneme.verification-profile.v1` receipts recording exact `argv`,
`profile_identity` (`sha256:...`), per-check and total `elapsed_ms`,
`exit_status`, `core_pin_rev`, and a fail-closed `verdict`:

- `--profile rust`: core pin verification, scoped `cargo fmt --check`,
  `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`,
  workspace unit/integration tests, doctests, and the zero-finding `cargo-octet`
  gate against `octet-baseline.json`.
- `--profile nix`: `nix build --no-link .#default`,
  `nix flake check --no-write-lock-file`, pinned core Nix checks, and
  [scripts/verify-installed-package.mjs](../scripts/verify-installed-package.mjs).
- `--profile rats`: `cargo test --locked -p mneme-desktop --all-targets --all-features`
  and [scripts/verify-native-ui.mjs](../scripts/verify-native-ui.mjs) (see
  [rats-integration.md](rats-integration.md)).
- `--profile all`: runs `rust`, `nix`, and `rats` sequentially in deterministic
  order.

```sh
# Inspect planned commands and profile_identity without executing external tools
node scripts/verify-profile.mjs --profile all --dry-run

# Execute one independent profile and save its receipt
node scripts/verify-profile.mjs --profile rust --output target/rust-receipt.json
```

Required checks are never silently skipped: a failing exit status (such as `101`)
or an unavailable host dependency (`77`) marks the check non-passing, adds it to
`failed_checks`, sets `verdict: "fail"`, and exits non-zero unless
`--no-fail-exit` is explicitly requested by the Lattice aggregator node.

## 3. Typed Lattice DAG & Bounded Policy (`#3` & `#4`)

[workflows/campaign-policy.ncl](../workflows/campaign-policy.ncl) enforces
bounded execution and fail-closed admission via Nickel contracts:

- `max_attempts_per_slice = 3`, `max_wall_clock_seconds = 3600`,
  `fail_closed_retry_limit = 2`
- `required_profiles = ["rust", "nix", "rats"]`, `require_all_profiles = true`,
  `allow_skipped_profiles = false`
- Zero-finding Octet gate (`octet_gate.max_findings = 0`)
- Narrow Kiln claim policy (`require_narrow_scope = true`,
  `allow_whole_repo_claim = false`, `max_narrow_lease_minutes = 60`,
  `release_on_terminal = true`)
- `local_observation_grants_acceptance = false`

[workflows/mneme-campaign.ncl](../workflows/mneme-campaign.ncl) imports
`campaign-policy.ncl` and orchestrates:

```text
slice_readiness (#1)
  -> slice_ready_gate [Condition: ready | blocked | archived]
       |-- blocked  --> halt_blocked_slice
       |-- archived --> halt_archived_slice
       |-- ready    --> attempt_worker
                          |---> rust_profile (#2) --\
                          |---> nix_profile  (#2) ---> merge_profiles [Merge(all)]
                          |---> rats_profile (#2) --/
                                                         |
                                                         v
                                                 aggregate_verdict
                                                         |
                                                         v
                                                 verdict_gate [Condition: pass | fail]
                                                   |-- pass --> admit_verdict
                                                   |-- fail --> escalate_blocker
```

### Validating and Dry-Running with Lattice

```sh
# Import and inspect the DAG and its standalone effect authority grants
just campaign-validate

# Execute an end-to-end dry-run for a ready slice
tmp=$(mktemp -d)
lattice import --data-dir "$tmp/data" workflows/mneme-campaign.ncl
lattice run --data-dir "$tmp/data" --allow-local-effects --output json \
  --env MNEME_SLICE_CHANGE=add-handwriting-pages \
  --env MNEME_VERIFY_DRY_RUN=1 \
  mneme-campaign
rm -rf "$tmp"
```

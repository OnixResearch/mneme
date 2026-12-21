set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

# Every workspace member, named explicitly. `--all` would follow the `vendor/rats`
# symlink and format the external Rats checkout, so formatting is scoped here.
rust_packages := "-p mneme-notes -p mneme-app -p mneme-desktop -p mneme-eval -p mneme-cli -p mneme-tablet"

default:
    @just --list

# Install only the pinned OpenSpec development tooling.
setup:
    npm ci --ignore-scripts --no-audit --no-fund

# Planning checks plus Rust formatting and lint checks.
check: planning rust-lint

planning:
    npm run check

rust-lint:
    cargo fmt {{rust_packages}} -- --check
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings

rust-test:
    cargo test --locked --workspace --all-targets --all-features
    cargo test --locked --workspace --doc --all-features

# Fast parallel workspace test run via cargo-nextest (excludes doctests).
test-fast *args:
    cargo nextest run --locked --workspace --all-features {{args}}

# Fast Tier-0 pure-syn guard (<10ms per file, zero rustc/dylint) over specified
# files or changed/untracked `.rs`/`.ncl` files relative to HEAD.
[positional-arguments]
guard *files:
    #!/usr/bin/env bash
    set -euo pipefail
    targets=("$@")
    if [ ${#targets[@]} -eq 0 ]; then
      mapfile -t targets < <(
        {
          git diff --name-only --diff-filter=ACMR HEAD -- '*.rs' '*.ncl'
          git ls-files --others --exclude-standard -- '*.rs' '*.ncl'
        } | sort -u
      )
    fi
    if [ ${#targets[@]} -eq 0 ]; then
      echo "octet guard: no changed .rs/.ncl files"
      exit 0
    fi
    status=0
    for file in "${targets[@]}"; do
      if [ -f "$file" ]; then
        if ! cargo-octet guard "$file" --fail-on-findings; then
          status=1
        fi
      fi
    done
    exit "$status"

# Find duplicated Rust code seams in files changed relative to `base` (default: HEAD).
seams base="HEAD":
    cargo-octet seams --changed-only --diff-base {{base}} .

# Emit deterministic editor configuration wiring rust-analyzer to `cargo octet check`.
ide-config editor="rust-analyzer" profile="robust":
    cargo-octet ide-config --editor {{editor}} --profile {{profile}}

fmt:
    cargo fmt {{rust_packages}}

# The locked engine repository owns the verifier and its pinned Lean toolchain.
proofs:
    node scripts/verify-core-dependency.mjs proofs

# Atomically pin OnixResearch/mneme-core across Cargo.toml, Cargo.lock,
# crates/mneme-android/Cargo.lock, flake.nix, and flake.lock.
pin-core rev:
    node scripts/pin-core.mjs {{rev}}

# Verify all 5 core pin files match the exact same HTTPS commit SHA.
verify-core-pin:
    node scripts/verify-core-dependency.mjs verify

# Real behavioral acceptance: every required suite must pass and no required
# capability may remain unimplemented.
acceptance:
    cargo run --locked -q -p mneme-cli --features desktop-ui -- eval run --fixtures fixtures/evaluation --required acceptance/required-capabilities.json --report target/acceptance/report.json

# Development run: tolerates unimplemented or skipped suites so a partial slice
# can be inspected; any failed case still fails the run.
acceptance-dev:
    cargo run --locked -q -p mneme-cli --features desktop-ui -- eval run --fixtures fixtures/evaluation --required acceptance/required-capabilities.json --report target/acceptance/report.json --allow-incomplete

specs:
    npm run spec:list

status:
    npm run spec:status

fmt-nix:
    nixfmt flake.nix

# Run every completion gate and record the result in the loop state.
loop-verify:
    node scripts/loop-state.mjs verify

# Clear an explicit blocker before starting or resuming the loop.
loop-resume:
    node scripts/loop-state.mjs resume

# Export a deterministic versioned OpenSpec/Cairn slice (Issue #1).
campaign-slice change:
    node scripts/openspec-slice.mjs --change {{change}}

# List all dependency-ready OpenSpec/Cairn slices (Issue #1).
campaign-ready:
    node scripts/openspec-slice.mjs --all-ready

# Run an independent verification profile (rust | nix | rats | all) (Issue #2).
campaign-verify profile:
    node scripts/verify-profile.mjs --profile {{profile}}

# Validate the typed Lattice campaign DAG and bounded policy (Issues #3 & #4).
campaign-validate:
    tmp=$(mktemp -d) && trap 'rm -rf "$tmp"' EXIT && lattice import --data-dir "$tmp/data" workflows/mneme-campaign.ncl && lattice workflow show --data-dir "$tmp/data" mneme-campaign && lattice authority inspect --data-dir "$tmp/data" mneme-campaign

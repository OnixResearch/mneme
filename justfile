set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

# Every workspace member, named explicitly. `--all` would follow the `vendor/rats`
# symlink and format the external Rats checkout, so formatting is scoped here.
rust_packages := "-p mneme-notes -p mneme-build-info -p mneme-app -p mneme-desktop -p mneme-eval -p mneme-cli -p mneme-tablet"

default:
    @just --list

# Planning checks, Rust formatting/lint, and declarative architecture contract check.
check: planning rust-lint check-arch

planning:
    node scripts/check-planning.mjs

rust-lint:
    cargo fmt {{rust_packages}} -- --check
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings

rust-test:
    cargo test --locked --workspace --all-targets --all-features
    cargo test --locked --workspace --doc --all-features

# Fast parallel workspace test run via cargo-nextest (excludes doctests).
test-fast *args:
    cargo nextest run --locked --workspace --all-features {{args}}

# Build `mneme` and `mnemed` and run the Python and TypeScript SDK test suites.
test-sdks:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --locked -p mneme-cli --bin mneme --bin mnemed
    target_dir="${CARGO_TARGET_DIR:-$PWD/target}"
    export MNEME_BIN="${MNEME_BIN:-$target_dir/debug/mneme}"
    export MNEMED_BIN="${MNEMED_BIN:-$target_dir/debug/mnemed}"
    python3 -m unittest discover -s sdks/python/tests -v
    node --test sdks/typescript/tests/sdk.test.mts

# Fast Tier-0 pure-syn guard (<10ms per file, zero rustc/dylint) over specified
# paths or git-changed/untracked `.rs`/`.ncl`/`.nssa` files relative to HEAD.
[positional-arguments]
guard *files:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ "$#" -eq 0 ]; then
      exec cargo-octet guard --changed-only --fail-on-errors
    fi
    exec cargo-octet guard "$@" --fail-on-errors

# Apply deterministic Tier-0 pure-syn guard fixes over specified or changed files.
[positional-arguments]
guard-fix *files:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ "$#" -eq 0 ]; then
      exec cargo-octet guard --changed-only --fix --fail-on-errors
    fi
    exec cargo-octet guard "$@" --fix --fail-on-errors

# Start a resident `cargo-octet` Unix-socket daemon for sub-millisecond local guard queries.
daemon socket=".runtime/octet-daemon.sock":
    mkdir -p "$(dirname "{{socket}}")"
    exec cargo-octet daemon --socket "{{socket}}" --repo .

# Install the tracked `.githooks/` hooks (`<300ms` pre-commit + async dogfood post-commit).
install-hooks:
    git config core.hooksPath .githooks
    test -x .githooks/pre-commit
    test -x .githooks/post-commit
    @echo "Installed git hooks from .githooks (core.hooksPath=.githooks)."

# Find duplicated Rust code seams in files changed relative to `base` (default: HEAD).
seams base="HEAD":
    cargo-octet seams --changed-only --diff-base {{base}} .

# Emit deterministic editor configuration wiring rust-analyzer to `cargo octet check`.
ide-config editor="rust-analyzer" profile="workspace":
    cargo-octet ide-config --editor {{editor}} --profile {{profile}}

fmt:
    cargo fmt {{rust_packages}}

# The locked engine repository owns the verifier and its pinned Lean toolchain.
proofs:
    node scripts/verify-core-dependency.mjs proofs

# Atomically pin OnixResearch/mneme-core across Cargo.toml, Cargo.lock,
# crates/mneme-android/Cargo.lock, flake.nix, flake.lock, and the kernel
# traceability pilot receipt.
pin-core rev:
    node scripts/pin-core.mjs {{rev}}

# Verify all 5 core pin files match the exact same HTTPS commit SHA.
verify-core-pin:
    node scripts/verify-core-dependency.mjs verify

# Real behavioral acceptance: every required suite must pass and no required
# capability may remain unimplemented.
acceptance jobs="8":
    cargo run --locked -q -p mneme-cli --features desktop-ui -- eval run --fixtures fixtures/evaluation --required acceptance/required-capabilities.json --report target/acceptance/report.json --jobs {{jobs}}

# Development run: tolerates unimplemented or skipped suites so a partial slice
# can be inspected; any failed case still fails the run.
acceptance-dev jobs="8" *args:
    cargo run --locked -q -p mneme-cli --features desktop-ui -- eval run --fixtures fixtures/evaluation --required acceptance/required-capabilities.json --report target/acceptance/report.json --allow-incomplete --jobs {{jobs}} {{args}}

# Targeted headless acceptance for files changed relative to `base` (default: HEAD).
acceptance-changed base="HEAD" jobs="8" *args:
    cargo run --locked -q -p mneme-cli -- eval run --fixtures fixtures/evaluation --required acceptance/required-capabilities.json --report target/acceptance/report.json --changed --diff-base {{base}} --jobs {{jobs}} {{args}}

specs:
    node scripts/openspec.mjs list --json

status:
    node scripts/openspec.mjs status --all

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

# Validate Mneme's declarative architectural contracts zero-write.
check-arch:
    #!/usr/bin/env bash
    set -euo pipefail
    target_dir="${CARGO_TARGET_DIR:-$PWD/target}"
    if [ -n "${MNEME_BIN:-}" ] && { [ -x "$MNEME_BIN" ] || command -v "$MNEME_BIN" >/dev/null 2>&1; }; then
      exec "$MNEME_BIN" check docs/architecture.mneme --strict --json
    elif [ -x "$target_dir/debug/mneme" ]; then
      exec "$target_dir/debug/mneme" check docs/architecture.mneme --strict --json
    elif [ -x "target/debug/mneme" ]; then
      exec target/debug/mneme check docs/architecture.mneme --strict --json
    else
      exec cargo run --locked -q -p mneme-cli -- check docs/architecture.mneme --strict --json
    fi

# Synchronize Mneme's local dogfood vault (`.runtime/dogfood-vault`).
dogfood-sync:
    node scripts/dogfood.mjs

# Run Mneme's self-telemetry benchmark probe and ingest the mneme.lab-run.v1 receipt into `.runtime/dogfood-vault`.
self-observe:
    node scripts/self-bench.mjs --ingest

# Deterministically propose the next highest-ROI bounded self-improvement target.
self-propose:
    node scripts/propose-self-improve.mjs

# Validate the typed Lattice self-improvement DAG (`workflows/mneme-self-improve.ncl`).
self-improve-validate:
    tmp=$(mktemp -d) && trap 'rm -rf "$tmp"' EXIT && lattice import --data-dir "$tmp/data" workflows/mneme-self-improve.ncl && lattice workflow show --data-dir "$tmp/data" mneme-self-improve && lattice authority inspect --data-dir "$tmp/data" mneme-self-improve

# Validate the typed Lattice campaign DAG and bounded policy (Issues #3 & #4).
campaign-validate:
    tmp=$(mktemp -d) && trap 'rm -rf "$tmp"' EXIT && lattice import --data-dir "$tmp/data" workflows/mneme-campaign.ncl && lattice workflow show --data-dir "$tmp/data" mneme-campaign && lattice authority inspect --data-dir "$tmp/data" mneme-campaign

# Scan Vault Atlas for net-new sparks and refresh the living AsciiDoc Spark Inbox.
sparks limit="8":
    mneme explore sparks scan "${MNEME_PRIMARY_VAULT:-$HOME/.local/share/mneme}" --atlas "${MNEME_ATLAS:-$HOME/.config/mneme/vaults.json}" --limit {{limit}} --inbox-adoc "${MNEME_SPARKS_INBOX:-$HOME/.local/state/mneme/sparks-inbox.adoc}" --record-seen

# Validate the typed Lattice spark gardener DAG (`workflows/mneme-spark-gardener.ncl`).
sparks-gardener-validate:
    tmp=$(mktemp -d) && trap 'rm -rf "$tmp"' EXIT && lattice import --data-dir "$tmp/data" workflows/mneme-spark-gardener.ncl && lattice workflow show --data-dir "$tmp/data" mneme-spark-gardener && lattice authority inspect --data-dir "$tmp/data" mneme-spark-gardener

# Development with Nix

Mneme's product implementation is Rust. This repository owns the three-crate
application workspace (`mneme-desktop`, `mneme-eval`, `mneme-cli`) and pins
eleven headless backend libraries from private
[OnixResearch/mneme-core](https://github.com/OnixResearch/mneme-core). The engine
owns storage, memory, recall, documents, the transport-neutral agent API and
the verified kernel; this repository owns UI, CLI/MCP transport and application
acceptance. All thirty-seven changes in the admitted plan (twenty-six product
and eleven tooling capabilities) are implemented and archived; the
[implementation prompt](prompts/implement-mneme.md) records the project rules.

## Enter the shell

Use a Nix installation with `nix-command` and `flakes` enabled:

```sh
nix develop
just setup
just check
just rust-test
```

If those Nix features are not enabled in your configuration, the equivalent entry
command is:

```sh
nix --extra-experimental-features 'nix-command flakes' develop
```

The shell does not install tools globally or run npm automatically. `just setup`
installs the pinned OpenSpec development dependencies with lifecycle scripts
disabled. `just check` validates the specifications, links, plan lifecycle, and
loop-control tooling and runs Rust formatting and Clippy. `just rust-test` runs
the locked workspace tests and doctests. `just acceptance` is the strict
behavioral gate: it runs every registered suite against
`acceptance/required-capabilities.json` and fails on a failed case, a missing
required case, a skipped required case, or any unmet required capability.
`just acceptance-dev` runs the same harness with `--allow-incomplete`, which
tolerates only unimplemented or skipped work; a failed case still fails the run.
`just proofs` runs the actual kernel proof gate for the selected engine
revision. The completion controller also verifies the engine's independent
Rust and lint checks; application tests alone are not backend unit-test coverage.

Private Git access is required to fetch the pinned engine. No sibling checkout
is required, and editing one does not override the dependency. Nix resolves
private source before sandbox builds; do not copy SSH keys or tokens into build
inputs. Make backend changes and regenerate kernel proofs in `mneme-core`, then
deliberately advance Mneme's Cargo/Nix pins and run its acceptance workflow.

The Octet gates run over the full workspace with `--all-targets
--all-features`:

```sh
cargo octet check
nix run .#octet -- check
nix build .#checks.x86_64-linux.octet
nix build .#checks.x86_64-linux.octet-all
```

`octet` applies the consumer deny profile in `dylint.toml` and is clean.
`octet-all` registers the full catalog configured in `dylint-all.toml` and
compares findings against `octet-baseline.json`; the baseline is accepted debt,
not a clean-catalog claim. `nix flake check` runs both as required checks.

For direnv users, `.envrc` contains `use flake`; run `direnv allow` once after
reviewing the file. OMP remains your existing user-managed installation. Launch
it inside the development shell so its build commands inherit the pinned tools.

### Keep the shell's tools rooted

The flake's `devShells.<system>.default` contains the pinned Rust toolchain,
Node, the Octet runner and the Scryer engine. The selected engine's separate
development shell supplies Charon, Aeneas, Lean and Lake on `x86_64-linux`;
`just proofs` enters it automatically. A Nix garbage collection removes paths unless a
root points at them. Keep the shell rooted with:

```sh
nix build .#devShells.x86_64-linux.default --out-link /path/to/mneme-devshell
```

Use the matching system attribute on another platform. Without the root, the
tools disappear from an older shell and commands can fail with a missing
executable. Root the engine shell separately when working on backend proofs.

## The pinned Rats source

The desktop depends on the private `brittonr/rats` workspace, pinned in
[flake.nix](flake.nix) as a `builtins.fetchTree` source at revision
`6be26efd727611b10232fb6657653ea2b15ff651`. Nix copies that source into
`vendor/rats` inside each build tree, so a Nix build needs no checkout of its
own.

Local `cargo` commands are different: `crates/mneme-desktop` and the workspace
lock resolve Rats through a path dependency, so a fresh clone needs a checkout at
that revision reachable as `vendor/rats`:

```sh
git clone git@github.com:brittonr/rats.git vendor/rats
git -C vendor/rats checkout 6be26efd727611b10232fb6657653ea2b15ff651
```

`vendor/` is excluded from the Cargo workspace and git-ignored. Because Cargo
follows the path dependency, a repo-wide `cargo fmt --all` would also rewrite
that external checkout; `just fmt`, `just check` and the loop controller
therefore name every Mneme package explicitly. Keep the checkout at the pinned
revision and free of local edits, or the local gates no longer describe the
source Nix builds.

## What is pinned

| Component | Source of truth |
| --- | --- |
| Nixpkgs | Exact revision in flake.nix, content hash in flake.lock; 26.05 branch snapshot |
| Rust overlay | Exact revision in flake.nix and content hash in flake.lock |
| Rust compiler and Cargo | Rust 1.99.1 in rust-toolchain.toml |
| rustfmt, Clippy, rust-analyzer, Rust sources | Components from the same Rust toolchain |
| OpenSpec | Version 1.17.0 and npm integrity records in package-lock.json |
| Project dependencies | `Cargo.lock`; all engine crates select one Git commit, and Nix vendors that same source |
| Charon and Aeneas | selected engine's flake input `aeneas` at revision `505b6ca35217e7be5c96c3e2f8045edfbdf47291` |
| Lean and the Aeneas Lean library | selected engine's Lean 4.35.0 and `proofs/kernel/lake-manifest.json` |
| Octet | flake input at revision `2bdd581980eef7f6ec8363ffa20ab9f3c798c9ee` |
| Scryer Prolog | `scryer-prolog` from the pinned Nixpkgs; exported as `MNEME_SCRYER_PROLOG` |

The shell also supplies Node 22 for development tooling, Git, jq, ripgrep, fd,
just, nixfmt, pkg-config, OpenSSL, and SQLite. The engine proof workflow selects
its pinned Charon/Aeneas extractor, Lean and Lake on `x86_64-linux`. The Linux shell
additionally supplies the selected Rats/Iced X11 and Wayland runtime libraries,
Xvfb, and xvfb-run, with the dynamic loader path set on entry. The installed Nix
package wraps `mneme-desktop` with the same runtime library path; the `mneme`
binary needs no wrapper. No JavaScript product runtime is planned.

The flake defines shells for `x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, and
`x86_64-darwin`; the extractor and Lean exist for `x86_64-linux` only.
Evaluating an output is not proof that it builds on that platform. Record actual
host build coverage; do not infer Darwin tests from a Linux run. The Intel Darwin
target is limited by the selected Nixpkgs support window.

## Current commands

```sh
just setup                      # npm ci for planning tools
just check                      # planning checks, Rust format and Clippy
just rust-test                  # locked workspace tests and doctests
just acceptance                 # strict behavioral/acceptance gate
just acceptance-dev             # same report with --allow-incomplete (gaps only)
just proofs                     # kernel proof gate
just specs                      # list active OpenSpec changes
just status                     # artifact status
nix build .#default             # the CLI and desktop package
nix fmt -- flake.nix            # format the Nix flake
nix flake check --no-write-lock-file
```

`packages.default` and its alias `packages.desktop` build both binaries; the
flake's `apps.default` and `apps.desktop` run `mneme-desktop`, `apps.cli` runs
`mneme`, and `apps.octet` runs the pinned `cargo-octet`. The Nix checks are
`documentation`, `loop-control`, `desktop-help`, `cli-reasoning`, `rust-format`,
`rust-checks`, `octet` and `octet-all`. `cli-reasoning` runs the packaged CLI's
default Prolog engine and its explicit opt-out. `rust-checks` runs locked Clippy and the full workspace
test suite inside the Nix build; `octet` runs the consumer deny profile and
`octet-all` the full-catalog ratchet against `octet-baseline.json`. The kernel
proof gate is not a Nix check: it is `just proofs`, and the completion controller
runs it alongside the Nix checks. The full OpenSpec validation runs through
`just check` after setup.

The workspace coordinator is exercised through the CLI after initialization:

```bash
cargo run -p mneme-cli -- workspace init /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace status /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace commit /tmp/mneme-workspace examples/workspace-command.json
cargo run -p mneme-cli -- workspace snapshot /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace recover /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace publish /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace barrier /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace export-ledger /tmp/mneme-workspace --out ledger.pr
cargo run -p mneme-cli -- workspace restore /tmp/mneme-workspace --ledger ledger.pr
cargo run -p mneme-cli -- memory explain /tmp/mneme-workspace <assertion-id>
cargo run -p mneme-cli -- memory beliefs /tmp/mneme-workspace --scope project:cedar --at 2026-11-10T00:00:00Z
cargo run -p mneme-cli -- memory conflicts /tmp/mneme-workspace --scope project:cedar --at 2026-11-10T00:00:00Z
cargo run -p mneme-cli -- memory revisions /tmp/mneme-workspace <record-id>
cargo run -p mneme-cli -- memory query /tmp/mneme-workspace --scope project:cedar --rules rules.json --relation derived
cargo run -p mneme-cli -- memory consolidate /tmp/mneme-workspace --scope project:cedar --job-key job-1
cargo run -p mneme-cli -- memory prove /tmp/mneme-workspace --scope project:cedar --goal 'path(a, b)' --rules rules.json
cargo run -p mneme-cli -- memory retain /tmp/mneme-workspace prune \
  --scope project:cedar --actor author --idempotency-key prune-1 \
  --source <source-id> --dry-run
cargo run -p mneme-cli -- memory retain /tmp/mneme-workspace forget \
  --scope project:cedar --actor author --idempotency-key forget-1 \
  --source <source-id>
cargo run -p mneme-cli -- memory retention-status /tmp/mneme-workspace <operation-id>
cargo run -p mneme-cli -- memory retention-resume /tmp/mneme-workspace <operation-id>
cargo run -p mneme-cli -- memory audit /tmp/mneme-workspace <operation-id>
cargo run -p mneme-cli -- document import /tmp/mneme-workspace examples/project.adoc \
  --scope project:cedar --actor author --idempotency-key doc-1 --dry-run
cargo run -p mneme-cli -- document preview /tmp/mneme-workspace <document-id>
cargo run -p mneme-cli -- document anchors /tmp/mneme-workspace <document-id>
cargo run -p mneme-cli -- document extract /tmp/mneme-workspace <document-id>
cargo run -p mneme-cli -- eval list
```

`examples/workspace-command.json` is a versioned `mneme.workspace-command`
document; its `baseRevision` must be replaced with the revision `workspace
status` prints before the commit is accepted. Its records are tagged Preserves
values and its source/publication bytes are strict Base64. `memory` commands
inspect the same committed revision with evidence, decisions, derivation
eligibility, and bounded excerpts. See
[implementation decisions](docs/implementation-decisions.md#canonical-workspace-decisions)
and [evidence decisions](docs/implementation-decisions.md#evidence-memory-decisions).
`memory retain` supports `expire`, `retract`, `prune`, and `forget`; exactly one
of `--source`, `--assertion` or `--digest` is accepted and the operation decides
which one applies. A dry run prints the authorized impact plan; execution
commits the eligibility barrier before physical cleanup. Retention cleanup is
separately resumable and cancellable, and a divergent working-file edit is
preserved rather than deleted. `memory audit` is the retention audit; it also has
the alias `retention-audit`. `memory query` runs one bounded Datalog rule query,
`memory consolidate` commits consolidation proposals as proposed assertions
(nothing on that path accepts one), and `memory prove` runs one bounded Prolog
query against the engine in `MNEME_SCRYER_PROLOG` and fails with an explicit
message when that variable is empty or unset. The packaged CLI and the
development shell set it to the pinned Scryer 0.10.0 by default. See the
[retention decisions](docs/implementation-decisions.md#memory-retention-decisions).
`document import` validates the exact managed working-file bytes; use
`document move`, `bind`, and `property` for localized mutations. Preview is a
bounded safe subset, not general Asciidoctor compatibility. See
[the AsciiDoc source guide](docs/asciidoc.md) and
[document decisions](docs/implementation-decisions.md#document-authoring-decisions).

The desktop shell and its headless render path:

```bash
cargo run -p mneme-desktop -- --workspace /tmp/mneme-vault
cargo run -p mneme-desktop -- --render-shell /tmp/mneme-vault
```

`--render-shell` renders the shell headlessly, prints the region evidence and
exits; it needs no display server. The GUI itself needs a display server.

Useful evaluation and toolchain commands are:

```sh
nix flake show --all-systems --no-write-lock-file
nix flake check --all-systems --no-build --no-write-lock-file
nix develop --command rustc --version
nix develop --command cargo clippy --version
nix develop --command rust-analyzer --version
```

## Build contract for implementation

`packages.<system>.default` builds the Cargo workspace with the same pinned
toolchain as the shell, using `pkgs.makeRustPlatform` and `buildRustPackage` with
the committed Cargo lock. Dependency hashes come from the actual locked inputs;
no placeholder hashes exist. SQLite is compiled through the locked
`libsqlite3-sys` bundled source, so no separate SQLite build input is required.
The Rats source is copied into `vendor/rats` before the build, and the installed
`mneme-desktop` is wrapped with the native UI runtime libraries. The release
profile sets `overflow-checks = true`, so an integer overflow aborts instead of
silently producing a wrong revision or budget value.

Required completion commands are recorded by `scripts/loop-state.mjs`; they
include locked workspace tests, doctests, formatting, Clippy, the kernel proof
gate, `just acceptance`, `nix build --no-link .#default`, and `nix flake check
--no-write-lock-file`. `just acceptance` exercises the real `mneme` evaluation
harness through the shipped binary, and the accepted capability set is
`acceptance/required-capabilities.json`; a failed case or an unmet required
capability fails it. The harness itself never substitutes for review of the
behavior it reports.

Nix checks include the documentation and loop-control checkers, Rust formatting,
locked Clippy and workspace tests, the desktop help path, and the two Octet
gates. Preserve the existing documentation and loop-control checks, and extend
the Rust checks with new suites as capabilities are added. Keep generated build
outputs in ignored directories; never ignore source files to hide failures.

## Update dependencies deliberately

Change the exact input revision in flake.nix, update the lock with `nix flake
lock`, and verify the result. Change rust-toolchain.toml only to a version
available in the pinned overlay. Keep shell, application package, and check
toolchains aligned. Review Cargo and npm lockfile changes, including licenses and
native build requirements, with the corresponding feature change. A Rats or
extractor revision change also needs the corresponding source pin in
[the Rats integration note](docs/rats-integration.md) or
[the README](README.md#the-decision-kernel) updated and re-verified.

See [the OMP loop guide](docs/implementation-loop.md) for starting, stopping,
resuming, and recording completion evidence.

# Development with Nix

Mneme's product implementation is Rust. The repository contains the Cargo
workspace (`mneme-core`, `mneme-store`, `mneme-eval`, `mneme-cli`), a SQLite and
immutable-blob workspace coordinator, a Nix application package for the `mneme`
binary, Rust format/lint/test checks, and the evaluation harness. The
[implementation prompt](prompts/implement-mneme.md) still requires evidence,
retention, retrieval, reasoning, API, MCP, and Rats/Iced UI capabilities.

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
the locked workspace tests and doctests. `just acceptance-dev` runs the
evaluation harness and prints unimplemented capabilities; `just acceptance` is
the strict behavioral gate.

For direnv users, `.envrc` contains `use flake`; run `direnv allow` once after
reviewing the file. OMP remains your existing user-managed installation. Launch
it inside the development shell so its build commands inherit the pinned tools.

## What is pinned

| Component | Source of truth |
| --- | --- |
| Nixpkgs | Exact revision in flake.nix, content hash in flake.lock; 26.05 branch snapshot |
| Rust overlay | Exact revision in flake.nix and content hash in flake.lock |
| Rust compiler and Cargo | Rust 1.99.1 in rust-toolchain.toml |
| rustfmt, Clippy, rust-analyzer, Rust sources | Components from the same Rust toolchain |
| OpenSpec | Version 1.17.0 and npm integrity records in package-lock.json |
| Project dependencies | `Cargo.lock`; Nix checks vendor the locked crates |

The shell also supplies Node 22 for development tooling, Git, jq, ripgrep, fd,
just, nixfmt, pkg-config, OpenSSL, and SQLite. The Linux shell additionally supplies the
selected Rats/Iced X11 and Wayland runtime libraries, Xvfb, and xvfb-run, with
the dynamic loader path set on entry. The application's installed Nix package
will need its own runtime wrapper. No JavaScript product runtime is planned.

The flake defines shells for `x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, and
`x86_64-darwin`. Evaluating an output is not proof that it builds on that platform.
Record actual host build coverage; do not infer Darwin tests from a Linux run.
The Intel Darwin target is limited by the selected Nixpkgs support window.

## Current commands

```sh
just setup                      # npm ci for planning tools
just check                      # planning checks, Rust format and Clippy
just rust-test                  # locked workspace tests and doctests
just acceptance                 # strict behavioral/acceptance gate
just acceptance-dev             # acceptance report with explicit gaps
just specs                      # active OpenSpec changes
just status                     # artifact status
nix build .#default             # the mneme CLI application
nix fmt -- flake.nix            # format the Nix flake
nix flake check --no-write-lock-file
```

The Nix checks cover structural documentation, the loop controller, Rust
formatting, and locked Clippy/workspace tests. The default package builds the
real `mneme` binary. The full OpenSpec validation runs through `just check`
after setup.

The workspace coordinator is exercised through the CLI after initialization:

```bash
cargo run -p mneme-cli -- workspace init /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace status /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace commit /tmp/mneme-workspace command.json
cargo run -p mneme-cli -- workspace snapshot /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace recover /tmp/mneme-workspace
cargo run -p mneme-cli -- memory explain /tmp/mneme-workspace <assertion-id>
cargo run -p mneme-cli -- memory beliefs /tmp/mneme-workspace --scope project:cedar --at 2026-11-10T00:00:00Z
cargo run -p mneme-cli -- memory conflicts /tmp/mneme-workspace --scope project:cedar --at 2026-11-10T00:00:00Z
cargo run -p mneme-cli -- memory revisions /tmp/mneme-workspace <record-id>
cargo run -p mneme-cli -- memory retain /tmp/mneme-workspace prune \
  --scope project:cedar --actor author --idempotency-key prune-1 \
  --source <source-id> --dry-run
cargo run -p mneme-cli -- memory retain /tmp/mneme-workspace forget \
  --scope project:cedar --actor author --idempotency-key forget-1 \
  --source <source-id>
cargo run -p mneme-cli -- memory retention-status /tmp/mneme-workspace <operation-id>
cargo run -p mneme-cli -- memory retention-resume /tmp/mneme-workspace <operation-id>
cargo run -p mneme-cli -- memory retention-audit /tmp/mneme-workspace <operation-id>
cargo run -p mneme-cli -- document import /tmp/mneme-workspace docs/notes.adoc \
  --scope project:cedar --actor author --idempotency-key doc-1 --dry-run
cargo run -p mneme-cli -- document preview /tmp/mneme-workspace <document-id>
cargo run -p mneme-cli -- document anchors /tmp/mneme-workspace <document-id>
cargo run -p mneme-cli -- document extract /tmp/mneme-workspace <document-id>
```

`command.json` is a versioned `mneme.workspace-command` document; its records
are tagged Preserves values and its source/publication bytes are strict Base64.
`memory` commands inspect the same committed revision with evidence, decisions,
derivation eligibility, and bounded excerpts. See
[implementation decisions](docs/implementation-decisions.md#canonical-workspace-decisions)
and [evidence decisions](docs/implementation-decisions.md#evidence-memory-decisions).
`memory retain` supports `expire`, `retract`, `prune`, and `forget`. A dry run
prints the authorized impact plan; execution commits the eligibility barrier
before physical cleanup. Retention cleanup is separately resumable, and a
divergent working-file edit is preserved rather than deleted. See
[retention decisions](docs/implementation-decisions.md#memory-retention-decisions).
`document import` validates the exact managed working-file bytes; use
`document move`, `bind`, and `property` for localized mutations. Preview is a
bounded safe subset, not general Asciidoctor compatibility. See
[the AsciiDoc source guide](docs/asciidoc.md) and
[document decisions](docs/implementation-decisions.md#document-authoring-decisions).

Useful evaluation commands are:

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
When the Rats/Iced UI lands, its build inputs and the installed-binary runtime
wrapper must be added here with real evidence.

Required completion commands are recorded by `scripts/loop-state.mjs`; they
include locked workspace tests, doctests, formatting, Clippy, `just acceptance`,
`nix build --no-link .#default`, and `nix flake check --no-write-lock-file`.
The future `just acceptance` recipe must exercise production CLI/MCP/UI behavior,
recovery, scope and erasure, and evaluation reports. The recipe exists now and
runs the real `mneme` evaluation harness; it fails while required capabilities
remain unimplemented, so the planning scaffold cannot satisfy the application
gate.

Nix checks include Rust formatting and locked Clippy/workspace tests. Preserve
the existing documentation and loop-control checks, and extend the Rust checks
with new suites as capabilities are added. Keep generated build outputs in
ignored directories; never ignore source files to hide failures.

## Update dependencies deliberately

Change the exact input revision in flake.nix, update the lock with `nix flake
lock`, and verify the result. Change rust-toolchain.toml only to a version
available in the pinned overlay. Keep shell, application package, and check
toolchains aligned. Review Cargo and npm lockfile changes, including licenses and
native build requirements, with the corresponding feature change.

See [the OMP loop guide](docs/implementation-loop.md) for starting, stopping,
resuming, and recording completion evidence.

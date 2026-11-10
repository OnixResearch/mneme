# Development with Nix

Mneme's product implementation is Rust. The repository currently contains its
specifications and development/loop infrastructure; there is no Cargo application
or application package yet. The [implementation prompt](prompts/implement-mneme.md)
requires adding real Rust behavior and Nix packaging in the first implementation
milestones.

## Enter the shell

Use a Nix installation with `nix-command` and `flakes` enabled:

```sh
nix develop
just setup
just check
```

If those Nix features are not enabled in your configuration, the equivalent entry
command is:

```sh
nix --extra-experimental-features 'nix-command flakes' develop
```

The shell does not install tools globally or run npm automatically. `just setup`
installs the pinned OpenSpec development dependencies with lifecycle scripts
disabled. `just check` validates the specifications, links, plan lifecycle, and
loop-control tooling. Those checks do not claim a running application exists.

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
| Project dependencies | Cargo.lock once the application workspace exists |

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
just check                      # specification, documentation, tooling tests
just specs                      # active OpenSpec changes
just status                     # artifact status
nix fmt -- flake.nix             # format the Nix flake
nix flake check --no-write-lock-file
```

At this stage the Nix checks cover structural documentation and the loop
controller. The full OpenSpec validation runs through `just check` after setup.
There is intentionally no default application package or dummy executable.

Useful evaluation commands are:

```sh
nix flake show --all-systems --no-write-lock-file
nix flake check --all-systems --no-build --no-write-lock-file
nix develop --command rustc --version
nix develop --command cargo clippy --version
nix develop --command rust-analyzer --version
```

## Build contract for implementation

The implementation loop must add a real Cargo workspace and a
`packages.<system>.default` that builds the application using the same toolchain
as the shell. A typical starting point is
`pkgs.makeRustPlatform { cargo = rustToolchain; rustc = rustToolchain; }` with
`buildRustPackage` and the committed Cargo lock. A pinned Crane input is also
acceptable when it earns its additional complexity. Resolve dependency hashes
from the actual locked inputs, never placeholder hashes.

Required completion commands are recorded by `scripts/loop-state.mjs`; they
include locked workspace tests, doctests, formatting, Clippy, `just acceptance`,
`nix build --no-link .#default`, and `nix flake check --no-write-lock-file`.
The future `just acceptance` recipe must exercise production CLI/MCP/UI behavior,
recovery, scope and erasure, and evaluation reports. It is deliberately absent
until implemented, so the planning scaffold cannot satisfy the application gate.

Extend Nix checks with actual Rust build/test/lint checks when code is added.
Preserve the existing documentation and loop-control checks. Keep generated
build outputs in ignored directories; never ignore source files to hide failures.

## Update dependencies deliberately

Change the exact input revision in flake.nix, update the lock with `nix flake
lock`, and verify the result. Change rust-toolchain.toml only to a version
available in the pinned overlay. Keep shell, application package, and check
toolchains aligned. Review Cargo and npm lockfile changes, including licenses and
native build requirements, with the corresponding feature change.

See [the OMP loop guide](docs/implementation-loop.md) for starting, stopping,
resuming, and recording completion evidence.

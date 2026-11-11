# Design: Octet lint gate

## Context

Octet ships a Cargo subcommand (`cargo-octet`), a Dylint library, a pinned Rust
toolchain, and a first-party Nix helper (`lib.mkConsumerCheck`) for downstream
checks. Consumers own two configuration surfaces:

- `dylint.toml` for lint tuning, disabled lints, and rollout thresholds;
- `[workspace.metadata.octet]` for the default package scope and cargo-check
  tail.

Octet is AGPL-3.0-or-later tooling. It is a development/CI dependency only; no
Octet source is copied into Mneme and no Octet crate is linked into the
application.

## Decisions

### Pin one pushed revision

The flake input pins
`git+ssh://git@github.com/OnixResearch/octet?rev=2bdd581980eef7f6ec8363ffa20ab9f3c798c9ee`,
the current pushed `origin/main` revision. The input does not follow Mneme's
nixpkgs or rust-overlay; Octet's helper imports its own pinned nixpkgs
internally, and Mneme's toolchain must not change because of a lint tool. The
lockfile records the full closure.

### First scope is the pure core

`[workspace.metadata.octet]` sets:

```toml
default_scope = ["-p", "mneme-core"]
cargo_check_args = ["--lib"]
```

`mneme-core` has no native or GUI dependencies, so the vendored offline check is
fast and does not need the Rats source copy. Extending to store/evidence crates
is a separate reviewed scope change.

### Starter profile

`dylint.toml` uses Octet's documented starter profile: the high-noise,
purity-effect, and inventory-only families stay disabled with their rollout
reason, while the low-noise lints remain enabled. Disabled lint names are
explicit in the file; unknown names are not invented. The file records that the
disabled set is temporary rollout debt to re-evaluate, not a permanent policy.

### Find and fix real findings

Before suppressing anything, run the pinned runner against `mneme-core` and fix
what the enabled lints report. If a finding is a genuine false positive or
requires a policy decision, record it in the rollout notes and either:
- a narrow, named allow attribute with a reason, or
- a `disabled_lints` entry with the reason and a cleanup condition.

No baseline file is used to hide findings in the first adoption.

### Check wiring

`checks.octet-core = octet.lib.mkConsumerCheck { src = self; cargoLock =
./Cargo.lock; ... }` uses Octet's own toolchain, Dylint driver, and vendored
dependency config. It is included in `nix flake check`. The dev shell exposes
`cargo-octet` so `cargo octet check` is available interactively; `apps.octet`
provides the same runner through `nix run`.

The dev shell's `cargo-octet` comes from Octet's flake and uses its own
toolchain. Mneme's cargo commands continue to use the pinned 1.99.1 toolchain.

## Risks

- The input is a private SSH dependency. Builds without access cannot evaluate
  it; the gate is part of the trusted development environment, not an offline
  consumer build.
- Octet's first run may report many findings even in the starter profile. The
  fix loop is bounded to `mneme-core`; if a finding needs a design change, it is
  documented rather than silently disabled.
- Adding a second nixpkgs/rust closure increases the lockfile and first-build
  time. Subsequent builds reuse the pinned derivation.
- Octet's license is AGPL; using it as a tool preserves Mneme's license. This is
  recorded in the implementation decisions and README.

## Migration

No runtime migration. Developer environments gain `cargo-octet`; CI gains one
check. Removing the gate later is deleting the input, config, and check.

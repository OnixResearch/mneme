# Tasks

## Upstream Rising-Tide (`brittonr/aspen`, `origin/molten`)
- [ ] Sync local `brittonr/aspen` tracking to `origin/molten` and claim narrow scope in `crates/molten-node-host`.
- [ ] Implement the `LocalPersonalNode` single-node profile in `molten-node-host` (auto-bootstrapped local UCAN trust root + `SO_PEERCRED` session delegation + `< 50 ms` cold start with zero quorum wait, sharing the exact `fabric-port-descriptor-v1` contract as clustered nodes) with unit and fault-recovery tests.

## Engine (`OnixResearch/mneme-core`)
- [ ] Define canonical Preserves schemas and `fabric-port-descriptor-v1` descriptors for `mneme.{recall,epistemic,datalog,doc,retention}.v1` backed by `mneme-api` and `mneme-kernel`.
- [ ] Implement `mneme-memory-ext` (`checkpoint` / `recover` lifecycle callbacks + Basalt/UCAN scope/authority mapping onto Mneme `Access` & `ScopePolicy` + `pinned::Fence` erasure checks).
- [ ] Verify fail-closed refusal on expired, revoked, over-scoped, or under-authorized UCAN grants before any store read or write executes.

## App (`OnixResearch/mneme`)
- [ ] Pin updated `mneme-core` and `origin/molten` (`molten-core`, `molten-node-host`) revisions cleanly across `Cargo.toml`, `Cargo.lock`, and `flake.nix`.
- [ ] Route `mneme-desktop`, `mneme-cli`, `mneme agent mcp` (thin Code Mode proxy), and Python/TS SDK transports through Mneme's admitted Molten fabric ports.
- [ ] Retire `mnemed` and `crates/mneme-cli/src/exchangecmd/aspen.rs` once full integration parity tests pass (including multi-client concurrency, kill-9 supervisor recovery, and `<= 50 ms` offline personal-vault startup).
- [ ] Update NixOS fleet/curator modules (`packaging/nixos/`, `dots-onixos`) to host `mneme-memory-ext` on `molten-node-host` and pass `just check` + `just rust-test`.

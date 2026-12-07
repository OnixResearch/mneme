# Tasks

## Phase 1 — Aspen Exchange Transport Vertical Slice
- [x] Author Cairn change (`proposal.md`, `design.md`, `tasks.md`) under `.cairn/changes/add-aspen-distributed-backend/`.
- [x] Implement `mneme.aspen-exchange-envelope.v1` codec, strict relative-path and SHA-256 verification, Unix-socket client, and bounded local reference relay in `crates/mneme-cli/src/exchangecmd/aspen.rs`.
- [x] Wire `mneme exchange aspen-push`, `mneme exchange aspen-pull`, and `mneme exchange aspen-serve` into `crates/mneme-cli/src/exchangecmd.rs`.
- [x] Add end-to-end integration test (`crates/mneme-cli/tests/aspen_exchange.rs`) exercising two Mneme workspaces syncing signed records over a live Unix socket with trust verification.

## Phase 2 — Mneme side (this repository)
- [x] Define `mneme.aspen-query-rpc.v1` (`crates/mneme-cli/src/exchangecmd/aspen/rpc.rs`): `recall-lexical`, `query-datalog`, `dispatch-curator`, `put-barrier`, `get-barrier`, each pinned to one granted `scope`, refused without allowlisted `authorityRefs`, refusing unknown and operation-foreign fields, with item/byte/work/row/time bounds and a killed-on-deadline child for Datalog and curation.
- [x] Extend `mneme exchange aspen-serve` with `--workspace`, `--allowed-scope`, and `--authority`; an authority allowlist also gates every exchange-envelope operation except `health`, and socket I/O carries read/write timeouts.
- [x] Add `mneme exchange aspen-recall`, `aspen-query`, `aspen-curate`, and `aspen-barrier` clients.
- [x] Record monotonic per-scope `(scope, eligibility_generation, head_digest)` barriers in the relay store (`aspen/state.rs`): regressions and same-generation conflicts are refused; `aspen-push` declares its scope heads; a bundle below a recorded barrier is refused on `put-bundle`, withheld from `list-bundles`, and refused on `get-bundle`, and an undeclared bundle is fenced once any barrier exists.
- [x] Make `dispatch-curator` revision-pinned and idempotent: it runs `mneme memory discover-relations` only when the workspace revision moved past the last curated revision and records the post-curation revision.
- [x] Add NixOS module `packaging/nixos/aspen-curator.nix` (`services.mneme.aspenCurator`): hardened `DynamicUser` relay plus a curator timer dispatching curation through the relay.
- [x] Extend `crates/mneme-cli/tests/aspen_exchange.rs`: exact recall hits and Datalog rows on a live relay, fail-closed refusals (ungranted scope, missing/unknown authority, unknown or foreign fields, over-limit bounds), idempotent curator dispatch across a revision advance, and barrier monotonicity with stale-bundle fencing.

## Phase 2 — external (`brittonr/aspen`, not done here)
- [ ] Bind both schemas into `brittonr/aspen`'s `node-control` daemon and Iroh federation replication, mapping `authorityRefs` to Basalt/UCAN capability grants instead of this relay's static allowlist.
- [ ] Replicate per-scope barriers through Trellis Raft so every participating node enforces the same floor. Until then the floor is per relay, and generations are comparable only between peers that share a coordinated generation.

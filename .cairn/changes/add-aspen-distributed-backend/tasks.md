# Tasks

## Phase 1 — Aspen Exchange Transport Vertical Slice
- [x] Author Cairn change (`proposal.md`, `design.md`, `tasks.md`) under `.cairn/changes/add-aspen-distributed-backend/`.
- [x] Implement `mneme.aspen-exchange-envelope.v1` codec, strict relative-path and SHA-256 verification, Unix-socket client, and bounded local reference relay in `crates/mneme-cli/src/exchangecmd/aspen.rs`.
- [x] Wire `mneme exchange aspen-push`, `mneme exchange aspen-pull`, and `mneme exchange aspen-serve` into `crates/mneme-cli/src/exchangecmd.rs`.
- [x] Add end-to-end integration test (`crates/mneme-cli/tests/aspen_exchange.rs`) exercising two Mneme workspaces syncing signed records over a live Unix socket with trust verification.

## Phase 2 — Remote Query, Curator RPC & Raft Coordination
- [ ] Bind `mneme.aspen-exchange-envelope.v1` directly into `brittonr/aspen`'s `node-control` daemon & Iroh federation replication.
- [ ] Add `mneme.aspen-query-rpc.v1` read-only remote recall and Datalog queries gated by Basalt/UCAN scope capabilities.
- [ ] Add NixOS systemd service module pairing an Aspen node with incremental `mneme memory discover-relations` curation.
- [ ] Coordinate per-scope `eligibility_generation` deletion barriers via Trellis Raft.

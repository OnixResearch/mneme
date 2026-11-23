# Why

Mneme currently operates as a local-first embedded workspace (SQLite + immutable blob store) whose multi-device synchronization (`mneme exchange`) relies on an external shared folder. Running Mneme across multiple workstations and agents (for example, `aspen3`, `britton-desktop`, and DGX Spark hosts) requires an authenticated, content-addressed, policy-gated distributed transport and optional remote query/curator execution.

`brittonr/aspen` (Molten) already provides a canonical Preserves + BLAKE3 envelope spine, Iroh P2P transport (`iroh-blobs`, `iroh-docs`, `iroh-gossip`), Basalt/UCAN capability preflight, Trellis Raft control-plane consensus, and a NixOS service daemon. Bridging Mneme to Aspen lets Mneme gain distributed replication and remote background curation without weakening Mneme's local-first authority, Ed25519 trust model, or deletion-barrier guarantees.

# What Changes

## Phase 1 — Aspen Exchange Transport Adapter (implemented in this slice)
- Define the versioned Unix-socket transport contract `mneme.aspen-exchange-envelope.v1` (`put-bundle`, `put-chunk`, `list-bundles`, `get-bundle`, `get-chunk`, `health`) carrying explicit `authorityRefs`, `device`, `relPath`, SHA-256 content digests, and base64 payloads, returning fail-closed receipts (`admitted` | `refused`).
- Add `mneme exchange aspen-push`, `mneme exchange aspen-pull`, and `mneme exchange aspen-serve` in `mneme-cli`:
  - `aspen-push` invokes Mneme's existing signed `exchange::export` into a bounded staging directory and streams signed bundles + asset chunks over the Aspen Unix socket with SHA-256 verification.
  - `aspen-pull` lists and fetches peer bundles + chunks from the Aspen Unix socket, verifies path safety and content digests, and imports via Mneme's existing `exchange::import` (preserving Ed25519 peer-key trust, scope allowlists, and deletion-barrier-first ordering).
  - `aspen-serve` provides a bounded local Unix-socket reference relay backed by a content-checked directory store for local multi-workspace sync and conformance testing.

## Phase 2 — Remote Query, Curator RPC & Raft Scope-Head Coordination (planned)
- Expose bounded read-only remote queries (`mneme.aspen-query-rpc.v1`: lexical recall, Datalog queries, belief/conflict inspection) over Aspen's Iroh/node-control fabric gated by Basalt/UCAN scope grants.
- Dispatch background curator jobs (`mneme memory discover-relations` and bounded consolidation) over Aspen JobDag with revision-pinned idempotency.
- Coordinate per-scope head digests and `eligibility_generation` deletion barriers across peers via Trellis Raft so forgotten data cannot be resurrected by stale peers.

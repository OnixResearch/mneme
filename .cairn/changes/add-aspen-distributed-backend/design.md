# Design: Aspen-Backed Distributed Backend for Mneme

## Trust and Authority Boundary

Mneme never delegates trust, belief promotion, or erasure authority to the transport layer:

1. **Authoring & signatures stay in Mneme.** Every bundle pushed over Aspen is produced by `mneme_desktop::notes::exchange::export` and signed with the originating device's Ed25519 key.
2. **Admission & barriers stay in Mneme.** Every bundle pulled from Aspen is imported through `mneme_desktop::notes::exchange::import`, which verifies peer keys against the local `trust.json` allowlist, refuses out-of-scope records, and applies deletion barriers before records.
3. **Transport integrity is fail-closed.** Every bundle and asset chunk transferred over `mneme.aspen-exchange-envelope.v1` carries an explicit SHA-256 hex digest. Both sender and receiver verify digests and canonical relative paths (rejecting `..`, leading `/`, null bytes, or oversized frames).

## Wire Contract (`mneme.aspen-exchange-envelope.v1`)

Newline-delimited JSON messages over a local Unix domain socket (`--socket <PATH>`):

- **Request**: `{ schema, op, device?, relPath?, authorityRefs?, sha256?, bytesBase64? }`
  - `op`: `"health"` | `"put-bundle"` | `"put-chunk"` | `"list-bundles"` | `"get-bundle"` | `"get-chunk"`
- **Response**: `{ schema, decision: "admitted" | "refused", detail?, entries?, sha256?, bytesBase64? }`

## Phase 2 Extension Seam

Because every request carries `authorityRefs` and returns a `decision: admitted | refused` receipt matching Aspen's `NodeControlReceipt` shape, Phase 2 adds:
- `query-datalog` / `recall-lexical` read-only operations over Iroh peer streams.
- `dispatch-curator` triggering `mneme memory discover-relations` on revision advance.
- Trellis Raft scope-head and `eligibility_generation` barrier replication across participating Aspen nodes.

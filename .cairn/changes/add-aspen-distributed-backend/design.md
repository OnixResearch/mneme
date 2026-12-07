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

`put-bundle` also carries `scopeHeads: [{ scope, eligibilityGeneration, headDigest }]`, the state the pushing workspace exported from. Unknown request fields are refused.

## Phase 2 Wire Contract (`mneme.aspen-query-rpc.v1`)

Served on the same socket; the relay routes a frame by its `schema`.

- **Request**: `{ schema, op, scope, authorityRefs, query?, limit?, maxBytes?, revision?, rulesJson?, relation?, maxWork?, maxRows?, timeoutMs?, eligibilityGeneration?, headDigest? }`
  - `recall-lexical` (`query`, `limit` ≤ 64, `maxBytes` ≤ 256 KiB, `revision`): lexical recall with access to exactly `scope`; every hit must reference only current records of `scope`.
  - `query-datalog` (`rulesJson` ≤ 1 MiB, `relation`, `limit` ≤ 1000, `maxWork` ≤ 1,000,000, `maxRows` ≤ 10,000, `timeoutMs` ≤ 30 s, `revision`): runs `mneme memory query` in a child that is killed at its deadline; rows are sorted and the build's completeness is returned unchanged. `attach` is not expressible.
  - `dispatch-curator` (`timeoutMs` ≤ 120 s): runs `mneme memory discover-relations` only when the workspace head differs from the last curated revision, then records the post-curation revision; returns `{ baseRevision, revision, candidates, skipped }`.
  - `put-barrier` (`eligibilityGeneration`, `headDigest`) / `get-barrier`.
- **Response**: `{ schema, decision: "admitted" | "refused", detail?, result? }`

Authority: the relay holds a static allowlist (`--authority`) and granted scopes (`--allowed-scope`). A query request is refused unless the allowlist is non-empty, every presented reference is in it, the scope is granted, and the request carries only fields its operation reads. Once an allowlist exists, exchange operations other than `health` need allowlisted references too. Phase 2 in `brittonr/aspen` replaces the static allowlist with Basalt/UCAN grants.

## Scope Barriers

The relay store keeps `.aspen-relay/state.json` (device identifiers may not begin with `.`), re-read per request and replaced by rename:

- A barrier `(scope, eligibilityGeneration, headDigest)` only advances. A lower generation, or a different digest at the same generation, is refused.
- Once any barrier exists, `put-bundle` must declare scope heads, and every declared head must reach its scope's barrier. Stored bundles whose recorded heads fall below a later barrier are withheld from `list-bundles` and refused by `get-bundle`, so a stale peer cannot resurrect what a forget removed.
- Generations are per workspace. The floor is meaningful only between peers that share a coordinated generation, which is what Trellis Raft replication provides. Until that lands, each relay enforces its own floor.

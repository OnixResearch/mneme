# Agent API evaluation

Reviewed 2026-11-11 for `add-agent-memory-api`. This records the shared command
surface, local authorization boundary, transport mapping, and known operation
limits. It does not claim a remote service or production identity system.

## Shared command surface

`mneme-api` owns validation and execution for:

- `record` — generic validated records and source blobs through the coordinator.
- `accept` — explicit acceptance decision plus assertion revision.
- `recall` — bounded lexical/vector recall, with structured mode reported
  unavailable when no Datalog request is attached.
- `explain` — bounded evidence, decision, derivation, and corroboration view.
- `revise` — explicit supersede/correct, dispute, or retract transition.
- `resume` — read-only checkpoint view with episodes, attempts, observations,
  verified outcomes, and changed-revision disclosure.
- `forget` — retention-backed logical and physical progress receipt.
- `proposal.inspect` — retained proposal status without promotion.
- `capabilities` — versions, operations, and modes.

Commands and results are versioned tagged JSON documents using the typed-records
mapping. A command has `format`, `version`, `request-id`, `operation`, and
`payload`; a result has `format`, `version`, `request-id`, `operation`, `status`,
optional `context`, `data`, and optional structured `error`. The exact Preserves
value distinctions inside payloads and results are preserved by
`encode_document`/`decode_document`.

## Local authorization

A session is a local JSON file with a principal, workspace root, and explicit
scope allowlist. The API checks the command scope against that allowlist before
opening the workspace, searching content, reading receipts, or mutating. Caller
scope labels never grant access. Results include scope, workspace revision, and
current eligibility generation. Recall and explain recheck the eligibility
barrier; a changed generation retries once and otherwise returns a conflict.

This is local-process authorization, not a remote identity service. The session
file must be protected by host filesystem permissions.

## Transports

- CLI: `mneme agent execute --session <file> [command.json|-]` prints the tagged
  result on stdout. Non-OK results exit 2; diagnostics are on stderr. Parse
  failures also produce a structured tagged error result.
- Capabilities: `mneme agent capabilities --session <file>`.
- MCP: `mneme agent mcp --session <file>` serves newline-delimited JSON-RPC over
  stdin/stdout. `initialize`, `ping`, `tools/list`, and `tools/call` are
  implemented. Tool `mneme_command` accepts a tagged `document`; tool
  `mneme_capabilities` returns the API capability document. Only JSON-RPC
  messages are written to stdout.

The `api/cli`, `api/mcp`, and `api/errors` suites compare direct core calls with
the CLI and MCP adapters at the same workspace revision and test denied scope,
idempotent retry, changed-key conflict, and unsupported versions.

## Coordinator and lifecycle semantics

- Mutations carry a base revision and scoped idempotency key. `Memory::commit_at_base`
  validates the batch and then calls the coordinator with the caller's base, so
  lost-response retries return the original revision while stale bases and
  changed-key reuse return conflicts.
- Acceptance and revision operations build explicit decision records and
  assertion revisions; they never make a proposal accepted implicitly and never
  erase source history.
- `resume` only reads a checkpoint. It reports attempts without promoting them to
  outcomes and reports checkpoint/current revision differences.
- `forget` delegates to retention and returns logical withdrawal,
  `physical_cleanup_complete`, cleanup counts, and limitations. A tombstone alone
  is never presented as complete physical deletion.
- Recall never establishes factual absence. The API preserves recall's
  execution, coverage, candidate, omission, index-version, and boundary fields.

## Reuse boundary

`brittonr/memory-ir` is AGPL-3.0-only. Its query/store policy principles informed
the need for explicit epochs, authority, and cache identity, but no source is
imported, linked, or copied. The API validation, session allowlist, coordinator
calls, and transport envelopes are implemented in this repository. The CLI and
MCP adapters contain no independent database writes or inference.

## Known limits

- Scope authorization is a local allowlist; there is no remote authentication,
  multi-user identity, or network listener.
- Token budgeting is byte-based. No tokenizer identifier is accepted, so there
  is no invented token count.
- `correct` is an explicit supersession alias; a replacement assertion is
  recorded separately and linked by `superseded-by`. `proposal.inspect` exposes
  proposed status; rejection can be represented by an explicit retraction
  transition rather than a separate lifecycle value.
- Structured recall is unavailable through the transport unless a future
  versioned rule request is added; lexical/vector recall remains usable.
- Resume reports stored facts but cannot discover external effects that were never
  recorded.

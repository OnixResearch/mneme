# Agent API evaluation

Reviewed 2026-11-12 for `add-agent-memory-api`. This records the shared command
surface, local authorization boundary, transport mapping, and known operation
limits. It does not claim a remote service or production identity system.

## Shared command surface

`mneme-api` owns validation and execution for:

- `record` — generic validated records and source blobs through the coordinator.
- `accept` — explicit acceptance decision plus assertion revision.
- `recall` — bounded lexical/vector recall; a structured request may carry a
  Datalog rule bundle (inline or by validated path) and is forwarded to the
  recall service. The response carries execution, coverage, completeness, the
  absence flag and index versions.
- `explain` — bounded evidence, decision, derivation, and corroboration view.
- `revise` — explicit supersede/correct, dispute, or retract transition.
- `resume` — read-only checkpoint view with episodes, attempts, observations,
  verified outcomes, and changed-revision disclosure.
- `image.read` — exact retained PNG/JPEG source revision, media type, dimensions,
  digest and typed original bytes; no local-file or network fallback.
- `forget` — retention-backed logical and physical progress receipt.
- `proposal.inspect` — retained proposal status without promotion.
- `capabilities` — versions, operations, and modes.

Commands and results are versioned tagged JSON documents using the typed-records
mapping. A command has `format`, `version`, `request-id`, `operation`, and
`payload`; a result has `format`, `version`, `request-id`, `operation`, `status`,
optional `context`, `data`, and optional structured `error`. Unknown or
wrong-typed members are refused, and `temporal` and the other enum members are
symbols, not strings. The exact Preserves value distinctions inside payloads and
results are preserved by `encode_document`/`decode_document`.

A result document is a deterministic function of workspace state and the
request. Recall results carry `context.at` and `budget`: `items`,
`context-bytes`, `quote-bytes` and `work` as `{used, allowed}`, and `time-ms` as
`{allowed, exhausted}`. No measured duration is written into a document, so the
same state and request produce the same bytes. Candidates carry
`support-limited` when their support was truncated, and each evidence entry
carries `eligible`. A recall that names no revision is served at the head read
once and discloses `stale` if a commit landed meanwhile. Every `invalid-input`
and `unsupported-version` error document carries at least one diagnostic object
with `code`, `stage`, `path` and `message`; the CLI prints diagnostics on
standard error. The `api/mcp` case `mcp-unsupported-tag-is-structured` and the
CLI/MCP parity cases exercise that path. API and MCP calls are bounded by their
time limit and cannot be cancelled mid-call.

## Local authorization

A session is a local JSON file with a principal, workspace root, and explicit
scope allowlist. The API checks the command scope against that allowlist before
opening the workspace, searching content, reading receipts, or mutating. Caller
scope labels never grant access. Results include scope, workspace revision, and
current eligibility generation. Recall and explain recheck the eligibility
barrier; a changed generation retries once and otherwise returns a conflict.

`crates/mneme-api/tests/api.rs::scope_is_authorized_before_content_or_receipt_lookup`
sends a cross-scope recall, explain, resume, forget and proposal inspection
through the service and requires a `denied` result with no context and no
revision change. The eval suites' `cross-scope-denied-before-content` case
exercises the record path; the integration test covers the reads.

This is local-process authorization, not a remote identity service. The session
file must be protected by host filesystem permissions.

## Transports

- CLI: `mneme agent execute --session <file> [command.json|-]` prints the tagged
  result on stdout and exits 2 for a non-OK result. A document that cannot be
  decoded produces a structured tagged error document on stdout, with its
  diagnostics.
- Capabilities: `mneme agent capabilities --session <file>`.
- MCP: `mneme agent mcp --session <file>` serves newline-delimited JSON-RPC over
  stdin/stdout. `initialize`, `ping`, `tools/list`, and `tools/call` are
  implemented. Tool `mneme_command` accepts a tagged `document`; tool
  `mneme_capabilities` returns the API capability document. Only JSON-RPC
  messages are written to stdout; diagnostics go to stderr. The server keeps
  one shared record cache for its lifetime, and it runs startup recovery before
  serving: each publication intent it settles is reported on standard error.
- MCP tool `mneme_image` takes `scope`, canonical `target` and optional workspace
  `revision`. It returns metadata plus MCP `image` content containing base64
  PNG/JPEG bytes. The shared API authorizes scope before opening content and
  rechecks the current eligibility generation before delivery; forgotten
  historical pins are unavailable too. This tool neither imports files nor
  generates image descriptions. The equivalent tagged `image.read` payload
  uses `scope`, `source`, `source-revision` and optional `revision`.

The `api/cli`, `api/mcp`, and `api/errors` suites compare direct core calls with
the CLI and MCP adapters at the same workspace revision and test denied scope,
idempotent retry, changed-key conflict, and unsupported versions.

## Coordinator and lifecycle semantics

- Mutations carry a base revision and a scoped idempotency key bound to a request
  fingerprint. `Memory::commit_at_base` validates the batch and then commits with
  `commit_bound`, and a replay first asks `replay_outcome`, so a retry of the same
  request returns the original revision while a stale base or a reused key with
  different content returns a conflict. The evidence for a *lost response*
  retry across processes is limited: the tests retry in process, and the
  fingerprint rule is what makes a cross-process replay safe.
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
- A structured recall request is forwarded, but it must name exactly one of an
  inline bundle or a validated bundle path, and the structured mode reports its
  own coverage; it does not make the recall response exhaustive.
- Resume reports stored facts but cannot discover external effects that were never
  recorded.

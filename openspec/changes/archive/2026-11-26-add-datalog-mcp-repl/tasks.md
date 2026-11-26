## 1. Engine REPL session (`mneme-core`)

- [x] 1.1 Add `ReplSession`, `ReplLimits`, `ReplSessionRequest`, and `ReplStepSummary` in `mneme-datalog` with incremental stratum re-evaluation and relation caching.
- [x] 1.2 Export `mneme_api::parse_rule` and map `mneme_datalog::Error::LimitExceeded` to `ApiErrorCode::Limit`.

## 2. MCP server exposure (`mneme-cli`)

- [x] 2.1 Expose `mneme_datalog_repl` (contract version 1) in `mneme agent mcp` with `open`, `add_rule`, `retract_rule`, `query_relation`, `status`, and `close`.
- [x] 2.2 Enforce per-call `LocalSession` authorization, revision pinning, bounded session registry, and capped default limits.

## 3. Verification

- [x] 3.1 Add `mneme-datalog` unit/integration tests for incremental rule addition/retraction, stratified negation, invalid rule rejection, and limit enforcement.
- [x] 3.2 Add `mneme-cli` MCP conformance tests covering `mneme_datalog_repl` lifecycle, stratified negation, invalid rule rejection, limit enforcement, and scope authorization.

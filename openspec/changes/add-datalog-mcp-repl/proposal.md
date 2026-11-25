# Add Dynamic Datalog REPL over MCP

## Why

Today `mneme memory query` evaluates each Datalog rule bundle from scratch (`publish: false`). In multi-turn investigation or cross-domain bridge discovery workflows, agents iteratively refine exploratory rules and query derived relations across turns. A session-scoped, read-only Dynamic Datalog REPL exposed via `mneme agent mcp` keeps derived exploratory relations cached across turns while enforcing revision pinning, scope authorization, and cumulative work/row/rule bounds.

## What Changes

- Add `ReplSession` in `mneme-datalog` to cache canonical base extents for one pinned `(scope, revision)` and incrementally maintain derived relations across `add_rule`, `retract_rule`, and `query_relation` calls.
- Export `mneme_api::parse_rule` and map `mneme_datalog::Error::LimitExceeded` to `ApiErrorCode::Limit`.
- Expose `mneme_datalog_repl` (contract version 1) in `mneme agent mcp` with actions `open`, `add_rule`, `retract_rule`, `query_relation`, `status`, and `close`.
- Enforce strict read-only evaluation (no commits or belief promotion), per-call scope authorization re-checks, deletion-barrier checks, and bounded session/step limits.

## Capabilities

### New Capabilities

- `datalog-mcp-repl`: Bounded, deterministic, read-only session-scoped Dynamic Datalog REPL over local stdio MCP.

### Modified Capabilities

- None.

## Dependencies

- `add-datalog-views` owns the underlying stratified Datalog profile, rule validation, and bounded evaluator.
- `add-agent-memory-api` owns local session authorization and tagged-JSON rule parsing.
- `add-typed-mcp-tools` owns the versioned MCP tool contract conventions.

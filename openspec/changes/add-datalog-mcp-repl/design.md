# Design: Dynamic Datalog REPL over MCP

## Architecture

1. **Engine session state (`mneme-datalog::repl::ReplSession`)**:
   - Opens against one explicit `WorkspaceRevisionId` (or resolves head once at `open` and pins it) and one `ScopeId` under `mneme_memory::Access`.
   - Loads canonical base extents (`entity`, `relation`, `assertion`, `denial`, `hypothesis`, `evidence`, `document`, `derivation`, `source`) once into a `BaseSnapshot`.
   - `add_rule` validates the candidate `RuleBundle` (safety, arity, canonical schema, stratification, forbidden operations) before mutating state, then clears and re-evaluates only the affected derived predicates while preserving unaffected cached relations.
   - `retract_rule` removes one rule by id, re-validates the remaining bundle, and re-evaluates only affected derived predicates.
   - `query_relation` reads materialized rows from the session's `Build`, re-checking `eligibility_generation` and reporting `stale` if head moved since `open`.
   - Enforces `ReplLimits` (`per_step`, `max_total_work`, `max_rules`, `max_total_rows`) and rolls back failed steps while charging their work.

2. **MCP adapter (`mneme-cli::agentcmd::datalog_repl`)**:
   - Exposes `mneme_datalog_repl` (`contract_version: 1`) with `additionalProperties: false`.
   - Maintains a bounded in-memory `ReplRegistry` (max 16 active sessions) inside `serve_loop`.
   - Re-reads `LocalSession` on every call and verifies `authorize(&scope)` and session-scope match before touching any session state.
   - Caps caller-supplied limits at the server's default bounds.

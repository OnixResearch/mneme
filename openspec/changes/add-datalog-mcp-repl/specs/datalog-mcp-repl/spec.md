# Dynamic Datalog REPL over MCP

## Purpose

Expose a bounded, deterministic, read-only, revision-pinned Dynamic Datalog REPL over `mneme agent mcp` so agents can incrementally assert and retract exploratory rules and query derived relations across turns without mutating committed workspace records.

## ADDED Requirements

### Requirement: Session-scoped read-only Dynamic Datalog REPL

The MCP server SHALL advertise `mneme_datalog_repl` (contract version 1) supporting `open`, `add_rule`, `retract_rule`, `query_relation`, `status`, and `close` pinned to one workspace revision and scope, without mutating committed records.

#### Scenario: Incremental rule addition, stratified negation, and retraction

- **GIVEN** an authorized MCP client opens a `mneme_datalog_repl` session pinned to a workspace revision
- **WHEN** it adds exploratory rules including stratified negation over derived relations, queries a derived relation, and retracts a rule
- **THEN** unaffected cached relations are reused, stratified queries return deterministic rows with provenance and coverage, and retracted rules no longer contribute derived rows.

#### Scenario: Invalid rule rejection preserves session state

- **GIVEN** an open `mneme_datalog_repl` session with active rules
- **WHEN** the client submits an unsafe, non-stratified, duplicate-id, or schema-mismatched rule
- **THEN** the server rejects the rule with a structured diagnostic and leaves the active rule set and materialized relations unchanged.

### Requirement: Bounded session limits and per-call authorization

The REPL SHALL enforce per-step and cumulative session limits (work, rows, rules, time, and concurrent sessions) and SHALL re-check `LocalSession` scope authorization and deletion barriers on every call.

#### Scenario: Limit enforcement and scope revocation

- **GIVEN** a `mneme_datalog_repl` session with bounded limits or a modified `LocalSession` file
- **WHEN** a rule exceeds the work, row, or rule bound, or the scope is removed from `LocalSession`
- **THEN** the server fails closed with a structured limit or denial error and performs no durable mutation.

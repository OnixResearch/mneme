# Add bounded query modes

## Why

The optional Prolog adapter already reads one authorized immutable image, but
one generic query result does not say whether the caller asked a ground
question, one qualifying answer, all derivations, or a bounded set of distinct
bindings. That ambiguity can turn a found answer into an implied exhaustive
answer, or count duplicate derivations as independent evidence.

## What Changes

- Add explicit `GroundTest`, `FindOne`, `Enumerate`, and `Collect` request modes
  with mode-specific result shapes and truthful completion/exhaustiveness.
- Permit declared goal/rule variables without weakening finite ground-term,
  assumption, rule-safety, or output-binding validation.
- Bind each worker response frame to request, profile, ordered rules, input
  order, immutable image, and mode; reject crossed, malformed, lossy, or
  unexpected binding readback.
- Enforce solution, combined stdout/stderr byte, and wall-time limits while the
  worker produces output; count unique binding frames for `Collect`.
- Route the shared `reason.query` API operation and `mneme memory prove --mode`
  through the existing authorized service, let CLI callers mark repeated
  `--local VARIABLE` bindings, and preserve the generic MCP command.

## Capabilities

### New Capabilities

- `bounded-query-modes`: explicit mode/result/completeness contracts exercised through the authorized reasoning adapter.

### Modified Capabilities

- `prolog-reasoning`: Explicit bounded query modes and request-bound typed
  binding readback.

## Dependencies

- `add-prolog-reasoning` supplies the bounded reasoning adapter being extended.
- `add-datalog-views` and `add-agent-memory-api` provide selected immutable
  inputs and the shared authorized command boundary.
- `extract-headless-engine` owns the current app/engine repository boundary;
  query semantics remain in the existing `mneme-prolog` crate.
- `add-typed-mcp-tools` retains the generic command transport; it does not
  introduce a second reasoning endpoint.

This package records the #9 contract delta. It does not qualify an engine by
source inspection or fake-worker tests alone; real pinned Scryer runs and the
parent-owned gates remain required.

# Typed MCP tool design

## Contract

Each operation-specific tool has an independent `contract_version` and `request_id`. Version 1 uses snake-case JSON argument names, canonical lowercase hexadecimal identifiers, `class:local` scope labels, and RFC 3339 timestamps. Scope labels are data, never authority. Tool-list schemas set `additionalProperties` to false; the adapter returns field-addressed tagged diagnostics for unknown, missing, or wrongly typed fields. Unsupported contract versions are compatibility errors.

Recall exposes the existing lexical, vector, and semantic modes, with the current API defaults for omitted temporal mode, modes, flags, and bounds. Semantic mode is a request only: the host-configured backend and its worker metadata are never supplied over MCP. The shared capability document distinguishes configured from unavailable semantic mode, and the normal recall service reports unavailable/fallback behavior. Byte/count/time bounds are canonical decimal strings to avoid client-side JSON-number rounding; the current API command decoder limits these values to `i64::MAX`. Structured queries, status filters, tokenizer identifiers, and reasoning operations are not added. Explain, resume, and proposal inspection accept only fields already represented by their shared commands.

Mutation wrappers require the shared base revision and scoped idempotency key. Record accepts each record and source byte string in the exact tagged Preserves mapping; identifier fields are converted only from canonical fixed-width hex. Acceptance, revision and retention selectors are lowered to their existing tagged command values. `record` never changes lifecycle. The service owns scope authorization, idempotency, conflicts, forget barriers, physical-cleanup reporting and result metadata.

## Architecture

The CLI MCP adapter dispatches the eight typed tool names to a small lowering module. It checks the version and strict wrapper shape, converts only declared scalar/enum/identifier fields, and uses the core tagged-value decoder for exact Preserves operands. It constructs one tagged command value and calls `ApiCommand::from_value`; `ApiService::execute` remains the sole authorization and operation boundary. The wrapper does not open storage or create a second service.

All successful outcomes are encoded with the shared API result encoder. Service failures keep their original typed result. Wrapper failures use the API structured error document with stable error class and field-addressed diagnostics, returned inside the MCP tool result; stdout remains newline-delimited JSON-RPC. The original `mneme_command`, `mneme_image`, and API `mneme_capabilities` behavior remains available. `tools/list` advertises the wrapper names and versioned input contracts.

Tagged record operands are decoded from the original raw argument text with duplicate-member rejection at every nesting level. This prevents ordinary JSON map parsing from collapsing malformed tagged distinctions before validation. The record and digest-selector schemas describe the exact recursive tag set, including decimal-text integers and base64 byte strings. Source bytes must be a tagged byte value, not text or an integer array. Unknown wrapper fields and recall modes beyond lexical/vector/semantic are rejected before command construction; other operation-specific enum and domain validation remains in the shared API parser.

## Alternatives

- Directly invoking storage or retention from an MCP tool was rejected because scope ordering, replay, conflict, suppression, and cleanup behavior would diverge.
- Flattening record values into ordinary JSON was rejected because symbols, strings, sets, dictionary key kinds, byte strings and arbitrary integers are distinct Preserves values.
- Advertising structured/reasoning query modes through this wrapper was rejected because this change owns only existing supported wrapper fields; the low-level shared command remains the interface for other API operations.
- A token-count budget was rejected because the shared API accepts byte budgets and no tokenizer contract.

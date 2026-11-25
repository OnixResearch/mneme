## Context

OnixResearch/mneme#91 adds a structured `derived` acquisition variant on
`source-revision` records so downstream conversion workflows (e.g. `#88`
`mneme pages convert`) can record their upstream canonical `source-revision` and
converter identity (`backend`, `backend-version`) natively.

## Decisions

- **Schema version 6 (`derived_v6`)**: `FieldType::DerivableAcquisition`
  extends `FieldType::Acquisition` to accept either a closed acquisition symbol
  or a `derived(source: pinned-ref<source-revision>, backend: symbol,
  backend-version: string)` record. Schemas 1–5 keep their existing field
  validation unchanged so v2/v5 `authored` and `imported` records continue to
  decode and verify without migration, while `derived(...)` is refused on
  schema <= 5.
- **Pin consistency and commit validation**: A `derived` source revision must
  also carry `derived-from` equal to `derived.source()`, and `mneme-memory`
  commit validation enforces that the upstream `source-revision` exists, is in
  the same scope, is available, and is not self-referential.
- **CLI inspection**: `mneme record validate` includes `acquisition=...` in
  its summary for `source-revision` records, and `mneme record show <file>`
  emits structured JSON including `acquisition`, `reproducible`, `derivation`,
  and `derivedFrom`.
- **Kernel boundary**: No decision in `crates/mneme-kernel` inspects
  `Acquisition`; the kernel crate and its Lean proofs remain unchanged.

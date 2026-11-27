# Tasks

## Phase 1 — Predicate Traits (`Functional`, `Inertial`) & Minimal-Support Antichains
- [x] Add `PredicateTrait::{Functional, Inertial}` schema metadata in `mneme-memory` and wire automatic `ValidTime`-overlap rebuttals for `Functional` predicates onto `mneme_kernel::argumentation`.
- [x] Implement Event-Calculus `Inertial` fluent interval clipping over half-open `[start, end)` `ValidTime` (enforcing strict non-promotion: `Proposed` events never clip `Accepted` fluents).
- [x] Implement bounded `PosBool(X)` DNF absorption to attach `minimal_supports` antichains to `Explanation` and `mneme explain --json`.

## Phase 2 — Declarative `.mneme` / `[mneme]` DSL, `mneme check`, & 3-Way Diffs
- [x] Build the deterministic `.mneme` parser and AsciiDoc fenced `[mneme]` block extractor compiling to canonical Mneme `Operation` batches (including `defeat` edges and explicit ratification gates).
- [x] Implement zero-write `mneme check <path> [--vault <root>] [--layer certain|shadow] [--json]` returning exit `0` clean / `1` on contradiction, functional violation, or stratification error.
- [x] Add `--layer certain|shadow` and 3-way `Active` / `Dead { reason }` / `Absent` classification across `bitemporal_diff`, CLI, and unified MCP surfaces.

## Phase 3 — Bundled Agent Skill & Verification
- [x] Author `skills/mneme/SKILL.md` and `skills/mneme/references/first-session.md` covering end-to-end authoring, checking, explanation, and lab-loop workflows.
- [x] Add golden DSL, reinstatement, antichain-absorption, `Dead`-vs-`Absent`, and skill doc-oracle tests; run `just check` and `npm run check`.

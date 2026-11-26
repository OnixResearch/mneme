# Design: Declarative `.mneme` DSL, Functional/Inertial Predicates, Defeat Antichains, & Agent Skill

Inspired by `jeffreykentjr/deloreis` (`a24c0c32`), adapted strictly to Mneme's fail-closed epistemic model (immutable content-addressed revisions, non-promotion of `Proposed` claims, Lean 4 verified kernel invariants).

## 1. Declarative `.mneme` Grammar & `mneme check`
- **File & Block Forms:**
  - Standalone `.mneme` files AND fenced `[mneme]` source blocks embedded inside `.adoc` workspace documents.
  - Core statements:
    - `scope <scope_id>` (e.g., `scope workspace:onix-engineering`)
    - `declare functional <predicate>`
    - `declare inertial <predicate>`
    - `propose <subject> <predicate> <object> [valid <start>..<end>] [source <ref>]`
    - `assert <subject> <predicate> <object> ...` (compiles to `Proposed` by default; `ratify` / explicit `--accept` flag required to emit `Accepted` promotion operations — preserves `#71` non-promotion)
    - `defeat <target_decision_or_assertion> because <reason_ref>` (compiles to `SupportRelation::Challenges` / explicit defeat edge in `mneme_kernel::argumentation`)
    - `event <id> at <timestamp> { sets <subject> <predicate> <object>; terminates <subject> <predicate> <object>; }`
    - `rule <head> :- <body>.` (forwarded to `mneme-datalog` stratified compiler)
- **Zero-Write Linter (`mneme check <path> [--vault <root>] [--layer certain|shadow] [--json]`):**
  - Parses `.mneme` / `[mneme]` blocks, evaluates against an ephemeral in-memory overlay on top of `<vault>` (or empty snapshot if `--vault` omitted).
  - Returns exit code `0` when consistent, exit code `1` on:
    1. Functional-predicate overlap (`>1` distinct active values for `(subject, predicate)` over intersecting half-open `[start, end)` `ValidTime`),
    2. Unresolved `Accepted` conflict / `UNDEC` grounding violation under `--strict`,
    3. Unstratified negation or invalid schema declaration.
  - Emits structured diagnostic spans (`file`, `line`, `col`, `code`, `conflicting_ids`, `minimal_antichains`).

## 2. `Functional` & `Inertial` Predicate Semantics
- **Predicate Metadata:** Stored as canonical schema assertions (`mneme:predicate_trait`) so traits participate in revision history, scoping, and sync with zero side-channel state.
- **`Functional`:** Within `add-bitemporal-algebra-and-datalog-mtl`, two assertions `(s, p, o1, [t1, t2))` and `(s, p, o2, [t3, t4))` with `o1 != o2` and `[t1, t2) ∩ [t3, t4) != ∅` automatically register an ASPIC+ rebuttal edge in `mneme_kernel::argumentation` (instead of requiring manual conflict-group rules).
- **`Inertial` (Event-Calculus Persistence):** An event asserting `(s, p, o)` at `t_start` projects a half-open fluent `[t_start, t_end)` where `t_end` is the earliest subsequent event timestamp that terminates `(s, p, o)` or sets `(s, p, o')` for a `functional` `p` within the same or strictly higher authority stratum (`Accepted` events never get clipped by `Proposed` events).

## 3. Decision-Level Defeat, Reinstatement, & Minimal-Support Antichains
- **Defeat & Reinstatement:** `defeat` statements compile directly onto `mneme_kernel::argumentation` (from `add-aspic-argumentation-and-subjective-logic`). Defeating an assertion or decision marks it `OUT`/`UNDEC` and withdraws its dependent derivations via `add-hansson-kernel-contraction-and-wf-withdrawal`; defeating or retracting the defeater automatically reinstates the original derivation in the next grounded fixpoint with zero destructive mutation.
- **Minimal-Support Antichains (`PosBool(X)` Absorption):**
  - Add a bounded, deterministic absorption pass on `Explanation::derivations` (`MAX_ANTICHAIN_SETS`, `MAX_ANCESTRY_NODES`): represent each derivation proof as a sorted `BTreeSet<AssertionId>` of leaf root supports, discard any set `S2` where another support set `S1 ⊂ S2`, and emit `minimal_supports: Vec<BTreeSet<AssertionId>>` on `Explanation` and `mneme explain --json`.
  - Guarantees every returned support set is minimal and independent (removing any single root breaks that support path; breaking all sets in the antichain is the exact minimal kernel incision).

## 4. `certain` vs `shadow` Layer UX & `Dead` vs `Absent` Diffs
- **Layers:**
  - `certain`: evaluates strictly over `Accepted` (and `ConflictResolution`) revisions.
  - `shadow`: evaluates `Accepted` plus `Proposed` overlay (clearly tagging every `shadow`-only derived fact and never silently promoting into `certain`).
- **3-Way Diff Taxonomy:** Extend `View::bitemporal_diff` and CLI/MCP diff outputs to classify every queried `(subject, predicate)` slot at cut `T` as:
  - `Active { value, layer, verdict }`
  - `Dead { value, reason: Retracted | Superseded | Defeated, since_rev }`
  - `Absent` (never asserted in the scope up to cut `T`).

## 5. In-Repo Agent Skill (`skills/mneme/SKILL.md`) & Doc-Oracle CI Gate
- Add `skills/mneme/SKILL.md` (concise workflow guide: workspace init/verify, `mneme check`, `propose` vs `ratify`, `explain` antichains, `lab ingest`/`frontier`, MCP parity) and `skills/mneme/references/first-session.md`.
- Add a lightweight CLI/MCP doc-oracle test in `crates/mneme-cli/tests/` (and hook into `npm run check`) that validates every command, flag, and JSON field referenced in `skills/mneme/SKILL.md` against the real `mneme` binary and MCP schema registry.

## Verification Plan
- **DSL & `mneme check` tests:** Golden `.mneme` and fenced `.adoc` fixtures covering clean pass (exit `0`), functional contradiction (exit `1`), inertial fluent clipping, and `Proposed`-cannot-clip-`Accepted` non-promotion invariant.
- **Reinstatement & Antichain tests:** Property test verifying absorption invariants (no set in `minimal_supports` is a strict subset of another; every original proof is a superset of at least one returned set) plus defeat → withdrawal → counter-defeat → reinstatement round-trip.
- **Diff & Layer tests:** Verify `Dead(Retracted)`, `Dead(Superseded)`, `Dead(Defeated)`, and `Absent` are never conflated across `certain` vs `shadow` views.
- **Skill Oracle test:** Fails CI if any subcommand or flag cited in `skills/mneme/SKILL.md` is removed or renamed.

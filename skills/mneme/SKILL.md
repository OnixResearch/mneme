---
name: mneme
description: Author, check, explain, diff, and query evidence-backed knowledge in a local Mneme workspace using the declarative `.mneme` / `[mneme]` DSL, CLI, lab loop, and MCP tools while strictly preserving epistemic non-promotion (`Proposed` vs `Accepted`).
---

# Mneme Agent Skill

Mneme is a local-first knowledge workspace and durable external memory with fail-closed epistemic semantics: immutable content-addressed revisions, explicit evidence spans, ASPIC+ defeat propagation with automatic reinstatement, bounded `PosBool(X)` minimal-support antichains, and strict non-promotion (`Proposed` claims are never silently promoted to `Accepted`).

For a step-by-step walkthrough from an empty directory, read [references/first-session.md](references/first-session.md).

## Epistemic Rules (Non-Negotiable)

1. **Never promote silently:** `propose` and `assert` compile to `Proposed` by default. Promotion to `Accepted` requires an explicit `ratify` decision (or `--accept` operator gate).
2. **Respect layers:**
   - `certain`: strictly `Accepted` (and `ConflictResolution`) revisions.
   - `shadow`: `Accepted` plus `Proposed` overlay; shadow-only claims remain tagged `shadow` and never mutate `certain`.
3. **Never conflate `Dead` with `Absent`:** A retracted, superseded, or defeated claim is `Dead { reason: retracted | superseded | defeated, sinceRev }`, never `Absent`.
4. **Non-promotion on inertial fluents:** A `Proposed` event never clips an `Accepted` inertial fluent interval.
5. **Zero-write linting:** `mneme check` opens `--vault` strictly read-only and never modifies disk state.

## Core CLI Workflows

### 1. Workspace Initialization & Integrity

```bash
mneme workspace init <root>
mneme workspace status <root>
mneme workspace verify <root>
mneme workspace verify <root> --quick
```

### 2. Declarative `.mneme` & AsciiDoc `[mneme]` Authoring

Standalone `.mneme` files and fenced `[mneme]` (or `[source,mneme]`) blocks inside `.adoc` documents share one deterministic grammar:

```text
scope workspace:onix-engineering
declare functional owner
declare inertial status

propose c1: svc-auth owner alice valid 2026-01-01T00:00:00Z..2026-06-01T00:00:00Z source doc:adr-01
assert c2: svc-auth owner bob valid 2026-06-01T00:00:00Z.. source doc:adr-02
ratify c1 by lead because "initial owner assignment"
defeat c2 because c1

event e1 at 2026-01-01T00:00:00Z accepted { sets svc-auth status active; }
event e2 at 2026-03-01T00:00:00Z accepted { sets svc-auth status deprecated; }

rule reachable(X, Y) :- edge(X, Y).
rule reachable(X, Z) :- reachable(X, Y), edge(Y, Z).

# Egglog e-graph rules: union, nested constructors, Skolem make, lattice merge, and extract
rule union(add(X, 0), X) :- assertion(S, expr, X, A).
rule make(mul(X, 2), M) :- assertion(S, expr, X, A).
rule score(S, merge(max, V)) :- assertion(S, metric, V, A).
extract add("x", 0) stratum proposed
```

### 3. Zero-Write Consistency Check (`mneme check`)

```bash
mneme check <path> --layer shadow --json
mneme check <path> --vault <root> --layer certain --strict --json
```

- Exit `0`: consistent (`consistent: true`, empty `diagnostics`).
- Exit `1`: syntax error, functional-predicate overlap over intersecting half-open `[start, end)` `ValidTime`, unresolved `Accepted` conflict (or `UNDEC` under `--strict`), or unstratified Datalog rule.
- JSON output fields: `consistent`, `file`, `scope`, `layer`, `statements`, `assertions`, `inertial_fluents`, `rules`, `diagnostics` (`file`, `line`, `col`, `code`, `message`, `conflicting_ids`, `minimal_antichains`), plus optional `eclasses` and `extractions` when Egglog rules or `extract` directives are present.

### 3b. Epistemic E-Graphs & Cost-Based Extraction (`memory eclasses`, `memory extract`)

```bash
mneme memory eclasses <root> --scope <scope> --rules <rules.json>
mneme memory extract <root> --scope <scope> --rules <rules.json> --target "add(x, 0)" --stratum proposed
mneme memory extract <root> --scope <scope> --rules <rules.json> --target "mul(x, 2)" --stratum accepted --weight shl=1 --weight mul=10
```

- JSON rule bundles accept optional `actions` (`union`, `union_expr`, `make`) and `lattice_merge` (`column`, `op: "max" | "min" | "set-union"`).
- `--stratum accepted` strictly excludes `Proposed` unions and e-nodes; `--stratum proposed` includes both and reports `status: "proposed"` whenever any `Proposed` edge or e-node contributed to the extracted witness.

### 4. Explanation Antichains, Beliefs & 3-Way Diffs

```bash
mneme explain <root> <assertion-hex> --json
mneme memory explain <root> <assertion-hex> --json
mneme memory beliefs <root> --scope <scope> --at <rfc3339> --layer certain
mneme memory beliefs <root> --scope <scope> --at <rfc3339> --layer shadow
mneme memory diff <root> --scope <scope> --at <rfc3339> --from <rev-a> --to <rev-b> --layer certain --slot <subject-hex>:<predicate>
```

- `mneme explain --json` (and `mneme memory explain --json`) exposes `minimalSupports` (absorbed `PosBool(X)` antichain of root supports), `argumentation` (`status`, `rounds`, `truncated`, `defeats`), and `opinion` (`b`, `d`, `u`, `a`, `conflict`, `expectedProbability`).
- `mneme memory diff` classifies each slot as `active` (`assertionId`, `value`, `layer`, `verdict`), `dead` (`assertionId`, `value`, `reason`, `sinceRev`), or `absent`.

### 5. Lab-Loop Ingestion & Frontier Queries

```bash
mneme lab ingest <vault-root> <run-dir> --lab <lab-name> --scope <scope>
mneme lab frontier <vault-root> --scope <scope>
```

- `mneme lab ingest` atomically ingests a completed `mneme.lab-run.v1` directory (`COMPLETE` marker required) with deterministic BLAKE3 idempotency.
- `mneme lab frontier` opens `<vault-root>` strictly read-only and evaluates standing Datalog frontier queries.

## MCP Surface Parity

Start the local stdio MCP server with an explicit session file:

```bash
mneme agent mcp --session <session-json>
mneme agent capabilities --session <session-json>
```

Typed MCP tools registered in `tools/list`:

- `mneme_check_dsl`: zero-write check of `.mneme` or AsciiDoc `[mneme]` source against the authorized vault (`layer`: `certain` | `shadow`, `strict`, `accept`).
- `mneme_bitemporal_diff`: read-only 3-way `Active` / `Dead` / `Absent` diff across revisions and layers (`from_revision`, `to_revision`, `at`, `layer`, `slots`).
- `mneme_workspace_query`: bounded Global-Workspace retrieval over active beliefs (`max_items`, `max_bytes`).
- `mneme_propose_consolidation`: submit provisional fast-loop discovery strictly as `Proposed` (never auto-promoted).
- `mneme_review_consolidation`: validate, explicitly promote, or reject a provisional proposal.
- `mneme_entity_find`: keyset-paginated lookup over indexed entity metadata.
- `mneme_document_list`: keyset-paginated listing of indexed workspace documents.
- `mneme_datalog_repl`: bounded read-only Datalog & Egglog evaluation session (`open`, `add_rule` with optional `actions`/`lattice_merge`, `retract_rule`, `query_relation`, `explain_missing`, `eclasses`, `extract`, `advance`, `status`, `close`).
- `mneme_command`: tagged JSON workspace/memory command dispatcher.
- `mneme_capabilities`: list supported API versions, operations, and modes.

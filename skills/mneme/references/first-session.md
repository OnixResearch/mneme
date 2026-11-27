# First Session with Mneme

This walkthrough covers initializing a workspace, authoring and linting declarative `.mneme` knowledge, inspecting minimal-support antichains, diffing `certain` vs `shadow` layers, and querying lab frontiers.

## 1. Initialize and Verify a Local Workspace

```bash
mneme workspace init ./vault
mneme workspace status ./vault
mneme workspace verify ./vault
```

All three commands exit `0` on a healthy workspace and print canonical JSON status/verification reports.

## 2. Author a Declarative `.mneme` File

Save the following as `facts.mneme`:

```text
scope workspace:onix-engineering
declare functional owner
declare inertial release_state

assert a1: core-service owner alice valid 2026-01-01T00:00:00Z..2026-06-01T00:00:00Z source adr-001
assert a2: core-service owner bob valid 2026-06-01T00:00:00Z.. source adr-002
ratify a1 by engineering-lead because "H1 ownership"
ratify a2 by engineering-lead because "H2 handoff"

event e1 at 2026-01-01T00:00:00Z accepted { sets core-service release_state beta; }
event e2 at 2026-04-01T00:00:00Z accepted { sets core-service release_state ga; }
```

Notice that half-open `[2026-01-01, 2026-06-01)` and `[2026-06-01, +∞)` meet cleanly without overlap, and `e2` clips `e1`'s inertial fluent to `[2026-01-01, 2026-04-01)`.

## 3. Run Zero-Write `mneme check`

```bash
mneme check facts.mneme --vault ./vault --layer certain --json
mneme check facts.mneme --vault ./vault --layer shadow --strict --json
```

- Clean files return exit code `0` with `"consistent": true`.
- Overlapping functional values, unresolved `Accepted` conflicts, or unstratified Datalog negation return exit code `1` with `diagnostics[].code`, `conflicting_ids`, and `minimal_antichains`.
- Because `--vault` is opened via `open_read_only`, the workspace revision and files on disk are never modified by `mneme check`.

## 4. Embed `[mneme]` Blocks in AsciiDoc Documents

You can embed the same syntax inside `.adoc` architecture notes:

```asciidoc
= Service Ownership

[mneme]
----
scope workspace:onix-engineering
declare functional owner
propose p1: api-gateway owner carol valid 2026-01-01T00:00:00Z..
----
```

Lint the `.adoc` file directly:

```bash
mneme check docs/service-ownership.adoc --layer shadow --json
```

## 5. Explain Minimal-Support Antichains & 3-Way Diffs

Inspect an assertion's absorbed `PosBool(X)` support sets (`minimalSupports`), ASPIC+ grounding verdict (`argumentation`), and Subjective Logic `opinion`:

```bash
mneme explain ./vault <assertion-hex> --json
```

Compare two revisions across `certain` (`Accepted` only) vs `shadow` (`Accepted` + `Proposed` overlay) while distinguishing `active`, `dead` (`retracted`, `superseded`, `defeated`), and `absent` slots:

```bash
mneme memory beliefs ./vault --scope workspace:onix-engineering --at 2026-03-01T00:00:00Z --layer certain
mneme memory beliefs ./vault --scope workspace:onix-engineering --at 2026-03-01T00:00:00Z --layer shadow
mneme memory diff ./vault --scope workspace:onix-engineering --at 2026-03-01T00:00:00Z --from <rev-a> --to <rev-b> --layer certain
```

## 6. Lab-Loop Ingestion & Read-Only Frontier Queries

```bash
mneme lab ingest ./vault ./runs/bench-01 --lab memory-lab --scope workspace:onix-engineering
mneme lab frontier ./vault --scope workspace:onix-engineering
```

Return to [SKILL.md](../SKILL.md) for the full command and MCP tool reference.

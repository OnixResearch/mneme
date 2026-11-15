# Design: add-richer-views

## Context

`mneme-view` definitions are parsed and run by the pure notes crate over one committed `NoteIndex`. The desktop renders those results in a Markdown note. Open-note edits already share the source editor and undo history; another-note mutations use the vault command path and reject a saved draft. A per-vault settings store already keeps named JSON sections outside the vault.

## Goals

- Edit ordinary property cells without replacing a note draft.
- Provide list, gallery and bounded calendar layouts alongside table, board and tasks.
- Validate declared kinds and evaluate formulas and relation rollups without I/O or unbounded work.
- Show why a result is incomplete whenever a view reaches a work or row bound.

## Non-goals

- A general SQL language, arbitrary code execution, network image fetches, or editing computed formula and rollup columns.
- Automatic calendar navigation or a new vault storage format.

## Decisions

### 1. Cell ownership

A property cell in the open note calls the existing source-edit path, producing one undoable draft edit. A cell for another note uses `Vault::set_property`, so its persisted draft guard remains authoritative. The index is reloaded after a successful external-note commit. Formula, rollup and reserved title/path/tag columns stay read-only.

### 2. Types and settings

The vault settings section `property-types` maps property names to `text`, `number`, `date`, `checkbox`, `list` or `link`. The Properties panel cycles each property through those declarations and inferred mode. A single core validator returns a concrete refusal reason. List writes retain front-matter list syntax; relations accept comma-separated wiki links only.

### 3. Layouts

List rows use the same bounded query rows as tables. A gallery reads its `cover:` property as an exact pinned-image target and requests it through the existing decoded-image batch; invalid or unavailable covers show their property value. A calendar requires `date:` and a fixed `month: YYYY-MM`, emits a Monday-first four-to-six-week grid and groups notes by their validated date.

### 4. Formula language

A `formula: name = expression` line adds a computed column. Expressions support finite-number arithmetic, comparisons, `if`, short-circuit booleans, string concatenation, property names or `prop("name")`, and bounded functions including `upper`, `lower`, `length`, `contains`, `min`, `max`, `abs`, `round` and `date_diff(start, end)`. Parsing and evaluation have source, token, nesting and step limits. Errors are rendered in their cells.

### 5. Relations and bounds

A `link` property contains one or more wiki links. `rollup: relation.operation = property` resolves at most 100 related notes and supports count, sum, min and max; unresolved, ambiguous, invalid or over-limit values produce a visible cell error. A view inspects at most 10,000 indexed notes, returns at most 500 rows, and caps task-source reads. The result reports scan, row, task, formula or relation incompleteness rather than implying exhaustive coverage.

### 6. Acceptance

`ui/views` creates and commits notes in a real temporary vault, then exercises all layouts, formula functions, rollups, a type refusal and a row-limit statement using the production index and query implementation. Desktop shell tests cover in-place undo, another-note draft refusal, declared type rejection and rendered layout controls.

### 7. Isolated integration boundary

The repository-wide `check-docs` scope table and archived-capability counts are owned by the integrator and are not changed on this feature branch. Consequently, `npm run check` still refuses the unregistered active change (as well as other active peer changes and an existing stale accessibility link) until integration updates those files.

# Design: Inline Datalog Query Blocks

## Architecture

1. **Shared parser and evaluator in `mneme-doc::datalog`**:
   - `parse_attribute_line` parses `[mneme-query, ...]` attributes (`bundle`, `relation`, `limit`, `work`/`max_work`, `time_ms`/`max_time_ms`, `layout=table|list`), capping limits at `MAX_QUERY_LIMIT` (200), `MAX_QUERY_WORK` (100,000), and `MAX_QUERY_TIME_MS` (2,000 ms).
   - `prepare` builds a `PreparedQuery` from either a standing bundle (`auto-relations`, `base`) or an inline Datalog rule body (`head(...) :- body.`, `not ...`, comparisons, `?- ...`).
   - `evaluate` runs `mneme_datalog::Service::build` with `publish: false` and `allow_stale: true` (when pinned to a historical revision), resolving `RecordId` cells to document titles/entity labels and `document_id` targets for clickable links.
2. **CLI / HTML preview (`mneme-doc::preview`)**:
   - `Renderer` recognizes `[mneme-query, ...]` with optional `---- ... ----` body, bounds total queries per preview (`MAX_INLINE_QUERIES_PER_PREVIEW = 16`), and renders sanitized deterministic `<section class="mneme-query">` HTML with `<a class="mneme-record-link" href="mneme://record/<hex>">` links and non-fatal `<div class="mneme-query-diagnostic">` blocks on budget exhaustion or validation failure.
3. **Desktop (`mneme-desktop`)**:
   - `preview::Block::Query` and `preview::view::ShellBlock::Query` reuse `mneme_doc::datalog::parse_attribute_line`, `prepare`, and `evaluate` read-only against the vault's current committed revision, rendering tables/lists with clickable `Message::OpenNote` buttons and non-fatal diagnostics.

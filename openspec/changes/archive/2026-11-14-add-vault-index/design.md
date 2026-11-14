# Design: add-vault-index

## Context

Before this change the desktop derived every navigation answer from storage on
demand. `Vault::links_for` read every in-scope note's source through
`Documents::source_bytes`, and each call loaded a complete document context:
the whole snapshot, the full retained history of every record, and a document
index. Search did the same. Measured on a synthetic 1,000-note vault (release
build, one revision per note):

| Operation | Before |
|---|---|
| Open the first note (headless, same load path) | 29 s |
| Switch notes in the running window | 20–30 s |
| Content search | 5–30 s, scanned 500 of 1,000, labelled incomplete |
| Sidebar | "Showing 500 of 1000 notes" |
| Engine `list_sources` / `source_bytes` / `save_source` | 80 / 64–82 / 308 ms |

## Goals

- One storage read per committed revision for everything the vault derives from
  note sources: listing, outgoing links, backlinks, link resolution and search.
- Exhaustive backlinks and search over the whole authorized scope, with explicit
  bounds that are labelled when reached.
- A list that shows every note without building a widget per note per frame.
- Keep the functional-core / imperative-shell split and hexagonal boundaries
  explicit and machine-checked.
- Keep every engine guarantee: scope isolation, erasure barriers, exact
  revisions and integrity checks.

## Non-goals

- Making a snapshot read itself cheaper than O(records); issue #17 remains the
  owner of commit and snapshot cost.
- Persisting the index across runs. It is a rebuildable projection of one
  revision held in memory.
- Fuzzy or ranked relevance search; this change keeps substring matching and its
  ordering.

## Decisions

### 1. A pure notes core crate behind a port

`crates/mneme-notes` holds the deterministic logic: `input` (the catalog value),
`linking` (wiki-link syntax, normalization, resolution, slugs, archive paths),
`vault` (the per-revision index), `search`, and `listing` (the vault list filter
and the visible rows of an equal-height list). It depends only on `mneme-core`
domain types. It never reads storage, the clock or the environment, and
`dylint.toml` / `dylint-all.toml` declare `crates/mneme-notes/src` as an Octet
core scope so the purity lints check that mechanically.

`ports::CatalogSource` is the one capability the core needs: read every
authorized note of one scope at one committed revision. The desktop's
`VaultCatalog` adapter implements it over the engine; `ports::read_index` is the
application service that reads through the port and builds the index. The shell
owns caching, dispatch and invalidation.

### 2. The catalog and its key

A catalog is labelled with a `CatalogKey` of revision, erasure generation and
scope. The adapter reads it from one engine `DocumentReads` session, which pins
one snapshot, so the labels and every note describe the same revision without a
before/after comparison. `list_sources_in(scope)` filters by scope before any
source is read, and the adapter drops forgotten identities. A source that cannot
be read or decoded becomes `NoteText::Unavailable` with a reason.

### 3. Index semantics

- Listing order is the engine's: normalized title, then path, then identity.
- Resolution matches a normalized title, full path or path stem; more than one
  match is ambiguous and never guessed.
- Backlinks of a note are the indexed notes whose parsed links resolve to it,
  excluding itself, ordered by normalized title then identity. A report is
  exhaustive unless another note's source was skipped or the index bound was
  reached; skipped notes are listed with their reason.
- Search examines every indexed note; a hit takes its strongest field (title,
  path, source). Results are ordered by field, normalized title, path and
  identity, and cut at the limit, which marks the report truncated.
- Bounds: 100,000 notes per index, 512 KiB of source per note, 20 hits per
  search, 200 characters per query.

### 4. Shell invalidation

The shell keeps one `Arc<NoteIndex>`. A commit or a revision change observed by
the revalidation poll dispatches a catalog read; links are shown only from an
index whose key equals the open note's revision, generation and scope, and wait
otherwise. An erasure-generation change drops the index together with the other
content caches, and a catalog read that started before it is superseded by
generation and never installed.

### 5. Engine session and targeted history

`Documents::current_reads` returns `DocumentReads`, which serves
`list_documents`, `list_sources`, `list_sources_in`, `document`,
`document_by_path`, `source_bytes` and `anchors` from one loaded context. A
document context now loads retained history only for source records a document
or include pins at a revision other than the snapshot's current one, through
`Workspace::record_histories_of`, which applies the same refusals as the full
history read. A pin at the current revision is served by the snapshot record,
and the snapshot load already verifies every retained source a visible record
requires, so the answers equal those a full-history view gives; a test compares
them for current, historical include, pruned and multiply saved sources.
`save_source` carries the committed digest from preparation to the publication
check instead of loading the base revision twice. `import_working_files` commits
up to 10,000 working files as one revision with one base context and one receipt
context.

### 6. Rendering

The sidebar computes the visible rows with the core filter and renders only the
rows in the scrolled viewport plus an overscan margin, between spacers that
keep the full scroll extent. Every row has a fixed height. Search results move
to their own block above the list. A note opens from one engine session; its
property selection comes from the loaded document state; the table, graph and
checkpoint panels are read when the Engine tab is shown and marked stale by a
commit made while it is hidden.

### 7. Recovery on note open

Every controller open used to run the engine's startup recovery: an orphan
sweep over the staging directory, a from-disk re-hash of every retained payload
and the resumption of pending publication intents. At 10,000 notes that cost
about 650 ms of each note switch. The vault already runs startup recovery when
the desktop opens it, so a note opened through a vault whose startup recovery
succeeded resumes pending publications only (`OpenRecovery::Publications`). A
vault that did not run or did not complete startup recovery, and a standalone
controller, still run it on open.

## Results

Measured on the same synthetic vaults after the change: release builds, the
running window driven under Xvfb with screenshots at fixed delays, so window
times are upper bounds that include capture latency.

| Operation | 1,000 notes | 10,000 notes |
|---|---|---|
| Open the first note, headless shell render | 0.57 s (was 29 s) | — |
| Window start until the first note shows | ≤ 1.1 s | ≤ 2.6 s |
| Switch notes in the window | ≤ 0.3 s (was 20–30 s) | 0.4–0.64 s |
| Content search in the window | ≤ 0.3 s, every note (was 500 of 1,000) | ≤ 0.4 s, every note |
| Backlinks of the most linked note | 999, exhaustive | 9,999, exhaustive |
| Sidebar | all 1,000, scrolls to the last | all 10,000 |
| `Vault::open_note` | — | 0.47–0.62 s (was 1.26–1.5 s) |
| `Vault::index` (catalog read and index build) | — | 0.67 s |
| Engine session load (`current_reads`) | 33 ms | 0.33–0.53 s |
| `list_sources_in` from a session | 8 ms | 90 ms |
| `save_source` | 109 ms (was 308 ms) | 1.36 s |
| Startup recovery | — | 0.65 s |
| Batch-import seeding | — | 10,000 notes in 14.6 s |

## Risks and limits

- A snapshot read is still linear in retained records (about 21 µs per record
  warm), so a catalog read, a note open and a save each grow with the vault.
  Issue #17 owns that cost.
- The index holds every indexed note's source and a lowercase copy in memory.
- Links shown after a save wait for the catalog read of the new revision, which
  runs in the background. Deriving the next index from the saved note alone is
  left until autosave makes saves frequent enough to measure the need.
- Includes between members of one batch import do not resolve, because includes
  resolve against committed documents.

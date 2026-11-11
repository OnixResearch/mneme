# Design: notes vault shell

## Context

`add-workspace-ui` produced a real native Iced shell over the shared controller:
recoverable drafts, canonical commits, scope and erasure revalidation, bounded
tables and graphs, evidence inspection, recall execution, and keyboard focus.
The shell is correct but organized for inspection, not writing. It opens exactly
one document supplied at startup and repeats its source in a plain-text reading
pane.

The storage, document, evidence, and retrieval contracts already exist. This
change is a presentation and navigation layer plus one bounded listing query.
It must not introduce a second index, a second source of truth, or a lossy
block editor.

## Goals

- A user can see the notes in the authorized scope, create a note, open any
  note, write, save, and read a rendered view.
- Wiki links resolve deterministically to committed notes; backlinks are
  derived from committed sources and clearly reported when unavailable.
- Every existing revision, scope, generation, draft, and evidence rule still
  applies to the new navigation path.
- The layout resembles a modern notes application at a glance, but every
  status that matters (draft, conflict, unavailable, non-exhaustive) stays
  textual.

## Non-goals

- WYSIWYG or block-level canonical editing. AsciiDoc remains the source.
- Renaming, deleting, moving, or dragging notes from the sidebar. Move stays a
  document command; deletion is a retention operation, not a UI file delete.
- A general AsciiDoc parser. The preview is the documented subset.
- Full-text note search replacing recall. The quick filter matches titles and
  paths; recall stays available for content.
- Automatic link creation. An unresolved link is reported, never materialized.

## Decisions

### Listing is a bounded document query

`mneme-doc` gains `Documents::list_documents`: it loads the current snapshot
through the existing `DocumentContext`, returns `DocumentSummary` values with
record identity, revision, title, logical path, and bound entity, and sorts by
normalized title then path then canonical ID. The desktop vault additionally
filters by the authorized scope, merges the UI draft store's pending markers,
and caps the displayed inventory at 500 notes with an explicit truncation flag.

The listing is not cached across revisions in this slice. Revalidation rebuilds
it, so a forgotten document disappears with its committed revision.

### Creation is a working file plus a document import

`Vault::create_note(title)` validates the title (1..=200 visible scalars, no
control characters), derives a slug path (`<slug>.adoc` at the working root),
refuses an existing working file or committed path, writes the initial source
`= Title` plus a blank paragraph line, and calls the existing
`Documents::import_working_file` with a deterministic idempotency key. The
returned canonical document ID becomes the opened note.

Failure leaves no committed record: a bad title or collision returns before the
import; an import failure reports the document error. The UI never constructs
records or commits directly.

### Wiki links are derived presentation state

A link is `[[target]]`, `[[target|alias]]`, or `[[target#heading]]`. The parser
ignores fenced listing blocks and inline monospace spans. Targets are normalized
by trimming, collapsing internal whitespace, and lowercasing. Resolution order
is: exact normalized title, normalized path without extension, then normalized
path with extension. A target resolving to more than one note is ambiguous and
reported as ambiguous; it is never guessed. Unresolved and ambiguous results
carry the reason text.

Backlinks scan every other in-scope note's current source, bounded to 500 notes
and 512 KiB per note. A note exceeding the byte bound is counted as skipped, and
the view states that the backlink list may be incomplete. Scanning reads
canonical sources only; drafts are not link targets until saved.

The link result carries the workspace revision and eligibility generation used
for the scan. Saving, external change, or revalidation discards it.

### Preview is a documented AsciiDoc subset

`mneme-desktop::preview` parses into blocks and inline spans and the view renders
them with Iced widgets:

- heading levels from `=`/`==`/`===`…;
- paragraphs with line joins and `+` hard breaks;
- `*`/`**` bullets and `.`/`..` ordered items with depth;
- `----`/`....` listing blocks with an optional `[source,lang]` attribute;
- `____` and `[quote]` quote blocks;
- `NOTE:`/`TIP:`/`IMPORTANT:`/`WARNING:`/`CAUTION:` admonitions;
- `'''` rules;
- inline `*strong*`, `_emphasis_`, `` `mono` ``, `link:url[label]`, bare URLs,
  and `[[wiki]]` links.

Attribute lines, comment blocks, and unsupported macros are skipped without
inventing content. An unsupported construct never becomes raw HTML. Wiki links
in the preview open the resolved note; unresolved links display their reason.

Preview parsing is bounded to 512 KiB of source; larger sources show the editor
and an explicit "preview disabled" label. Parsing runs on the UI thread only for
the active note.

### Three-pane shell

The application window is a fixed row: notes sidebar (240 px), main editor with
preview (fill), context panel (320 px). Each pane scrolls independently. The
sidebar contains the scope label, quick filter, note list with draft markers,
new-note field, and vault status. The main pane contains the path, title, action
row, editor, preview, and diagnostics. The context panel has Links, Properties,
and Memory tabs; the Memory tab contains the existing table, graph, inspector,
checkpoint, and recall sections unchanged.

The startup contract changes from "workspace + document" to "workspace
[+ document]": without `--document`, the first note in the vault opens. The
`--document` value must still resolve in the authorized scope.

### Interaction and failure states

- Ctrl+P focuses the quick filter, Ctrl+N the new-note field, Ctrl+E toggles the
  preview pane, Ctrl+S saves, Ctrl+1..6 and Alt shortcuts keep their meaning.
- Clicking a note or a preview link replaces only the document projection; the
  vault inventory and scope stay loaded.
- A document that becomes unavailable under erasure/authorization policy clears
  the editor, preview, links, and properties and shows the reason.
- Save conflicts keep the draft, keep the rendered preview of the draft, and
  show the conflict text; the committed revision is not overwritten.
- Backlink scan bounds, ambiguous links, unresolved links, and preview limits
  are visible labels, not silent omissions.

## Risks

- Reading every note's source to compute backlinks is linear in vault size. The
  declared bounds make the cost bounded and honest; it is not a persistent
  index.
- Deterministic link normalization can merge titles that differ only by case.
  That is stated as normalization, and ambiguity is reported rather than
  resolved arbitrarily.
- The preview subset is not semantic AsciiDoc. The documented matrix and the
  "preview is not evidence" boundary remain in force.
- The layout is denser than a single column. Independent scroll panes and a
  bounded sidebar mitigate it, and every pane keeps textual labels.

## Migration

No schema, record, or storage change. Existing workspaces open unchanged.
`DocumentSummary` is a read-only query type. The change is archived with the
`notes-vault` baseline once the UI acceptance suite passes.

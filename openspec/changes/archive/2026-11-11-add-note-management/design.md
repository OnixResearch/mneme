# Design: note management and content search

## Context

`add-notes-vault` added a scoped vault inventory, note creation, rendered
preview, and derived wiki links. Document identity is stable and moving a
document is already a canonical operation (`Documents::move_document`) that
commits a new document revision with a new path and preserves the source pin.
The missing operations are rename, reversible set-aside, and content search.

## Decisions

### Rename is one document move with an optional title

`MoveRequest` gains `title: Option<String>`. When present, the move commit
inserts the new title into the same document payload revision as the new path.
Identity, predecessor lineage, source pin, includes, binding, anchors, and
source bytes are unchanged. An empty or whitespace-only title is refused before
the commit; a destination path already used by another document is refused by
the existing conflict check. The desktop uses the workspace's current revision
and a deterministic idempotency key derived from document, title, and path, so
a lost-response retry returns the original revision.

Rename and archive refuse while the open note has a recoverable draft. The
draft stores its own path and title; allowing a move would leave the draft
pointing at the old location and a later save could move the note back or
overwrite the new title. The UI states the refusal instead of silently
discarding the draft.

### Archive is a recoverable path move

Archiving moves a note to `archive/<basename>`; restoring moves it back to the
path without the `archive/` prefix. Both are ordinary document moves: the note
keeps its identity and source, remains linkable and inspectable, and can be
restored. A destination collision is reported; nothing is overwritten. The
sidebar hides `archive/` notes by default and shows an explicit archived count
and toggle. There is no "delete" control: erasure remains the retention forget
operation, and this change does not claim a trash or undo guarantee beyond the
path move.

### Content search is bounded and explicit

`Vault::search_notes(query, limit)` loads one current snapshot's retained
sources, filters to the authorized scope, and matches case-insensitively:

- title or path substring;
- committed source substring.

Results are capped at 20 and the scan at 500 notes and 512 KiB per note.
Unavailable sources and oversized notes are reported as skipped; the result is
labelled non-exhaustive because the scan and result set are bounded. Each hit
names the note, path, match kind, match count, and a bounded snippet around the
first source match. Search does not run on every keystroke: the filter input
matches titles/paths locally, and pressing Enter submits a content search. This
keeps workspace loading and source reads off the typing path.

Search is substring matching over committed bytes, not a ranked index or
semantic recall. A missing result is "no matches under the bounds", never
factual absence.

### Shell integration

The Properties tab gains a note-settings block: title field, path field,
Rename, Archive/Archive toggle, and Restore. The sidebar gains an archived
toggle and shows submitted search hits with their snippets. The open note's
canonical identity is preserved across rename and archive; the shell reloads
the vault and derived links after either commit. While a draft exists the
settings controls show the refusal reason.

## Risks

- Reading up to 500 sources per submitted search is linear in vault size. The
  declared bounds and submit-only trigger keep it predictable and honest; it is
  not a persistent index.
- Archive is a path convention, not a record kind. A note created directly at
  `archive/...` is treated as archived; this is stated rather than inferred.
- Rename does not rewrite inbound wiki links. Backlinks resolve by title or
  path, so a renamed target makes old links unresolved until edited. The links
  panel reports them; automatic link rewriting is not claimed.
- No delete. Forgetting a note is retention erasure and needs a record-level
  selector plus explicit confirmation; that is deferred rather than
  approximated with an unsafe UI action.

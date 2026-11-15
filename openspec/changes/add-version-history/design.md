# Design: add-version-history

## Context

The workspace ledger records each commit's actor and `committed_at_ns`, but
those values were not publicly readable. Record-history envelopes held source
and workspace revision identity but could not supply the actor. The app must
not infer authorship or time from its own clock or the record.

## Goals

- Show an open note's committed history with truthful actor/time metadata.
- Compare and restore retained source without rewriting prior commits.
- Bound each engine read, cached page set, source read and line comparison.
- Keep content behind the existing restore/erasure gate.

## Non-goals

- Editing or deleting historical entries, branching a note, or merging edits.
- Showing versions whose source has been forgotten.
- Changing the kernel or the workspace commit protocol.

## Decisions

### 1. Engine-owned commit metadata

Engine commit `b690eda9bdececd17b32741a6496320f78be8deb` adds
`Workspace::revision_commits_for` for a bounded named set of committed
workspace revisions and `Workspace::record_revision_commits` for a bounded,
paged mapping from retained record revisions to their committing workspace
revision. `RevisionCommit` supplies sequence, actor and `committed_at_ns` from
the ledger; `RecordRevisionCommit` pairs that value with the retained record
envelope. Both reads take the workspace restore gate, and record-history
lookup omits content behind erasure. The API is read-only; no kernel change is
needed.

### 2. Bounded history and attribution

Each `ui/history` request reads at most ten record revisions. The desktop may
cache at most five pages per open note. The list is ordered by descending
commit sequence; actor and nanosecond timestamp come only from the engine
commit metadata. The size delta is calculated from adjacent retained source
lengths, not presented as an inferred semantic change.

### 3. Comparison and restoration

`mneme_notes` provides a deterministic line comparison with explicit input
bounds. Selecting a version reads its retained source through the vault and
compares it to the editor's current text. Restore is refused if the controller
has a draft or the editor differs from the committed source. Otherwise the
source is read again, inserted into the editor, and saved through the ordinary
draft/command path, creating a new commit while leaving all newer history
entries intact. A stale, forgotten or unavailable source fails closed.

### 4. Background reads

The desktop uses its cancellable background read worker for history pages,
comparisons and the restore source read. Requests are bound to the open
record, workspace revision and editor edit sequence, so a response for a
previous note or text is ignored.

### 5. Acceptance

The `ui/history` suite uses a real workspace and engine commits to prove
newest-first listing with actor/time/size, comparison, restore as a new
revision, page bounds and omission after forgetting. Desktop tests cover dirty
restore refusal and comparison invalidation on edits.

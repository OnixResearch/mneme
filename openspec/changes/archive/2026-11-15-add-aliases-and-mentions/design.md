# Design: add-aliases-and-mentions

## Context

`NoteIndex` already owns each note's parsed properties, committed source,
revision and resolved links. A separate alias index would risk different
collision rules from the resolver used for backlinks. Scanning every note while
refreshing the Links tab would put bounded but source-dependent work on the UI
thread. A mention rewrite must not overwrite an independent recoverable draft
or use offsets from a source that has since changed.

## Goals

- Resolve aliases using the same ambiguity rules as titles and paths.
- Report unlinked occurrences from committed, in-scope notes with a clear cap.
- Commit one exact mention replacement only against the revision and source
  bytes that produced it.

## Non-goals

- Fuzzy, semantic or cross-vault mention discovery.
- Replacing titles or alias text when a note is renamed.
- Applying a link through a source draft.

## Decisions

### 1. One resolver owns aliases

Build `Resolver` from each note's title, path and parsed `aliases` values.
Normalized aliases share the existing name map: a collision with another
alias or title is ambiguous, never guessed. Ranking and completion use the
same indexed aliases and keep the owning note's title and path in each result.

### 2. Scan committed sources with explicit coverage

`NoteIndex` scans only other indexed notes. It derives terms from the title and
aliases, applies format-aware link and code exclusions, returns at most the
mention limit, and reports skipped sources, truncation and exhaustiveness.
The desktop dispatches this scan away from the UI thread and accepts its result
only for the same selected note and index revision.

### 3. Bind a Link action to the listed bytes

Each occurrence carries its note, revision, byte range, matched text and source
digest. `Vault::link_mention` verifies the current index and source, opens the
mentioned note, refuses a recoverable draft, and rechecks the opened source
before saving one replacement. It emits `[[Title]]` for an exact title match
and `[[Title|original text]]` otherwise. A successful command reloads the
listing; a refusal leaves both source and draft intact.

### 4. Retain alias links on rename

Rename rewriting continues to retarget only links whose parsed target resolves
to the renamed note's non-alias names. A retained alias remains byte-for-byte
unchanged and resolves through the renamed note's alias entry.

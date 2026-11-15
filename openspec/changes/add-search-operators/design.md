# Design: add-search-operators

## Context

The per-revision vault index already reads committed sources within one scope,
but search accepted only substring terms, returned a capped list of notes, and
showed one snippet. The desktop now uses `mneme-notes` to parse bounded queries
and return matching lines. Folder vaults publish working files as part of a
commit. Search replacement must not overwrite a pending draft or present a
partial result as complete.

## Goals

- Make vault search expressive while keeping its syntax and runtime bounded.
- Let readers page through all matching notes and matching source lines, with
  clear reasons when a source or index bound prevents completeness.
- Review every literal replacement before committing all affected notes as one
  revision, including folder-vault file updates.

## Non-goals

- Regular-expression replacement, backreferences, or full PCRE compatibility.
- Replacing text in a note with an unsaved draft.
- Adding a second index, new storage schema, or engine dependency.
- Undo controls in this change; version history is tracked by issue #31.

## Decisions

### 1. Query composition and fields

Plain terms and quoted phrases are ANDed in a clause; uppercase `OR` separates
clauses, and `-term` excludes a term. `tag:` filters the note's indexed tags,
`path:` matches its relative path, and `file:` matches its basename. `line:`
collects following terms into one predicate that requires every term on the same
source line. `task:open` means an unchecked Markdown checklist item (`[ ]`);
`task:done` means a checked item (`[x]`). Other task values are refused.

### 2. Bounded regular-expression subset

No regex dependency is added. The ASCII-case-insensitive matcher accepts
literals, `.`, character classes (including ranges and negation), `\\d`, `\\w`,
`\\s`, `*`, `+`, `?`, and `^`/`$` only at expression edges. The `\\d`, `\\w`, and
`\\s` escapes are atoms outside character classes; classes use literal range
endpoints and refuse alphanumeric escapes. Other unsupported alphanumeric
escapes are refused, while escaped punctuation is literal. Patterns are limited
to 64 characters and one search report spends at most 8,000,000 matcher checks.
Unsupported operators, malformed patterns, or an exhausted work bound are
reported; search never panics or silently claims a missing match.

### 3. Paged results and completeness

The index's bounded result set is rendered in note pages. Each note begins with
a bounded page of matching source lines and can request the next page; choosing
a line opens that note at the corresponding source location. Search retains its
exhaustive flag and skipped-source reasons, and the sidebar renders them when
an index, source, result, or regex-work bound prevents a complete answer.

### 4. Review and commit

Replacement is literal and single-line. A review is bound to the index revision
and contains each changed note's full before/after source plus line-level
before/after display. Preview refuses incomplete search and any affected note
with a pending or undiscoverable draft, naming that note. Commit rechecks the
revision and draft inventory, prepares the complete document batch, then uses
the engine's multi-document import as one revision. Folder-vault working files
are published from those same reviewed sources. Because all notes change in one
revision, the replacement will be revertible as one operation once version
history (#31) lands.

# Design: add-comment-records

## Context

Mneme keeps one ledger per workspace and commits with an actor and a scope.
Notes travel between devices as files through a folder sync, with conflict
copies settled in the Inbox; agents' proposals are records reviewed in the
same Inbox; the signed record exchange carries records between devices whose
keys the receiving host trusts. Every claim keeps its evidence and provenance.

## Goals

- Let several people and agents discuss a note without giving up local-first
  files and evidence.
- Make sharing follow scopes, which already gate every read.

## Non-goals

- Live co-editing, presence, or a hosted service.
- Accounts or roles beyond actors, signing keys and scopes.
- Notifications outside the application.
- Comments in the margin of the rendered text; the tab lists them instead.

## Decisions

### 1. Mneme stays single-writer

Live co-editing needs a merge model for text (operational transforms or a
CRDT) and a transport between running applications. Both would compete with the
two things Mneme guarantees: a note is a plain file other tools may edit, and
every committed revision has one actor and evidence. Folder sync already
carries notes, with conflicts settled visibly; that stays the way notes are
shared. Concurrent edits to one note remain conflicts to settle, not merges.

### 2. Comments are records, not note text

A comment is an engine record of kind `comment` (schema version 4) naming its
actor, its note's document, the note's source with the exact revision it was
written about (a pinned reference), an optional block id or text range, its
text (1 to 16,384 bytes after trimming), an optional `reply-to`, the names it
mentions, and a status: `proposed`, `open`, `resolved` or `dismissed`. Writing
one never edits the note. A reply is a later comment naming the one it answers;
resolving writes a later record with status `resolved` naming the comment it
`resolves`, and a comment already resolved is not resolved again. Because the
comment pins a revision, an edit to the note marks it as about an earlier
version. Forgetting a note removes its comments with it, through the existing
deletion barriers.

### 3. Pure rules in the notes core

`mneme_notes::linking::comments` decides from plain entries: the threads of a
note (open comments oldest first, replies under the comment they answer by
following `reply-to` at most once per comment so a cycle ends, a resolution
folded into the comment it resolves, and the older-text mark); the comments
waiting for the reader; mentions (`@name` of letters, digits, `-`, `_`, `.` or
`:` at a word start, at most 32); the text check; and the status a decision
gives. The vault reads records and commits; the shell shows.

### 4. Review like proposals

The reader's own comments are committed `open`. A comment from elsewhere is
`proposed`: the exchange turns every imported comment into a proposal, and the
agent API admits a comment only when it is proposed and its actor is the
calling agent, so an agent can neither show a comment directly nor resolve one.
Proposed comments wait in the Inbox with their author, note and text, marked
when they mention the reader. Accepting writes a later revision of the same
record: `open`, or `resolved` for a comment that resolves another, so an
accepted resolution resolves its comment. Dismissing writes `dismissed`, which
is kept, never shown and never a resolution.

### 5. Scopes are the unit of sharing

`mneme exchange export` takes the scopes to share; records, forget barriers
and note references in other scopes stay on the device, so an unshared note's
path never leaves it. `mneme exchange trust` records each peer's key with the
scopes accepted from it in a version-two trust file; a version-one file names
no scopes and is refused with the instruction to trust each peer again. A
bundle that carries a record or barrier in a scope its issuer is not trusted
for is refused before import, naming the scope, and an unknown signer is
refused as before. There is no per-note permission: a note is shared by
putting it in a shared scope. A bundle may carry no records, so an empty
shared scope or one holding only forget barriers still exchanges.

### 6. The Comments tab

A **Comments** tab joins the note's context tabs. It lists the threads with
author, time, mentions, replies indented under their comment, a resolved mark
and the earlier-version mark, with a field to write a comment and, per thread,
reply and **Resolve**. The Inbox lists waiting comments with **Accept** and
**Dismiss**.

# Design: add-comment-records

## Context

Mneme keeps one ledger per workspace and commits with an actor and a scope.
Notes travel between devices as files through a folder sync, with conflict
copies settled in the Inbox; agents' proposals are records reviewed in the
same Inbox; authenticated import already admits records from elsewhere by
scope. Every claim keeps its evidence and provenance.

## Goals

- Let several people and agents discuss a note without giving up local-first
  files and evidence.
- Make sharing and permission follow scopes, which already gate every read.

## Non-goals

- Live co-editing, presence, or a hosted service.
- Accounts or roles beyond actors and scopes.
- Notifications outside the application.

## Decisions

### 1. Mneme stays single-writer

Live co-editing needs a merge model for text (operational transforms or a
CRDT) and a transport between running applications. Both would compete with the
two things Mneme guarantees: a note is a plain file other tools may edit, and
every committed revision has one actor and evidence. Folder sync already
carries notes, with conflicts settled visibly; that stays the way notes are
shared. Concurrent edits to one note remain conflicts to settle, not merges.

### 2. Comments are records, not note text

A comment is a record with actor, scope, the note's document id and revision,
the text range or block id it is about, the text, an optional reply-to, and the
actors it mentions. It never edits the note. Because it names a revision, a
later edit shows the comment as about an older text, with the comparison
available. A resolved comment is a later record, not a deletion; forgetting
follows the existing deletion barriers.

### 3. Review like proposals

Comments that arrive from another device or an agent are listed in the Inbox
with their provenance and are shown beside the note only once accepted;
comments the reader writes are committed directly. Mentions of the local actor
mark the comment in the Inbox.

### 4. Scopes are the unit of sharing

The record exchange (#39) writes bundles per scope. A device chooses which of
its scopes it exports and which scopes from which devices it imports; import
goes through authenticated import, so an unaccepted scope or an unknown signer
is refused with its reason. There is no per-note permission: a note is shared
by putting it in a shared scope.

### 5. Order of work

This depends on the record exchange of #39 for travel between devices. The
comment record and its local review can be built first; sharing follows the
exchange.

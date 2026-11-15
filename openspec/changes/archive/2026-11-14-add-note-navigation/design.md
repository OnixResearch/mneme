# Design: add-note-navigation

## Context

The vault index held every committed note's title, path and links, and the
desktop opened notes from a windowed list. A rename moved one document in one
revision; its inbound links kept the old name. Forgetting a source was an
engine operation with no desktop command.

## Goals

- Every navigation decision in the pure `mneme_notes` core; the desktop only
  keeps the values and draws them.
- A rename never leaves a moment where the vault's links point at a name no
  note has.
- Deletion that cannot be undone asks first and leaves nothing behind.

## Non-goals

- A note's links to itself are not rewritten by its own rename; the engine
  refuses to change the moved document's source in the same move.
- Links in AsciiDoc `xref:` macros, Markdown links to a file path and
  embeds of images are not rewritten or embedded.
- Persisting tabs, history or collapsed folders across restarts.

## Decisions

### 1. Rename rewrites links in the move's revision

`Vault::rename_note`, `archive_note` and `restore_note` compute, from the
committed index, a new source for every other note whose wiki links resolve to
the moved note, with each such link's target replaced by the new title and its
`#heading` and `|alias` kept (`mneme_notes::linking::rewrite::retarget`). A
link already naming the new title is left alone, so archiving, which keeps the
title, rewrites only links that named the old path. The engine's
`Documents::move_with_updates` checks each update against the source it
replaces and commits the move and the updates in one revision, so a concurrent
edit of a linking note refuses the whole rename instead of losing either side.

### 2. Deletion is forgetting

`Vault::delete_note` executes a retention `Forget` of the note's source with
content replay blocked. The shell first discards the note's draft, so an
unsaved copy cannot outlive it, then opens the neighbouring tab or the first
listed note and reloads the list after that load starts, because a note load
supersedes the reads in flight.

### 3. History and tabs are values

`Trail` is a bounded back stack, a current note and a forward stack; `Tabs`
is an ordered set of at most eight notes with an active one. Both take and
return values, so the core keeps no mutable state. A step back or forward
loads the note without recording a visit; any other open records one.

### 4. Ranking and the pickers

`ranking::score` ranks an exact match, then a prefix, a word-start substring,
any substring, and finally an in-order subsequence with fewer skipped
characters first. Note titles outrank paths, and archived notes rank after
every other match. The palette ranks command labels the same way. The pickers
draw over the shell; while one is open, the arrow keys are claimed for it
before the editor sees them.

### 5. Folders and tags

`tree::rows` sorts notes into display order — at each level folders by name,
then notes by title — and emits folder rows with their note counts, without
recursion. The desktop caches the rows until the index, filter, archive
toggle, tag or collapsed folders change. Tags are read when the index is built
and stored per note; `NoteIndex::tags` counts them, most used first.

### 6. Headings, heading links and embeds

`outline::headings` uses the highlighter's line state, so headings inside code,
listing blocks and front matter are not headings. The Markdown preview keeps
`#heading` in a wiki link's target; opening it resolves the note before `#`
and moves the caret to the first heading whose normalized text matches. An
embed line becomes `Block::Embed`; `preview::transclusion` resolves it through
the committed index and parses the note, or the blocks from the named heading
to the next heading of its level or higher, at most sixteen embeds per note and
two hundred blocks each. Embeds inside an embedded note stay links.

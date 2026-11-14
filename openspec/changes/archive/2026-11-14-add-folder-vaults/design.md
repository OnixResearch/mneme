# Design: add-folder-vaults

## Context

A Mneme workspace held its working files in `working/` under the workspace
root, and the engine's publication, recovery and retention paths joined that
name directly. Notes were imported from working files by explicit command;
nothing noticed a file another editor added or changed.

## Goals

- Open an existing folder of notes without moving or copying a file, and keep
  every Mneme write a plain file in that folder.
- Pick up additions and edits made by other editors, Obsidian or git without a
  user action, and never mistake Mneme's own pending writes for them.
- Keep every comparison decision in the pure core and every file access in the
  shell.

## Non-goals

- Watching the file system for change events; a periodic walk is simpler,
  portable and bounded.
- Importing deletions as removals: removing a note stays an explicit act.
- Obsidian embeds, attachments and settings; `![[note]]` is read as a link.

## Decisions

### 1. The working tree is a recorded layout

`mneme_store::payload::WorkingTree` is `Internal` (`working/`) or `Parent`
(the directory containing the workspace root). `Workspace::create_for_folder`
creates the workspace in `DIR/.mneme` and writes the `working-tree` file with
`..` before the ledger exists, so no opened workspace lacks its layout; an
interrupted creation is cleared as before. Every working-path operation reads
the layout and resolves paths against its directory with the existing symlink
and boundary checks. In a parent tree a path through a hidden directory or to a
hidden file is refused, which keeps the workspace, `.git` and `.obsidian` out
of reach, and the temporary-file and purge walks skip hidden directories. A
file in the workspace root was chosen over a ledger setting because the
payload layer resolves paths without a database connection.

### 2. A sync is a walk, a pure plan and imports

The desktop walk lists `.md`, `.markdown` and `.adoc` files outside hidden
directories with the digest of their bytes, reusing the previous digest when
the size and modification time are unchanged, so an unchanged folder is
walked without reading a file. `mneme_notes::vault::scan::plan` compares the
walk with the index, which now records each committed source's digest: a file
at no committed path is added, a file whose digest differs is changed, a
committed note without a file is missing, and a note whose source could not be
read is not compared. The plan refuses a partial index, where an unindexed
note's file would look new, and more than 100,000 files.

Added and changed files are imported without a title, so the front matter,
first heading or file name names them, in batch commits of at most 500 files.
When a batch is refused, each file is imported alone and the files that still
fail are reported; their digest is remembered so an unchanged refused file is
not retried on every walk.

### 3. Mneme's own writes

Before walking, the sync resumes pending publications, and it skips paths
whose newest publication is pending or failed, because their files may hold
bytes older than the committed source. A completed save leaves a file whose
digest equals the committed source, so the next walk finds nothing to import.
Commands are serialized, so a sync never runs between a save's commit and its
publication.

### 4. When a sync runs

At open, before the index is read, and on every third revalidation tick
(about six seconds) while no other command runs. A sync that imported notes
reloads the list; the open note follows through the existing revalidation, and
a draft based on the older revision is held as stale.

### 5. Links by file name

Obsidian links name a note by its file name. The resolver keeps file names as
a separate fallback consulted only when no title, path or path stem matches, so
it never makes an existing title match ambiguous.

## Risks

- A walk of a very large folder reads directory entries every six seconds; the
  walk stops at 100,000 directories or note files with a stated reason.
- A file edited twice within the file system's timestamp resolution with the
  same size keeps its earlier digest until it changes again.

# Design: add-vault-sync

## Context

A folder vault keeps notes as files and its workspace in `.mneme`; a sync
every six seconds imports added and changed files and reports missing ones.
Sync tools resolve concurrent edits by keeping a renamed copy, which the scan
saw as a new note.

## Goals

- Sharing a vault through an existing sync tool is safe: the workspace stays
  per device and a conflict never silently becomes a duplicate note.
- Settling a conflict is one explicit choice, and unsaved work is never
  overwritten by it.

## Non-goals

- Exchanging memory records, history or attached images between devices.
- Merging two versions line by line.
- Recognising copy names that cannot be told apart from note names.

## Decisions

### 1. Recognising copies

`vault::sync::copy_of` reads only the file name: a Syncthing
`.sync-conflict-YYYYMMDD-HHMMSS-DEVICE` suffix, or a trailing parenthesised
remark containing `conflicted copy` (Dropbox and Nextcloud). The original keeps
the copy's folder and extension. The scan plan treats a new file as a conflict
only when that original is a file in the folder or a committed note; a copy of
nothing is an ordinary new note.

### 2. Comparing

After importing, a sync compares the first 20 copies with their note's
committed source from a fresh index: `compare` keeps common leading and
trailing lines and matches the middles by longest common subsequence when the
table stays within a million cells, otherwise it shows the whole middle as
removed and added. A copy over 512 KiB or not UTF-8 is listed without
differences.

### 3. Settling

`Vault::settle_conflict` checks again that the copy's name belongs to the note
and that the path stays inside the folder. Keeping this version deletes the
copy; using the other opens the note, refuses a draft, commits the copy's text
and deletes the copy; keeping both renames the copy to the first free
`name (other version N).ext`. The shell drops the settled conflict at once and
syncs at the next revalidation.

### 4. Unfinished merges

The index flags a parsed note whose lines hold `<<<<<<<`, then `=======`,
then `>>>>>>>`, outside fenced code. The shell keeps the flagged notes when it
installs an index and clears them, with the conflicts, when content caches are
invalidated.

### 5. The workspace and ignore files

Writing inside `.mneme` is avoided: the engine audits that directory. The
palette command appends `/.mneme` to the folder's `.gitignore` and
`.stignore` unless a line already names the directory.

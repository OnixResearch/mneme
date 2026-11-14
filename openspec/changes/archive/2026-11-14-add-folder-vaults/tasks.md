# Tasks: add-folder-vaults

## 1. Engine

- [x] 1.1 Record the working tree layout, resolve every working path against it, refuse hidden paths in a parent tree, skip hidden directories in working-tree walks, and add `Workspace::create_for_folder`; verify in place reads and writes, hidden-path refusals, temporary cleanup and reopening; pass the engine gates and pin the app to the new revision.

## 2. App core

- [x] 2.1 Record each committed source's digest in the index and add the pure scan plan with its refusals; verify added, changed, missing and unreadable notes.
- [x] 2.2 Resolve a link by file name when no title or path matches; verify that a title still wins and shared file names stay ambiguous.

## 3. Desktop

- [x] 3.1 Walk a folder for note files, reusing unchanged digests; open folder vaults with `--folder`, sync at open and on revalidation while idle, import in batches with per-file fallback, skip unpublished paths and remember refused files; verify imports, external edits, missing files, own saves and created notes over a real folder.
- [x] 3.2 Verify the running window under Xvfb on an Obsidian-style folder: titles, file-name links, an external edit and a new file picked up without a restart, and a note created from the window written into the folder.

## 4. Acceptance and records

- [x] 4.1 Register the `ui/folder-vault` suite and the `folder-vaults` capability; verify strict acceptance passes.
- [x] 4.2 Update the documents and archive the change with its baseline.

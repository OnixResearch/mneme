# Tasks: add-block-references

All tasks describe future implementation and verification. This proposal is
registered as optional in `docs/experiments.json`; no task is complete until
its behavior runs and is verified.

## 1. Identity and index

- [ ] 1.1 Parse Markdown `^id` markers, Logseq `id::` lines and AsciiDoc `[#id]` and `[[id]]` anchors into block ids with source ranges; verify with unit tests over both formats, duplicates and malformed ids.
- [ ] 1.2 Index block ids per revision and resolve `[[Note#^id]]`, `![[Note#^id]]` and `((uuid))`; verify missing, ambiguous and moved blocks over a real vault.

## 2. Editing

- [ ] 2.1 Add **Copy block link**, assigning an id as one undoable edit only when the block has none; verify through the shell's update loop.
- [ ] 2.2 Add indent, outdent, move, collapse and zoom for Markdown list items in the rendered view, each one undo step; verify through the shell's update loop and under Xvfb.
- [ ] 2.3 Rewrite `Note#^id` links on rename and list broken block links; verify over a real vault.

## 3. Acceptance and records

- [ ] 3.1 Register an acceptance suite covering identity, resolution, embeds and outliner edits; verify strict acceptance passes.
- [ ] 3.2 Move the change from the optional inventory to the plan, update the documents and archive it with its baseline.

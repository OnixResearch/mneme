# Tasks: add-block-references

## 1. Identity and index

- [x] 1.1 Parse Markdown `^id` markers, Logseq `id::` lines and AsciiDoc `[#id]` and `[[id]]` anchors into block ids with source ranges; verify with unit tests over both formats, duplicates and malformed ids. Evidence: `mneme_notes::linking::blocks` tests for both formats, duplicates kept first, malformed and fenced markers ignored, AsciiDoc anchors that are not links; `ui/blocks` cases `markdown-blocks-are-named-in-their-text` and `asciidoc-blocks-are-named-by-anchors`.
- [x] 1.2 Index block ids per revision and resolve `[[Note#^id]]`, `![[Note#^id]]` and `((uuid))`; verify missing, ambiguous and moved blocks over a real vault. Evidence: the note index keeps each note's ids and references (`NoteIndex::markers`, `find_block`, `LinkReport::blocks`); `block_references_resolve_per_revision_and_report_what_is_missing`; `ui/blocks` cases `block-links-resolve-through-the-index` (missing, unknown note, same note, unique and ambiguous uuid, a block moved by a later save) and `an-embedded-list-item-shows-its-children`; under Xvfb a block link opened Garden at the block, a `((uuid))` showed its block's text and an embed showed an item with its children.

## 2. Editing

- [x] 2.1 Add **Copy block link**, assigning an id as one undoable edit only when the block has none; verify through the shell's update loop. Evidence: `copying_a_block_link_names_the_block_once_as_one_undo_step` (one marker, the same id on a second copy, one undo restores the text, an existing `^id` reused); `ui/blocks` case `copying-a-block-link-names-the-block-once`; under Xvfb Ctrl+Shift+C on an item added `^b18d21` and the X clipboard held `[[Garden#^b18d21]]`.
- [x] 2.2 Add indent, outdent, move, collapse and zoom for Markdown list items in the rendered view, each one undo step; verify through the shell's update loop and under Xvfb. Evidence: `mneme_notes::editing::outline::lists` tests; shell tests `tab_indents_and_moves_carry_children_as_one_undo_step_each`, `collapsed_items_are_kept_per_vault_and_never_written_to_the_note` and `zoom_follows_the_caret_item_and_steps_out_through_its_parents`; `ui/blocks` case `outliner-edits-move-items-with-their-children`; under Xvfb Tab indented a clicked item, Alt+Shift+Up moved it, Ctrl+. zoomed in under a breadcrumb, a toggle collapsed an item and Logseq's `collapsed:: true` started one collapsed.
- [x] 2.3 Rewrite `Note#^id` links on rename and list broken block links; verify over a real vault. Evidence: `block_links_and_embeds_keep_their_block_id`; `ui/blocks` case `renaming-a-note-keeps-its-block-links`; the Links tab lists broken block links with their reason, seen under Xvfb.

## 3. Acceptance and records

- [x] 3.1 Register an acceptance suite covering identity, resolution, embeds and outliner edits; verify strict acceptance passes. Evidence: `ui/blocks` with seven cases; strict acceptance passed 433 cases with every required capability satisfied.
- [x] 3.2 Move the change from the optional inventory to the plan, update the documents and archive it with its baseline. Evidence: removed from `docs/experiments.json`, added to `docs/plan.json` in phase 14, archived on 2026-11-15 with the baseline `openspec/specs/block-references/spec.md`; `npm run check` passes.

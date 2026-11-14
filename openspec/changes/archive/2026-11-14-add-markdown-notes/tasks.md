# Tasks: add-markdown-notes

## 1. Engine

- [x] 1.1 Add `mneme_doc::markdown` with the path rule, front matter title and binding, first-heading titles, paragraph extraction, the binding patch and the restricted preview; verify headers, refusals, extraction spans, patches, escaping, unsafe targets and linear inline work with unit tests.
- [x] 1.2 Route header parsing, includes, anchors, extraction, binding, media type and preview by format, bump the processor version, and verify a Markdown import, binding, preview and extraction end to end; pass the engine's format, Clippy, test, doctest, strict Octet and full-catalog ratchet gates and pin the app to the new revision.

## 2. App core

- [x] 2.1 Add `mneme_notes::Format` with the path rule, extension, initial source and label; verify the rule against the engine's.
- [x] 2.2 Parse wiki links in each note's format and give the index a preferred format; verify fences, commas, rules and the majority rule.
- [x] 2.3 Highlight Markdown through a format-carrying line state; verify front matter, headings, lists, tasks, quotes, fences, rules, comments, links, images, tags and emphasis.

## 3. Desktop

- [x] 3.1 Read Markdown into the reading blocks: headings, hard breaks, nested lists with toggleable boxes, fences, quotes, callouts, pipe tables, rules, pinned image lines, hidden front matter and comments; verify blocks, inline spans, escapes and linear work.
- [x] 3.2 Create notes in a picked or preferred format, refuse renames that change the format, highlight and preview by format, and insert images in the note's syntax; verify creation, links and renames over a real vault.
- [x] 3.3 Verify the running window under Xvfb: an imported Markdown note with its front matter title, highlighting and rendered blocks, a Markdown note created from the picker, an autosaved edit with a resolved link, and a checklist ticked from the preview.

## 4. Acceptance and records

- [x] 4.1 Register the `ui/markdown` suite and the `markdown-notes` capability; verify strict acceptance passes.
- [x] 4.2 Update the documents and archive the change with its baseline.

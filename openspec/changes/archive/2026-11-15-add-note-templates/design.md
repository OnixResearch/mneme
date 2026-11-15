# Design: note templates

## Context

Templates are Markdown or AsciiDoc notes stored in a vault. They must remain
editable, but ordinary note results should not mistake reusable starting
material for authored notes.

## Goals

- Reuse the existing switcher, palette, vault creation and editor undo path.
- Fill variables deterministically in the pure notes core.
- Make template visibility and insertion behavior explicit.

## Non-goals

- Template inheritance, prompts for individual variables, date localization,
  or front matter parsing for AsciiDoc.
- A separate template file format or settings store.

## Decisions

- A logical path beginning `templates/` identifies a template. Templates stay
  in the index so the switcher and folder tree can open them; list, tag, search,
  structured-view, graph and inbox projections exclude them.
- `{{title}}` uses the requested new-note title (or the open-note title when
  inserting); `{{date}}` is `YYYY-MM-DD`; `{{time}}` is `HH:mm`. The
  `{{date:FORMAT}}` form accepts `YYYY`, `MM`, `DD`, `HH` and `mm`, with
  punctuation as separators. An unknown name or format remains byte-for-byte
  in braces and is listed in the status line.
- Creating from a template imports its filled source unchanged, including valid
  Markdown front matter. Inserting into an existing note drops valid Markdown
  front matter through its closing `---` or `...` line and inserts the remaining
  body only. AsciiDoc insertion uses the full source.
- Rendered insertion uses `outline::insert_part` after the part holding the
  caret. Source insertion uses the editor caret. Both call the existing
  `replace_source` path once, making the insertion one undo step.

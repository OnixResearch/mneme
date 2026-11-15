# Add search operators and vault-wide replace

## Why

Mneme's note search matched a single case-insensitive substring and returned at
most twenty notes; replacement only changed the open note. Obsidian, Logseq,
and Notion support richer search across a vault. This change closes that gap
([#30](https://github.com/OnixResearch/mneme/issues/30)).

## What Changes

- Add AND terms, quoted phrases, `OR`, `-term`, metadata filters, same-line
  terms, checklist-state filters, and a bounded regular-expression subset.
- Show every matching note in paged results, expose all matching lines through
  bounded line pages, open a note at a selected line, and explain incomplete
  searches.
- Preview literal replacements by note and line with before/after text, refuse
  affected notes with unsaved drafts, and commit the reviewed changes as one
  workspace revision while publishing folder-vault files.
- Register the production-backed `ui/search` acceptance suite.

## Capabilities

### New Capabilities

- `search-operators`: bounded query operators, exhaustive paged search, and
  reviewed vault-wide replacement.

### Modified Capabilities

None.

## Impact

The pure `mneme-notes` search core and desktop vault/sidebar change. The desktop
uses the pinned engine's existing multi-document import path; the engine and
workspace schema do not change. The evaluation harness adds the `ui/search`
suite and required-capability registration.

## Dependencies

- [add-vault-index](../archive/2026-11-14-add-vault-index/proposal.md) supplies
  the per-revision note index and committed-source search.
- [add-note-management](../archive/2026-11-11-add-note-management/proposal.md)
  supplies the original content-search surface.
- [add-folder-vaults](../archive/2026-11-14-add-folder-vaults/proposal.md)
  supplies in-place folder-vault file publication.
- [fix-draft-custody](../archive/2026-11-14-fix-draft-custody/proposal.md)
  supplies draft custody and recovery boundaries.

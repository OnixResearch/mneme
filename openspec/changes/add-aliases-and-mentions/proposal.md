# Resolve aliases and link mentions

## Why

Obsidian and Logseq resolve a note's front-matter aliases and show unlinked
mentions that can be linked in place. Mneme currently treats aliases as plain
properties and its Links tab reports only existing wiki links
([#27](https://github.com/OnixResearch/mneme/issues/27)).

## What Changes

- Resolve Markdown and AsciiDoc `aliases` properties alongside note titles;
  keep shared aliases and title collisions ambiguous, and include aliases in
  switcher ranking and link completion.
- Show a bounded, case-insensitive whole-word scan of the open note's title and
  aliases in other committed notes, excluding existing links, inline code and
  code blocks.
- Link one listed occurrence as a committed wiki-link edit, refusing drafts or
  stale source revisions and refreshing the note list after success.
- Keep links written through a retained alias unchanged when a note is renamed.

## Capabilities

### New Capabilities

- `aliases-and-mentions`: resolving note aliases and finding and linking unlinked mentions.

### Modified Capabilities

None.

## Impact

The pure note index and link resolver, quick-switcher ranking and completion,
the desktop Links tab and committed Vault edits, and the `ui/mentions`
acceptance suite change. The engine is unchanged.

## Dependencies

- [add-markdown-notes](../archive/2026-11-14-add-markdown-notes/proposal.md)
  supplies Markdown front matter and wiki-link parsing.
- [add-vault-index](../archive/2026-11-14-add-vault-index/proposal.md)
  supplies the per-revision committed note index.
- [add-note-navigation](../archive/2026-11-14-add-note-navigation/proposal.md)
  supplies wiki-link resolution, backlinks and rename rewriting.

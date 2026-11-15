# Add hover preview

## Why

Obsidian and Logseq show a linked note's content when the pointer rests on a
link. Mneme opened a link only by clicking it
([#28](https://github.com/OnixResearch/mneme/issues/28)).

## What Changes

- Resting the pointer on a wiki link in the rendered note, on an entry in the
  Links tab's outgoing links or backlinks, or on a note in the graph opens a
  card with the start of that note, rendered, after a short delay; a link to a
  heading shows that heading's section.
- The card closes when the pointer leaves; clicking the link opens the note in
  a tab, as before.
- A link to no note, to more than one note, or to a missing heading says so in
  the card.
- AsciiDoc wiki links keep the heading after `#`, as Markdown links do, so
  they open at that heading.

## Capabilities

### New Capabilities

- `hover-preview`: hover cards for links and notes.

### Modified Capabilities

None.

## Impact

App only: `preview::pointer::Watch` (reports the link under the pointer in
a rich text), `preview::transclusion::{glimpse, glimpse_note}`,
`Block::{links_to, has_wiki_link}`, the graph canvas's `on_hover`, the
shell's `Glance` state and messages, the `popover` style, and the
`ui/glance` acceptance suite. The engine is unchanged.

## Dependencies

- [add-rendered-editing](../archive/2026-11-14-add-rendered-editing/proposal.md)
  supplies the rendered view whose links have cards.
- [add-structured-views](../archive/2026-11-14-add-structured-views/proposal.md)
  supplies the graph whose notes have cards.

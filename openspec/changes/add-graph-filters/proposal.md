# Add graph filters, groups and depth

## Why

Obsidian's graph filters by search, colors groups and sets the local graph's
depth. Mneme's graph showed two links around the open note or the most linked
notes, with no filters or colors
([#34](https://github.com/OnixResearch/mneme/issues/34)).

## What Changes

- A filter of words, `tag:name` and `path:text` terms decides which notes
  both graphs draw; links in the local graph pass only through drawn notes.
- Switches draw or hide notes without links and archived notes.
- Notes are colored by their first tag or their folder, with a legend.
- The local graph reaches one, two or three links.
- The filter, switches, grouping and depth are kept per vault.

## Capabilities

### New Capabilities

- `graph-filters`: graph filters, groups and depth.

### Modified Capabilities

None.

## Impact

App only: `listing::graph::{Lens, Grouping, DEPTH_LIMIT}` and the lens
argument of `around` and `whole`, node groups, the canvas's group colors
and `legend`, the graph controls, the `graph` section of the vault's
settings, and the `ui/lens` acceptance suite. The engine is unchanged.

## Dependencies

- [add-structured-views](../archive/2026-11-14-add-structured-views/proposal.md)
  supplies the graph.

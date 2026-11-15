# Design: add-graph-filters

## Context

The graph core takes a neighbourhood of two links or the most linked notes and
lays them out with a deterministic force simulation. Notes carry tags from
front matter, prose and AsciiDoc `:tags:`, and a logical path.

## Goals

- Narrow the graph to the notes of interest in both scopes.
- Color notes by tag or folder without moving them.

## Non-goals

- Colors chosen by the reader per group, and more than one group per note.
- Saved named graph views.

## Decisions

### 1. One lens for both scopes

`Lens` holds the query, the two switches and the grouping. A note is drawn
when every query term matches, ignoring case: `tag:name` against its tags,
`path:text` against its path, and other words against its title or path.
The local graph walks links only through drawn notes and always draws the
center; the whole vault's ranking still counts every link a note has.

### 2. Groups do not change the layout

A node's group is its alphabetically first tag or its folder. Groups are a
property of the drawn notes only, so the same notes lay out the same with any
grouping; the canvas colors groups from a fixed set of eight colors in name
order and the legend names at most twelve.

### 3. Depth

The local graph reaches one to three links (`DEPTH_LIMIT`); larger requests
stop at three.

### 4. Kept per vault

The filter, switches, grouping and depth are written to the `graph` section of
the vault's settings on every change and read when the vault opens.

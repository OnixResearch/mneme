# graph-filters Specification

## Purpose

Filter whole-vault and local note graphs, color notes by tag or folder without changing their layout, and keep graph controls per vault.

## Requirements

### Requirement: A filter decides which notes the graph draws

Both graph scopes SHALL draw only notes matching every filter term, where
`tag:name` matches a tag, `path:text` text in the path and other words the
title or path, ignoring case; notes without links and archived notes SHALL be
drawn on request, and the local graph SHALL reach notes only through drawn ones.

#### Scenario: Filtering by tag

- **WHEN** the reader filters the whole vault by `tag:veg`
- **THEN** only notes tagged veg are drawn

### Requirement: Groups color notes without moving them

Grouping by tag or folder SHALL color each note by its first tag or its folder,
and the same notes SHALL lay out the same with any grouping.

#### Scenario: Grouping by tag

- **WHEN** the reader groups the graph by tag
- **THEN** each tagged note is colored by its first tag and no note moves

### Requirement: The local graph has a depth and settings are kept

The local graph SHALL reach one to three links as chosen, and the filter,
switches, grouping and depth SHALL be kept per vault across restarts.

#### Scenario: A restart

- **WHEN** the reader sets a filter and depth three, then starts the window again
- **THEN** the graph opens with the same filter and depth

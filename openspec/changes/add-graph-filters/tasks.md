# Tasks: add-graph-filters

## 1. Notes core

- [x] 1.1 Filter both scopes by words, tags and paths, with orphan and archive switches; verify with unit tests and the `ui/lens` cases.
- [x] 1.2 Group notes by first tag or folder without changing the layout; verify with unit tests and the `ui/lens` cases.
- [x] 1.3 Bound the local graph's depth to three links; verify with unit tests and the `ui/lens` cases.

## 2. Desktop

- [x] 2.1 Show the filter, switches, grouping, depth and legend, and color nodes by group; verify in the running window under Xvfb.
- [x] 2.2 Keep the graph settings per vault; verify through a restart in the shell's update loop.

## 3. Acceptance and records

- [x] 3.1 Register the `ui/lens` suite and the `graph-filters` capability; verify strict acceptance passes.
- [x] 3.2 Update the documents and archive the change with its baseline.

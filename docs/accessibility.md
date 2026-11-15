# Accessibility assessment

Assessed 2026-11-14 against the desktop shell at the
[add-desktop-reach](../openspec/changes/archive/2026-11-14-add-desktop-reach/proposal.md)
revision. Each row says what holds, how it is checked, and what is missing.

| Area | State | Evidence | Gap |
| --- | --- | --- | --- |
| Screen readers | Not supported. The pinned iced fork (`ibaryshnikov/iced` at `1296490`) builds no accessibility tree, so VoiceOver, Orca and NVDA see an empty window. | The fork's sources contain no AccessKit or platform accessibility code. | Needs accessibility support in iced. Until then the `mneme` CLI and the MCP server read and write the same notes without the window. |
| Keyboard | Every action is reachable: the palette (Ctrl+K) lists the shell's commands, including a command for each board card move, conflict choice, property removal and graph node, the switcher (Ctrl+O) opens any note, Ctrl+Tab moves between fields, and shortcuts cover saving, finding, tabs, history, zoom and proposal decisions. | `keyboard_shortcuts_cover_tabs_notes_commit_and_cancel`, `board_moves_and_property_removal_run_from_the_palette` and the palette tests. | Only text fields and the editor take keyboard focus in the pinned iced, so a button is reached through its palette command rather than by Tab. |
| Contrast | Every text color reaches 4.5:1, the WCAG 2.2 AA level for body text, on the canvas, cards, raised surfaces and its own badge fill, in both themes. The light theme's accent, success, warning and danger colors were darkened to get there. | `token_self_check`, run by the `ui/visual` and `ui/reach` acceptance suites. | None for text. Focus rings and borders are not held to the 3:1 non-text level by a check. |
| Size | The interface zooms from 80% to 200% (Ctrl+=, Ctrl+-, Ctrl+0, or the palette) and follows the system scale factor. Zooming in stops where the window would no longer hold the narrowest layout. The zoom, theme and sidebar mode are remembered between runs. | `ui/reach` case `zoom-steps-within-the-window`, `ui/remember` and `the_window_remembers_zoom_theme_and_sidebar_between_runs`; checked in the running window. | Small labels are 10 and 11 logical pixels at 100%. |
| Color alone | Meaning never rides on color alone: compared lines carry `-` and `+`, badges carry words, the selected note and tab carry `▸`. | Reviewed in the running window. | None known. |
| Motion | The shell has no animated transitions. | Reviewed in the running window. | None known. |
| Text input | Input-method composition reaches the editor through winit's input-method events. | The fork converts winit `Ime` events. | Not tried with a CJK input method. |

## Order of work

1. Palette commands for the actions that only a pointer reached: done in
   [add-keyboard-access](../openspec/changes/archive/2026-11-14-add-keyboard-access/proposal.md).
2. Remembering the zoom and the theme between runs: done in the same change.
3. Screen reader support, once the toolkit provides an accessibility tree
   ([#43](https://github.com/OnixResearch/mneme/issues/43) tracks it).

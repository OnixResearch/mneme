# Tasks: add-desktop-visual-system

## 1. Tokens and themes

- [x] 1.1 Add dark and light application themes plus surface, border, muted, spacing, radius, and type tokens; verify primary text contrast and a theme round trip.
- [x] 1.2 Add button, input, editor, card, tab, badge, note-row, and scrollbar style functions with hover/pressed/focused/selected variants; verify each variant renders and selected states keep a textual marker.

## 2. Shell layout and application

- [x] 2.1 Rebuild the window chrome as a header bar plus three cards with the design spacing and typography; verify all existing controls, status labels, and shortcut hints remain present and reachable.
- [x] 2.2 Apply the styles and reading-view type scale across notes, editor, settings, links, and memory panels; verify the shell renders headlessly and the real window shows the new layout.
- [x] 2.3 Add the runtime light/dark switch; verify switching changes presentation only and does not alter the open note, draft, selection, or commands.

## 3. Verification

- [x] 3.1 Add render and token tests, run the full gates, and record visual review evidence for both themes.

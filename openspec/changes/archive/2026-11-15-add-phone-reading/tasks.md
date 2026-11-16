# Tasks: add-phone-reading

## 1. Renderer

- [x] 1.1 Move the desktop's block renderer into `mneme_desktop::preview::view`, generic over the shell's messages, with blocks that need shell state returned as a `ShellBlock`, and render the desktop through it; verify with the desktop tests and under Xvfb. Evidence: `shell/desktop/views/rich.rs` is gone, the desktop implements `preview::view::Messages`; the desktop tests pass, and under Xvfb at scale factor 1 a note showed its inline and display formulas and a Mermaid flowchart.
- [x] 1.2 Render the phone's note page with it, with a Source toggle; verify with the phone shell's tests and on the device. Evidence: `a_rendered_link_opens_its_note_and_back_returns_through_the_trail`; on the Pixel 9 Pro Fold a synced note showed headings, links, nested and numbered lists, checklist boxes, a table, highlighted code, a quote and a footnote reference. Formulas and diagrams do not draw at the phone's scale factor (design decision 4).

## 2. Navigation and touch

- [x] 2.1 Follow wiki links, block links and `((uuid))` on the phone with Back through the trail; verify with `ui/reading` and on the device. Evidence: `ui/reading` case `a-rendered-link-opens-its-note-and-back-returns`; on the Pixel tapping `[[Welcome]]` opened Welcome rendered and the system Back returned to the note it was in.
- [x] 2.2 Scroll by dragging on Android without a tap firing; verify on the device. Evidence: on the Pixel a swipe scrolled a long note by about a screen, a long drag that started on a list row opened nothing, and a tap on a row opened its note.

## 3. Acceptance and records

- [x] 3.1 Register `ui/reading`; verify strict acceptance passes. Evidence: strict acceptance passed with `ui/reading` registered for the `phone-reading` capability.
- [x] 3.2 Archive the change with its baseline. Evidence: archived on 2026-11-15 with the baseline `openspec/specs/phone-reading/spec.md`, added to `docs/plan.json` in phase 14; `npm run check` passes.

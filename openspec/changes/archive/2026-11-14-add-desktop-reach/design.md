# Design: add-desktop-reach

## Context

The flake lists Darwin systems, but the package installed only a Linux launcher
entry. The shell lays itself out per width and asks for at least 676 × 560.
The design self-check held primary, muted and faint text to their floors, not
the role colors.

## Goals

- A Mac user builds and starts Mneme from the same flake.
- Text is readable at 4.5:1 everywhere, and the interface can be made larger
  without breaking the layout.
- The accessibility and mobile positions are written down with evidence.

## Non-goals

- Windows, signing and notarization, an application icon.
- Screen reader support, which the pinned toolkit cannot provide.
- A phone build.

## Decisions

### 1. The macOS bundle

The Darwin package links `Applications/Mneme.app/Contents/MacOS/mneme-desktop`
to its own binary and copies the checked-in property list. The `macos-bundle`
check runs `xmllint` on the property list and reads its executable, package
type and identifier on every system, so a Linux run still catches a wrong
bundle; on Darwin it also runs the bundle's executable.

### 2. Zoom

`Zoom` steps through 80, 90, 100, 110, 125, 150, 175 and 200 percent, and the
application's scale factor is the level. The window reports its logical size
at the current zoom when it opens and when it is resized; the shell keeps it
at 100% by multiplying back. A larger level is refused when the window at 100%
divided by that level is narrower or lower than the narrowest layout, and the
status line says to enlarge the window. The zoom is not stored.

### 3. Contrast

The light palette's accent, success, warning and danger colors are the least
darkening of the previous colors that keeps 4.5:1 on the canvas, cards, raised
surfaces and each badge fill, with a margin over 4.6. `badge_colors` gives the
badge text and fill to both `badge_style` and the self-check, so the check
measures what is drawn.

### 4. Assessments

The accessibility assessment records each area's state, evidence and gap; the
mobile assessment records what a phone version reuses (the same iced fork runs
the Rats Android shell) and needs (a library shell, a one-pane layout, touch,
engine portability, packaging).

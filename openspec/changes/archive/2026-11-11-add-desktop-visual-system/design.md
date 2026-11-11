# Design: desktop visual system

## Context

The shell is built from the pinned Iced/Rats foundation. Iced exposes theme
catalogs and style functions for buttons, inputs, the editor, containers, and
scrollables, so a visual system can be implemented without changing widget
behavior or adding a second GUI runtime. The current theme is Iced's default
light theme, and most controls use default styling, which produces a flat,
undifferentiated surface.

## Goals

- One coherent visual language across notes, editor, reading view, settings, and
  memory panels.
- A modern layered look in the spirit of Longbridge's GPUI components: canvas,
  raised cards, 1 px borders, restrained accent, rounded controls, compact
  typography.
- Dark and light variants with readable text and a runtime switch.
- Distinct hover, pressed, focused, disabled, and selected states.
- No loss of textual status, provenance, coverage, or shortcut cues.

## Non-goals

- Replacing Iced with GPUI or importing another component library.
- Adding icons or image assets that require new dependencies.
- New functionality, commands, or data views.
- Claiming native screen-reader support.

## Decisions

### Tokens

A new `mneme-desktop::design` module owns the tokens:

- themes: `Mneme Dark` and `Mneme Light` custom palettes (canvas, text, primary,
  success, warning, danger);
- surfaces derived from the theme's extended palette (`base`, `weak`,
  `strong`);
- spacing scale 4/8/12/16/24, radii 6/10/14, type sizes 10/11/12/13/15/18/28;
- muted text and border colors derived by mixing palette text and background so
  they remain readable in both themes.

The application selects the theme from state, and a header control toggles it.
The default is dark, matching the denser writing-tool context; the choice is
session state, not persisted workspace data.

### Component styles

Style functions, not ad-hoc colors, define each component:

- `primary`: accent background, readable on-accent text, subtle hover/pressed
  darkening; used for Save, Create, Rename, and other forward actions.
- `secondary`: raised surface with border; used for preview, refresh, restore,
  and table/graph navigation.
- `ghost`: transparent until hover; used for tabs, search, archived toggle, and
  note rows.
- `selectable(active)`: ghost plus accent-weak background and accent text when
  active; used for note rows and segmented tabs.
- `danger`: danger-tinted text/border for irreversible actions; no current
  control is wired to it because erasure stays in retention.
- text input and editor: surface background, 1 px border, accent border on
  focus, muted placeholder, readable value.
- cards: raised surface, 1 px border, 10–14 px radius; the canvas is a distinct
  darker/lighter layer.
- scrollbars: thin rail with a muted scroller, accent on hover.
- badges: small pill with role background and role text.

Every button gets enough horizontal/vertical padding and a consistent radius.
Hover and pressed states change background; focus is visible through the input
or editor border.

### Layout

The window becomes:

1. a header bar: brand, scope badge, theme switch, concise shortcut hint, and
   the current status message;
2. one row of three cards with 12 px gaps and 12 px outer padding: notes
   sidebar (264 px), writing pane (fill), context pane (380 px).

The sidebar keeps title/filter/search/archive/list/new-note order; the writing
pane keeps breadcrumb, title, actions, editor/preview, diagnostics and footer;
the context pane keeps segmented Links/Properties/Memory tabs. Cards own their
padding, so existing sections drop their duplicated outer padding.

The reading view uses the type scale: large bold title, bold section headings,
13 px body, monospace code on a raised surface, accent left border for quotes,
warning surface for admonitions.

### State and accessibility

Active note and active tab carry both a marker (`▸`) and the selected style.
Draft/committed/archived badges keep text. Focus status and shortcut help
remain textual. Hover-only affordances are never the only way to reach a
control; all controls remain buttons/inputs with the same messages. The theme
switch is a labeled control, not a color swatch.

### Compatibility

The style module uses only public Iced APIs already compiled into the pinned
fork. No new crate features are required. Headless render tests keep working
because they pass an explicit theme; the shell render test uses the app theme.

## Risks

- Dark-surface contrast can fail for muted text. Tokens mix toward the readable
  palette text and are checked by a contrast test for the main text/surface
  pairs.
- Custom styles can hide keyboard focus on buttons, which Iced does not focus
  anyway; the existing textual focus status and focusable inputs remain.
- A denser layout can clip narrow content. Panes use independent scrollables;
  the memory tab keeps its horizontal scroll.

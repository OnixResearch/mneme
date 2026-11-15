# Design: add-structured-views

## Context

The note index held each note's title, path, text, links and tags. The engine
reads front matter titles and bindings; other fields were kept as text. The
desktop drew with iced widgets only, on the tiny-skia backend.

## Goals

- Properties are text in the note, so they sync, diff and round-trip like the
  rest of it; editing one never rewrites lines it does not own.
- A view is a note's text too, versioned and linked like it, and runs over the
  same committed index as search and backlinks.
- The graph is the same picture every time for the same vault.

## Non-goals

- YAML: front matter stays `name: value` lines, flow lists and `- item` lists.
- Formulas, relations between views, and dragging cards; cards move by buttons.
- Views in AsciiDoc notes; the AsciiDoc header carries properties only.
- Persisting the graph's pan and zoom.

## Decisions

### 1. Properties

`vault::properties::of_source` reads the front matter block at the start of a
Markdown note (closed by `---` or `...`) or the AsciiDoc header up to its first
blank line; a repeated name keeps its first value and at most 64 are read.
`set` replaces a field and its list lines, or adds one before the closing
fence (creating front matter when there is none, or adding an attribute at the
end of the header); `remove` drops them; other lines are kept byte for byte.
Names are letters, digits, spaces, `-` and `_`; values are one line. Kinds
are inferred: `true`/`false`, numbers, `YYYY-MM-DD` dates, lists, text. The
index records each note's properties when it parses the source.

### 2. Views

`listing::query::parse` reads `name: value` lines and refuses unknown names,
malformed filters, a board without `group:` and limits outside 1 to 500, with
the line number. `run` starts from all notes, a tag or a folder (archived
notes are left out), applies every `where:` (`=`, `!=`, `~` contains,
`exists`, `missing`, without letter case), sorts with numbers by value, text
without case and empty values last in either direction, and keeps 500 rows. A
board's lanes are the named `lanes:` in order, other values by name, then
notes without the value. `title`, `path` and `tags` name a note's own fields.
The desktop runs a note's views (at most eight) when its preview is parsed or
the index changes, never per frame.

### 3. Moving a card

A card moved on the open note edits the editor's source. On another note,
`Vault::set_property` opens it, refuses when it has a draft (so unsaved work is
never overwritten), writes the property and saves, which commits and, in a
folder vault, rewrites its file. The list reload then reruns the views.

### 4. The graph

`listing::graph::around` walks links in either direction two steps from the
open note; `whole` takes the most linked notes, then by title. Both keep 400
notes and report how many qualified. `layout` starts from a golden-angle
spiral and runs 120 Fruchterman–Reingold steps with a pull towards the middle,
then scales into the unit square, so the same index gives the same picture.

### 5. Drawing on the pinned backend

The graph uses the iced canvas. The pinned tiny-skia backend translates a
canvas's clip by the canvas origin twice and misplaces canvas text when it
repaints, so the canvas's clip reaches back to the window origin, everything
outside the canvas is culled (edges by Liang–Barsky clipping), a clear
rectangle over the canvas makes every redraw repaint all of it, and labels are
drawn as glyph outlines.

# Design: add-phone-reading

## Context

The phone shell (`shell::mobile`) shares the library's vault, search, capture
and review code with the desktop, but its note page showed the draft source in
a text widget. The desktop's renderer lived in the desktop shell and published
desktop messages. The Android runner fed every touch to iced as a mouse event.

## Goals

- Show a note on the phone the way the desktop shows it.
- Move between linked notes on the phone and back again.
- Scroll long notes and lists by dragging.

## Non-goals

- Editing existing notes on the phone; capture stays the way to write.
- Images, view blocks and hover cards on the phone.

## Decisions

### 1. One renderer for both shells

The block renderer moves into the library and asks the shell what a click
means through a `Messages` trait: open a link, jump to a footnote, tick a
checklist box, report the hovered link. Blocks that need a shell's state
(images, embeds and view blocks) come back as a `ShellBlock` for the shell to
draw, exhaustively. The phone answers no to footnotes, boxes and hover cards;
it names an image by its caption, says view blocks show on the desktop, and
turns an embed into a button that opens the embedded note. Copying the
renderer into the phone shell was rejected: it is about a thousand lines with
the formula and diagram canvases.

### 2. Links and Back

A link opens the note it names, or the note holding the block a `#^id` or
`((uuid))` names, through the note index; heading and block fragments open the
note at its top, since the phone has no caret. The phone keeps a trail of the
notes links left: Back steps through it before it leaves the note page, and
opening a note from the list, search or Inbox starts a new trail. Web links
are reported rather than opened.

### 3. Drag to scroll

A scrollable scrolls on a wheel or a touch drag, but a button under the finger
captures the press first, so a list of note buttons never scrolled. The
runner now treats a touch as a mouse press until the finger moves 10 logical
pixels; then it releases the press with no cursor, so nothing clicks, and
turns further movement into pixel wheel deltas, which every scrollable and the
text editor already handle. A touch that does not move that far is a tap.

### 4. Formulas and diagrams are not drawn yet

Formulas and Mermaid diagrams are iced canvases. The pinned iced renderer
places canvas geometry wrongly at any scale factor other than 1: on the phone
(about 2.6) and on a desktop run at scale factor 2 the formula and diagram
boxes stay empty, or the drawing appears offset after scrolling, while every
other block renders. The canvases show correctly at scale factor 1. Changing
the frame's clip and the transform order inside the renderer did not cure it,
so the fix belongs in the renderer; until then the source toggle shows the
formula and the diagram text.

Canvas text now uses the body face the typeface detection chose, as every
other text does, instead of the generic default family, which may name no
font on a phone.

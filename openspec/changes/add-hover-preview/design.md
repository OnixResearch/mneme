# Design: add-hover-preview

## Context

The rendered view draws a paragraph's spans as one iced rich text, which opens
a link when it is clicked but does not say which link the pointer is over. The
note index already holds every note's committed text, and embeds
(`![[Note]]`) are resolved from it.

## Goals

- Show a linked note's start beside the pointer without opening it.
- Never read storage while the pointer moves across links.

## Non-goals

- Interacting with the card's own content, such as following links in it.
- Cards in the source editor or for links to web pages.

## Decisions

### 1. Finding the hovered link

`preview::pointer::Watch` wraps a rich text that has wiki links, lays the
same spans out in a paragraph of its own with the rich text's parameters, and
publishes the link it left and the link it entered whenever the span under the
pointer changes. Reporting both in one message keeps a late leave from one text
from closing the card another text has just opened. Link-tab entries use mouse
areas; the graph canvas reports the node it leaves and enters.

### 2. Delay without reads

Entering a link records it and the instant; while a card waits, a 100 ms timer
checks whether 450 ms have passed. Moving on restarts the wait. The card is
built from the note index, exactly as an embed is, so it shows committed text
and never starts a read.

### 3. What the card shows

`transclusion::glimpse` resolves the target as an embed does, keeps a
`#Heading` section, and shows at most twelve blocks; images, embeds and views
inside are named rather than loaded. The card is at most 420 pixels wide and
its text at most 280 high, with a footer that says the text is committed. A
note that starts with its own title as a heading shows the title once.

### 4. Stable widgets

A block with wiki links and every Links-tab entry is always wrapped in a
tooltip, empty until its card opens, and the graph always has its card layer.
Opening a card therefore keeps the state of the widgets that report the pointer
leaving, and the graph's pan and zoom.

### 5. No shadow

The card has a border in the accent color instead of a shadow: the software
renderer left a trace of a shadow drawn past the card after it closed.

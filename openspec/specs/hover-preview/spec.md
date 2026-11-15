# hover-preview Specification

## Purpose

Show a bounded, rendered preview of a linked note or heading section while the pointer rests on it, without starting a storage read.

## Requirements

### Requirement: Resting on a link shows the linked note

Resting the pointer on a wiki link in the rendered note, a Links-tab entry or a
graph note SHALL show, after a short delay, a card with the start of that
note's committed text, rendered and bounded in size; a link to a heading SHALL
show that heading's section.

#### Scenario: A section link

- **WHEN** the pointer rests on `[[Compost#Browns]]`
- **THEN** a card shows the Browns section of Compost and nothing outside it

### Requirement: Cards follow the pointer without reads

A card SHALL close when the pointer leaves what it is for, moving onto another
link SHALL restart the delay for that link, and showing cards SHALL NOT start
a storage read.

#### Scenario: Moving across links

- **WHEN** the pointer moves across several links and rests on the last
- **THEN** only the last link's card opens and no read starts

### Requirement: A card without a note says why

A card for a link that names no note, more than one note, or a heading the
note does not have SHALL say so.

#### Scenario: A link to no note

- **WHEN** the pointer rests on a link to a note that does not exist
- **THEN** the card says that no note has this name yet

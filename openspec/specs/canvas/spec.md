# canvas Specification

## Purpose

The canvas capability lets users arrange note, text, and group cards with edges in a native spatial view. It reads and writes bounded JSON Canvas 1.0 files and updates file-card paths when notes move.

## Requirements

### Requirement: JSON Canvas data is retained

Mneme SHALL read and write bounded JSON Canvas 1.0 documents, draw file, text and group nodes and their edges, and retain unknown fields and node kinds it does not draw.

#### Scenario: An Obsidian canvas has extension data

- **WHEN** a canvas with unknown node fields and a URL node is opened and saved
- **THEN** its unknown fields and URL node remain in the saved JSON

### Requirement: Canvas edits are saved

The canvas pane SHALL create and open relative `.canvas` files, allow cards to move, resize and connect, allow text-card edits, save each change atomically, and undo the last saved change.

#### Scenario: A card is moved

- **WHEN** a reader drags a card to a new position
- **THEN** the new position is saved and the preceding canvas state can be restored

### Requirement: Note cards follow note moves

When a note is renamed, archived or restored through Mneme, its old path in each configured canvas file node SHALL be rewritten to the new path.

#### Scenario: A folder note is renamed

- **WHEN** Mneme renames a note referenced by a folder canvas
- **THEN** the canvas file node names the note's committed new path

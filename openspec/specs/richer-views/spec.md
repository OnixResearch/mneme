# richer-views Specification

## Purpose
Richer views let readers edit note properties in place and inspect vault notes through typed table, list, gallery and calendar layouts. Bounded formulas and relation rollups show derived values while reporting incomplete results.

## Requirements

### Requirement: Property cells are editable with type checks
The desktop SHALL edit authored table cells as note properties, use one undoable source edit for the open note, refuse a draft when committing another note, and reject values that fail that vault's declared kind with a reason.

#### Scenario: A declared number refuses text
- **WHEN** a reader commits `many` to a property declared as number
- **THEN** Mneme keeps the source unchanged and reports that a finite number was expected

### Requirement: Views provide list, gallery and calendar layouts
A view SHALL support list rows, gallery cards with an exact pinned-image cover property, and a date-property calendar for one fixed month, while retaining table, board and task layouts.

#### Scenario: A gallery names an unavailable cover
- **WHEN** a gallery cover property names an invalid or unavailable image
- **THEN** the card shows that image name instead of fetching or hiding it

### Requirement: Formulas and relation rollups are bounded
A view SHALL evaluate bounded arithmetic, comparisons, conditional and string formulas over properties, and count, sum, min or max rollups over resolved wiki-link relations; a cell SHALL show an error when evaluation is refused.

#### Scenario: A relation rollup sums a property
- **WHEN** a note links to two indexed notes with numeric `points`
- **THEN** its `children.sum` cell shows both points added together

### Requirement: View limits report incomplete coverage
A view SHALL cap scanned notes, visible rows, task-source bytes, formula steps and related notes, and SHALL state when any bound or evaluation error prevents a complete result.

#### Scenario: A row limit is reached
- **WHEN** more notes match than the view's limit
- **THEN** the view names the rows shown and says that its result is incomplete

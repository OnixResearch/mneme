## ADDED Requirements

### Requirement: Editable ink is an immutable retained original

Mneme SHALL retain versioned editable ink JSON with stable page, layer and stroke identities, coordinate frames, ordered samples and timestamps, pen type/color/width and observed optional pressure/tilt. Missing pen data SHALL remain absent. Editing SHALL create a new original revision without changing old citation bytes or regenerating retained stroke identities.

#### Scenario: Move and reopen a drawing

- **WHEN** a reader writes, moves, erases, undoes/redoes, saves, closes and reopens an ink note
- **THEN** the finalized drawing reopens with the same stroke identities, exact stored samples and committed offsets, and old pins still open their original bytes

### Requirement: Finalized gestures are recoverable independently of recognition

Mneme SHALL durably stage finalized gestures before original publication. A source commit and note-embed update SHALL have separately reported outcomes. Independent note edits and ink revisions SHALL NOT be overwritten. Explicit recovery SHALL preserve finalized gestures, including recovery as a separate editable note when another ink revision won.

#### Scenario: The original saved but the note changed

- **WHEN** finalized ink commits while independently edited note text prevents updating its embed
- **THEN** Mneme reports the exact saved ink pin, retains recovery custody and old citations, and explicit adoption preserves unrelated prose

#### Scenario: Recognition is unavailable

- **WHEN** a model is missing, returns no text or fails
- **THEN** finalized ink remains editable and recoverable, without being flattened or replaced by a raster

### Requirement: Writing and navigation use distinct native input routes

Mneme SHALL support writing, continuous whole-stroke erasing, selection/move, zoom/pan and undo/redo through its native surface. Coordinates SHALL map through the viewport to page units. Mobile ink gestures SHALL reach this surface before touch-to-scroll conversion. Native tool identity and optional axes SHALL come from actual platform reports, not finger pressure or invented defaults.

#### Scenario: A pointer draws after zoom and pan

- **WHEN** a pointer draws through a translated, zoomed viewport
- **THEN** finalized samples are stored at the corresponding page coordinates, and navigating never appends drawing strokes

#### Scenario: A gesture is interrupted

- **WHEN** a second contact, cancellation, suspend, resize or route change interrupts native input
- **THEN** another pointer cannot finish the gesture, unfinished samples are discarded or visibly refused, and earlier finalized strokes remain retained

### Requirement: Selected recognition retains an exact raster and stroke mapping

Mneme SHALL deterministically rasterize selected retained ink under finite bounds and retain the raster and exact mapping with original ancestry. Search locations SHALL name the exact original page/layer/stroke IDs whose painted paths intersect the result. Unplaceable blocks SHALL NOT receive fabricated nearest-stroke links.

#### Scenario: Recognize and open a selected region

- **WHEN** selected ink is recognized and its wording is found
- **THEN** the result opens the exact retained page and strokes

### Requirement: Recognition readings and coverage stay distinct

Literal readings, mathematical structure and diagram interpretations SHALL remain separately labelled. Detected-block coverage SHALL NOT establish complete original-page coverage.

#### Scenario: Read a selection that mixes text and a diagram

- **WHEN** a recognized selection holds both literal text and a diagram
- **THEN** each block keeps its own reading label and provider telemetry, and the reported coverage is not presented as an exhaustive original-page count

### Requirement: Ink edits and text corrections preserve history

Moving or erasing ink SHALL create a new original revision with no silently reused old alignment. Exact old originals, machine text, human corrections and later recognition versions SHALL remain inspectable under current access policy. Reprocessing SHALL NOT overwrite the human correction selected by the engine.

#### Scenario: Reprocess a corrected drawing then move a stroke

- **WHEN** a corrected ink page is reprocessed and one stroke is moved
- **THEN** the correction retains engine precedence on its exact original, the late result remains another version, and the new ink revision does not pretend the old text is aligned to it

### Requirement: Ink uses the shared note, retention and exchange contracts

Ordinary notes SHALL link/embed ink by immutable source pin. JSON Canvas file cards SHALL reference the note without changing the supported interchange subset. Scope/forgetting and authenticated media exchange SHALL apply to editable originals, recovery custody, raster derivatives and recognized text. Historical reads and late arrivals SHALL NOT bypass current barriers.

#### Scenario: Forget or exchange an ink original

- **WHEN** ink is exchanged with a trusted scoped peer or explicitly forgotten
- **THEN** exchange preserves editable strokes and exact raster maps, while forgetting prevents original/derivative/text reads and resurrection by late work

### Requirement: Qualification states actual input capability

Desktop and physical supported pen-device verification SHALL exercise the actual native path. A capability inventory, injected mouse event, finger pressure or synthetic model fixture SHALL NOT be claimed as physical pen, pressure/tilt or handwriting-model evidence. Platform stroke recognizers SHALL use the same provenance/location contract and explicit reviewed JNI/packaging/model-data dependencies.

#### Scenario: A device has no observed active pen

- **WHEN** only finger input or a capability listing is available
- **THEN** Mneme reports that evidence accurately, keeps optional axes absent, and does not claim pen-feature qualification

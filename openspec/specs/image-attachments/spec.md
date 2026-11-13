# image-attachments Specification

## Purpose
Retain exact bounded PNG/JPEG source bytes and expose revision-pinned images
through notes, passive previews and authorized CLI/agent access, subject to
current scope and retention barriers. Authored captions remain distinct from
visual interpretation.

## Requirements

### Requirement: Images retain exact bounded source bytes

Image import SHALL validate PNG or JPEG bytes under explicit compressed-byte,
dimension and decoded-pixel limits, and retain exact bytes in the canonical
source store. Unsupported or malformed input MUST NOT commit. Idempotent
retries MUST remain bound to the original request bytes and options.

#### Scenario: Invalid input is named as PNG

- **GIVEN** an input whose filename claims PNG but whose content is malformed
- **WHEN** image import runs
- **THEN** it rejects the input without changing the workspace revision.

### Requirement: Image references are pinned and authorized

Notes and image reads SHALL identify an exact source revision. Image access
SHALL check caller scope and current source availability before returning bytes.
Historical references MUST NOT resolve to a newer file or bypass erasure.

#### Scenario: Working image changes after attachment

- **GIVEN** a note referencing a retained image revision
- **WHEN** the original external file is changed
- **THEN** preview continues to display the retained image bytes.

#### Scenario: Another scope references an image

- **GIVEN** an image owned by a scope the caller cannot read
- **WHEN** a note or agent command requests it
- **THEN** no encoded bytes or decoded pixels are disclosed.

### Requirement: Native and HTML image previews are passive

The desktop and HTML previews SHALL render supported retained images with
authored captions. They MUST NOT fetch network resources or execute image
content. Unavailable inputs SHALL have an explicit visible fallback.

#### Scenario: An image is forgotten after it was displayed

- **GIVEN** cached pixels for an image that is subsequently forgotten
- **WHEN** the application revalidates its eligibility generation
- **THEN** the pixels are discarded and the image is unavailable, including in historical reads.

### Requirement: Image descriptions remain attributed text

Authored captions SHALL remain searchable note text and MUST NOT be represented
as automatic visual recognition. CLI and agent/MCP access SHALL expose exact
image identity and media type without bypassing normal authorization.

#### Scenario: Recall finds an authored caption

- **GIVEN** a note containing an image and an authored caption
- **WHEN** lexical recall searches the caption
- **THEN** it returns the attributed note text, without claiming the pixels were understood.

# Handwriting pages

## ADDED Requirements

### Requirement: Exact originals precede recognition

CLI and desktop SHALL retain exact admitted PNG/JPEG/PDF originals with a note
before recognition. Images SHALL obey existing encoded-byte, dimension and
decoded-pixel bounds. PDFs SHALL obey 256 MiB and 32-page bounds and bounded
inspection/rendering. Invalid, oversized or uninspectable input SHALL be
visibly refused, never silently replaced with a smaller preview.

#### Scenario: Capture without a recognizer

- **WHEN** a bounded image is imported with no handwriting configuration
- **THEN** its exact original and note are retained, it remains inspectable, and no recognition is invented

#### Scenario: Malformed or oversized input

- **WHEN** an input fails a decode, inspection or declared resource bound
- **THEN** admission reports the reason without admitting a reduced original

### Requirement: A pinned official pipeline produces attributed page results

Recognition SHALL invoke the official PaddleOCR-VL v1.6 pipeline under bounded
per-page durable jobs, not substitute raw prompting. Results SHALL name exact
input pins/digests, model/runtime/preprocessing/configuration identities, page
indexes/frames, block identities/labels/order, content, original-space regions,
coverage and optional provider scores/alternative readings. Missing scores
SHALL remain absent.

#### Scenario: A photo and a multipage PDF

- **WHEN** the configured production worker recognizes a notebook photo and multipage PDF
- **THEN** each attempted page has durable status and retained structured output or an explicit empty/failure/partial outcome

#### Scenario: Detected regions yield no readable text

- **WHEN** the pipeline detects regions but cannot read any of them
- **THEN** the page's dimensions, orientation, detections and unread regions remain durable and inspectable, its partial outcome stays explicit, and empty text does not establish a blank original

### Requirement: Original-space mappings govern highlighting

Orientation/crop/resize mappings SHALL preserve original-space page locations.
PDF display and recognition SHALL use the same declared MediaBox frame.
Nonlinear or otherwise unmappable transforms SHALL NOT be presented as exact
original highlights; the processed source or missing mapping SHALL be named.
Disposable PDF page renders SHALL be clearly distinguished from original bytes.

#### Scenario: A distinctive phrase on a rotated page

- **WHEN** search or recall opens a recognized phrase after orientation or cropping
- **THEN** the native surface opens its exact retained capture/page and outlines only its mapped original region, not page zero or another page

#### Scenario: EXIF changes image orientation without changing its dimensions

- **WHEN** the retained image has a half-turn EXIF orientation
- **THEN** native display uses the same oriented coordinate frame as admission and recognition, rather than highlighting unrotated pixels of equal dimensions

### Requirement: Native controls retain truthful page and job state

The native surface SHALL support image/PDF import, image/copied-file paste and
drop, recognize, cancel, retry, distinct reprocess, page navigation and exact
original export. Per-page empty/failure/missing-region and partial-coverage
indications SHALL stay explicit. Original access SHALL not require recognition.
Late page/job results SHALL not cross request, document, scope or eligibility
boundaries. Exact exports SHALL not substitute rendered previews or overwrite
an existing file silently.

#### Scenario: Cancel and continue

- **WHEN** a job is cancelled while a page is running and later retried
- **THEN** completed pages remain, unfinished pages retain truthful status and can continue under the same durable request

#### Scenario: Another page or note is opened

- **WHEN** an earlier page render arrives after a newer page, another note or eligibility change
- **THEN** it is discarded and cannot replace or resurrect the displayed original

#### Scenario: A completed attempt has no selected text

- **WHEN** a durable attempt yielded no selected text and the reader deliberately reprocesses it
- **THEN** a new result request is available instead of repeatedly continuing an already-complete empty request

#### Scenario: Manual page navigation and correction

- **WHEN** a reader navigates away from a search passage's page and the review refreshes
- **THEN** the chosen page remains open without the old highlight, and focusing or editing a passage explicitly opens its own page again

### Requirement: Readings are distinct and corrections preserve their metadata

Literal transcription, structural recovery and semantic interpretation SHALL
remain separately labelled. Tables/formulas and diagram descriptions SHALL
not become verified assertions. Human corrections and alternative choices
SHALL preserve surviving block identities, reading classes/order, source
regions, telemetry and provenance while re-pinning UTF-8 text spans. Old
output/citations SHALL remain exact, subject to current access and forgetting.

#### Scenario: Correct a number beside a formula

- **WHEN** a reader corrects one aligned word/number containing multibyte text
- **THEN** only that segment's wording changes, other spans move correctly, block metadata and original locations remain, and the prior output is still readable at its old pin

### Requirement: Reprocessing never overwrites a person's correction

Reprocessing SHALL create another result. Engine selection SHALL preserve
human corrections over later machine output, including after restart. Other
readings SHALL remain reviewable alternatives. Unavailable/pruned/forgotten or
cross-scope originals SHALL not yield cached bytes, text or locations.

#### Scenario: Correct, reprocess and restart

- **WHEN** a corrected capture is reprocessed and the vault is reopened
- **THEN** the correction stays searched/selected and the later result remains an alternative until explicitly chosen

### Requirement: Qualification is local and does not borrow authority from model cards

Qualification SHALL include handwriting styles, technical names, code, numbers,
strikeouts, margins, formulas and poor photos with independently authored
truth. All attempted pages, refusals, failures, empty output and missing regions
SHALL remain accounted for. Synthetic contract fixtures SHALL not be reported
as real OCR evidence. Private notebook samples SHALL stay local; committed
fixtures SHALL be synthetic or properly redistributable.

#### Scenario: An uncertain diagram or strikeout

- **WHEN** the pipeline produces an interpretation or misses uncertain source content
- **THEN** the original stays inspectable, the output's reading class and missing coverage stay explicit, and no verified claim is silently substituted

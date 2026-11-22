# Android media

## ADDED Requirements

### Requirement: Foreground capture is independent of recognition

The phone SHALL record audio only while its activity is foreground, SHALL offer
system image/PDF/audio intake and a delegated camera capture path, and SHALL
retain original bytes and capture metadata through shared core admission
without requiring a model, network service or successful recognition. Existing
text quick capture SHALL remain available.

#### Scenario: Offline memo and notebook page

- **WHEN** the reader records a memo and picks or photographs a page with no recognizer configured and no network
- **THEN** each finalized original and its note can be saved, recognition is pending/not queued rather than falsely complete, and text quick capture still works

### Requirement: Permission and activity outcomes are explicit

The phone SHALL request microphone access through Android, SHALL leave camera
access to the delegated system app, and SHALL report denial, cancellation,
missing platform activity, silenced/interrupted input and lifecycle loss. A
permission request or accepted dispatch SHALL NOT count as a saved capture.
Leaving foreground SHALL stop microphone acquisition and preserve any complete
frames with an interrupted/partial notice. Recovery SHALL NOT read a live writer.

#### Scenario: Denial with leftover bytes

- **WHEN** microphone access is denied while a stale file exists under the capture's owned path and Save is attempted repeatedly
- **THEN** no source/note is admitted, denial stays terminal and no retry turns the file into a successful recording

#### Scenario: Rapid pause and resume

- **WHEN** the activity pauses and resumes before its microphone thread closes
- **THEN** save/recovery waits for the terminal writer receipt and the interrupted interval is not labelled an uninterrupted successful capture

### Requirement: Capture staging is owned and recoverable

A capture SHALL have a durable independent identity bound to its vault, scope,
intake and time. Native completion SHALL match that identity. Recovery SHALL
retain whole audio frames and retry the same original and note after uncertain
completion. Saved staging SHALL be released. Discard SHALL require confirmation
and fence late callbacks. Denied, cancelled, empty or unfinalized data SHALL NOT
be admitted.

#### Scenario: Core committed before the capture journal completed

- **WHEN** the process ends after original/note admission but before the phone received its saved receipt
- **THEN** recovery finds that same source and note, keeps its exact original, and creates no duplicate evidence or note

#### Scenario: Changed PDF bytes

- **WHEN** a staged PDF changes after Android counted its pages or no exact digest-bound count survived
- **THEN** recovery refuses mismatched/unknown extent rather than guessing or admitting it with stale metadata

#### Scenario: Discard a staged capture

- **WHEN** the reader confirms discard
- **THEN** late callbacks are fenced before the staged payload is deleted

### Requirement: Original inspection and located review are real

The phone SHALL display retained images and native PDF page renders, label
noncanonical renders, and play original recordings with explicit timestamp
seeking. A focused passage SHALL play only its own interval. Search/recognized
passage navigation SHALL open the exact capture, selected text revision and
page/region or audio interval. Missing/arriving originals SHALL remain distinct
from retained ones. Unaligned text SHALL imply no seek or region.

#### Scenario: Two originals in one note

- **WHEN** the reader seeks one recording and then plays a different recording
- **THEN** playback uses the second recording's own original and focused/default interval, not the first recording's seek

#### Scenario: Delayed page render after navigation

- **WHEN** a native page render finishes after the note, scope, capture, page or selected text changed
- **THEN** the stale result is ignored and cannot paint or focus a different source

### Requirement: Recognition and correction use shared authority

The phone SHALL use shared selected recognized text, provenance, structured
classifications, coverage, telemetry, alternatives and stale-checked correction
operations. Machine output SHALL NOT become an assertion or instruction.
Configured local jobs SHALL expose preparation/progress, cancellation,
retry/continue, durable state and failure/empty/partial outcomes. Late results
SHALL NOT displace a correction or attach to another note.

#### Scenario: Correction and later worker result

- **WHEN** a reader corrects a passage on the phone, a configured worker later processes that original and its signed result arrives
- **THEN** the human correction remains selected, the machine result remains a distinct alternative, and both preserve the exact original locations and provenance

#### Scenario: Recognition on another device

- **WHEN** recognition is not available on the phone
- **THEN** only an explicitly trusted worker device may process exchanged originals, with no implicit remote configuration

### Requirement: Folder media exchange has one implementation

CLI and phone SHALL use the same signed manifest/immutable-asset folder
transport, per-device workspace import, digest validation, progress and retry.
The phone SHALL keep its device secret, scope-bound out-of-band peer trust,
owned staging and SQLite workspace private, persist its chosen transport folder
per vault, and refuse private/workspace overlap including aliases. Forget/access
barriers SHALL precede late asset publication in either direction.

#### Scenario: Missing or corrupt media

- **WHEN** a recording/page bundle arrives before all chunks, or a chunk is corrupt
- **THEN** the phone shows pending/unavailable media with held/total progress and the rejection reason; a later valid retry publishes it once without duplicate notes/text
- **AND** note files alone do not establish that their media is available

#### Scenario: Forget before delayed arrival

- **WHEN** either device forgets a source or a scope is not admitted before delayed chunks or an old bundle arrive
- **THEN** the receiving workspace does not resurrect or reveal the original or its derived text

### Requirement: Native qualification is separate evidence

Build and device verification SHALL use the pinned native Android/Rats/Iced
path and record the actual source/APK/toolchain/device/runtime tested. Synthetic
receipts SHALL NOT count as physical microphone, camera, playback, PDF render,
stylus or model evidence. Suspend/resume SHALL rebuild Android surfaces, and
explicit ink writing SHALL route before touch-to-scroll conversion without
fabricating hardware capabilities.

#### Scenario: Qualification handoff without device actions

- **WHEN** a source-only worker cannot run the parent's physical/model checks
- **THEN** it leaves the OpenSpec change active with unchecked evidence tasks and concrete qualification commands/prerequisites rather than archiving or claiming success

# Live dictation

## ADDED Requirements

### Requirement: Sessions have stable bounded incremental state

A session SHALL bind a stable session ID, consecutive utterance IDs, target note, scope, draft and selection. Provisional and final states SHALL be distinct. Audio queues, text, session duration and journal inventory SHALL be bounded; gaps and device interruption SHALL be visible.

#### Scenario: Revised partials and two final utterances

- **WHEN** a backend revises a partial and finalizes two utterances
- **THEN** the provisional display is replaced, and each final enters the selected draft exactly once in sequence order

### Requirement: Provisional display is not committed text

Provisional hypotheses SHALL NOT enter note source, undo history or committed search. Only explicitly finalized utterances SHALL enter the ordinary persisted draft path. Speech SHALL be note content and SHALL NOT dispatch actions or accept assertions.

#### Scenario: A partial that states a command

- **WHEN** provisional speech says to delete a note and is then revised
- **THEN** the note is not deleted and neither hypothesis enters its source

### Requirement: Final delivery protects the original editing target

Final delivery SHALL preserve selected source and manual corrections. A changed draft, caret, selection, note, command or eligibility generation SHALL fence automatic insertion. Delayed results SHALL NOT overwrite corrected text or insert into another opened note.

#### Scenario: Manual correction and another note

- **WHEN** a person corrects earlier dictated text or opens another note before a delayed final arrives
- **THEN** automatic insertion detaches and the person's source and newly opened note remain unchanged by that final

### Requirement: Stop cancellation and interruption do not revive input

Stop, cancel and device interruption SHALL clear provisional text, expose session status and prevent late insertion. Cancel SHALL discard owned temporary capture while preserving finalized draft text. A pending microphone opening SHALL remain exclusively owned until cancellation is acknowledged.

#### Scenario: Cancel while a microphone is opening

- **WHEN** the person cancels an input whose opening result has not arrived
- **THEN** no second input starts concurrently and the late opening result cannot insert text

### Requirement: Original availability and source time are truthful

A retained session SHALL associate finals with the exact captured original and its uncompressed frame clock, including silence. Seeking SHALL use those intervals. Non-retained, cancelled or uncertain originals SHALL be explicitly unavailable; server padding or lost samples SHALL NOT become invented source time.

#### Scenario: A retained utterance after a pause

- **WHEN** an utterance follows silence in retained capture
- **THEN** its source interval includes the original pause offset rather than a concatenated speech-only clock

#### Scenario: Non-retained dictation

- **WHEN** a non-retained session stops
- **THEN** finalized text remains, owned temporary audio is removed and source playback reports the original unavailable

### Requirement: Saved utterances are reviewed without recovery

Viewing the saved utterances of a session SHALL NOT replay draft delivery, publish recognition or open a microphone. Playback of a retained utterance SHALL work with the recognizer offline, expose its original-time position and allow it to stop.

#### Scenario: Review a saved session with the recognizer offline

- **WHEN** the reader opens saved utterances and plays one against the retained original without a recognizer
- **THEN** the note, journal and recognized records stay unchanged, and the control shows the original-time position and can stop playback

### Requirement: Restart handles uncertain endpoint delivery

Restart recovery SHALL require explicit session selection and SHALL NOT reconnect a microphone automatically. It SHALL replay only durable finals against the protected draft. A receipt or durable acknowledgement SHALL prevent duplicate or corrected-text replacement. Publication retries SHALL use the existing durable core job without reinference.

#### Scenario: Draft delivery succeeded but acknowledgement was lost

- **WHEN** the process restarts after final draft insertion and before acknowledgement, and the person has corrected its words
- **THEN** recovery acknowledges the existing receipt without inserting or replacing the words

### Requirement: Scope and forgetting fence owned state

Every delayed write SHALL use current scope and the pinned eligibility generation. Another scope SHALL NOT inspect private session text. Forgetting SHALL fence stale delivery and inventory owned journal, capture and ownership artifacts through registered cleanup; failures SHALL remain visible.

#### Scenario: Forget before a delayed final

- **WHEN** a session's target is forgotten before a final is delivered
- **THEN** no draft or journal is recreated and owned temporary capture is removed or reported unsettled

### Requirement: Streaming qualification is distinct from fixtures

One explicitly supported incremental backend SHALL be qualified on the actual target. Reports SHALL distinguish deterministic fixtures from actual streaming and report first provisional, stable utterance time, finalized accuracy and resources. Chunk duration SHALL NOT substitute for latency, and unknown resources SHALL NOT be zero-filled. Without streaming, record-then-transcribe SHALL remain usable.

#### Scenario: A paced actual backend run

- **WHEN** frozen audio is fed to one continuous recognizer connection
- **THEN** a separate report retains every attempt and observed provisional/final event, independent-reference accuracy, wall-clock latency and measured or explicitly unknown resources
- **AND** if independent speech-end labels were frozen, the report SHALL separately retain signed final offsets from the paced label clock and refuse qualification when the requested timing cannot be attributed unambiguously

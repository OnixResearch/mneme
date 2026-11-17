# voice-notes Specification

## Purpose
Voice notes put spoken audio into the vault. An imported file or a desktop recording is kept as an exact original with its note before anything is recognized, and a recording interrupted by the program stopping can be recovered. A configured local whisper.cpp recognizer transcribes it later through durable recognition jobs whose identity records the model, runtime and settings, with every passage located on the original. Silence, failure and malformed input make no transcript, corrections survive reprocessing, and speech stays text that is never acted on.

## Requirements

### Requirement: Audio originals are admitted only when they decode within bounds

The CLI and the desktop SHALL import WAV, FLAC, MP3 and Ogg Vorbis files as audio originals. An original SHALL decode completely within 256 MiB, four hours and eight channels, and its extent SHALL be its decoded duration in milliseconds. Anything else SHALL be refused with its reason before anything is committed.

#### Scenario: A malformed file

- **WHEN** a file that claims to be WAV does not decode
- **THEN** the import is refused and no original or note is committed

### Requirement: An import retains the original before any transcription

An import SHALL commit the original's exact bytes, recorded as imported, and a note that embeds it, before and independently of any transcription, also while a transcription commits. A note SHALL take its title or the first free numbered variant of it, chosen before the original is committed. An admitted original SHALL be playable and transcribable.

#### Scenario: An imported memo

- **WHEN** a WAV memo is imported
- **THEN** the original's bytes are retained exactly with its decoded extent, its note embeds it, it has no recognized text, and no transcription is queued

#### Scenario: Two memos with one title

- **WHEN** a second memo is imported with the title of an existing note
- **THEN** it becomes a separate note titled with the next free number

### Requirement: The desktop records voice notes

The desktop SHALL record the default audio input into a 16-bit PCM WAV file that is written as it is made, asking the input for one channel at 16 kHz and keeping the input's own configuration when it supports neither. Stopping SHALL commit the recording as a captured original with a note titled with the local date and time, and remove the file, without waiting on the interface. Voice notes SHALL be reachable with no note open.

#### Scenario: Recording a memo

- **WHEN** the reader records a memo and stops
- **THEN** a note titled with the date and time embeds the recorded original, which is retained before any transcription

### Requirement: Interrupted recordings are recovered or discarded

A recording file left behind when the program stopped, or not committed, SHALL be offered for recovery and confirmed discard. Recovery SHALL commit its whole frames under a header that counts them and SHALL say the last moments may be missing; a file without a whole frame SHALL NOT be committed. An input that stops answering, or cannot open, SHALL be reported.

#### Scenario: The program stops while recording

- **WHEN** the program stops during a recording and starts again
- **THEN** the recording is listed with Recover and Discard, and recovering it commits the frames that were written

### Requirement: Transcription waits for a configured recognizer

A recognizer SHALL be configured by an optional `recognizer.json` naming whisper.cpp, a ggml model, a Silero VAD model, the language, a vocabulary prompt, threads and the unit length. Without it, capture SHALL work and an original SHALL wait untranscribed; an unusable configuration SHALL be reported with its reason.

#### Scenario: Capture first, transcription later

- **WHEN** a memo is imported with no recognizer configured, and a recognizer is configured later
- **THEN** the memo is not found by its words until it is transcribed, and then it is

### Requirement: A transcription job is identified by its recognizer definition

The recognizer definition SHALL record the model, runtime and worker by the SHA-256 of their files, the adapter, the preprocessing and the configuration. A job's identity SHALL digest the definition and the plan, so any change is a new job whose text sits beside the earlier text. Jobs SHALL run as one actor, so the CLI and the desktop continue each other's jobs.

#### Scenario: Another configuration

- **WHEN** a transcribed memo is transcribed again with another prompt
- **THEN** a new job runs and publishes new text, and the earlier text remains

### Requirement: Transcripts are located on the original whatever the chunking

A transcription SHALL run as a durable job over units that end in pauses: about every configured length, in the nearest pause up to half a unit away, else at the quietest moment within a second. A unit SHALL be transcribed by speech region, each word located by its region's offset, so no word is heard by two units. Passages SHALL end at a sentence end, a region's end or 15 s. A unit that ends retryably SHALL be retried by a later run.

#### Scenario: A word across a unit's length

- **WHEN** a memo longer than one unit has a word across the point where the unit's length would end it
- **THEN** the unit ends in the pause before the word, every word is published once and in order, and every passage plays its interval on the original

#### Scenario: A unit that fails once

- **WHEN** the recognizer fails on a unit and the transcription runs again
- **THEN** the job completes and the retried unit's passages are located like the others

### Requirement: Silence, noise, failure and malformed input make no transcript

Speech SHALL be found by VAD first: a unit without speech SHALL NOT reach the recognizer, SHALL publish no text and SHALL be shown as having no speech. A recognizer that fails SHALL leave the job failed with no text and with its reason. Non-speech markers and words the recognizer could not place on the audio SHALL NOT be published.

#### Scenario: Silence

- **WHEN** a silent memo is transcribed
- **THEN** no transcript exists and the memo is not found by any word

#### Scenario: A failing recognizer

- **WHEN** the recognizer fails on every attempt
- **THEN** the job is failed with the recognizer's reason, and the memo has no recognized text

### Requirement: Corrections survive reprocessing, late results and restart

Transcripts SHALL be corrected, compared and chosen through recognized text review. A correction SHALL stay selected when the original is transcribed again with another configuration, when a later result arrives and after the program restarts; text the correction does not cover SHALL show the newest result.

#### Scenario: Reprocessing a corrected memo

- **WHEN** a passage is corrected, the memo is transcribed again with another configuration, and the vault is opened afresh
- **THEN** the corrected wording is searched for that part and the new result is searched for the part not corrected

### Requirement: Stopping, forgetting and scope leave capture and jobs truthful

A transcription stopped before any unit ran SHALL leave its job queued with nothing published; one stopped while a unit ran SHALL be reported as stopped and SHALL continue later from where it stopped. A forgotten original SHALL NOT be transcribed. An original outside the vault's scope SHALL be refused.

#### Scenario: Stopping and continuing

- **WHEN** a transcription is stopped while recognizing and then continued
- **THEN** it is reported as stopped with nothing published, and continuing completes it

#### Scenario: A forgotten original

- **WHEN** an original is forgotten and then transcribed
- **THEN** nothing is published for it and its words are not found

### Requirement: Speech is text, never an action

Vocabulary and language hints SHALL be part of the recognizer definition. Recognized speech SHALL be stored and shown as machine text only: it SHALL NOT commit claims or run commands.

#### Scenario: A memo that states an instruction

- **WHEN** a transcribed memo says to delete a note
- **THEN** the words are text in the memo's transcript and nothing is deleted

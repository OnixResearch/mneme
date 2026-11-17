# Record, import and transcribe voice notes

## Why

Recognized text review made a note's audio searchable, playable and
correctable, but nothing put audio into a vault or transcribed it: a voice memo
could not be recorded or imported, and no recognizer produced the text the
review shows ([#51](https://github.com/OnixResearch/mneme/issues/51)). The
engine's durable recognition jobs
([mneme-core #4](https://github.com/OnixResearch/mneme-core/issues/4)) run a
worker per unit of a capture and publish its answers with their locations;
they need an adapter, a worker and a surface.

## What Changes

- **Intake.** WAV, FLAC, MP3 and Ogg Vorbis files are imported from the CLI
  (`mneme audio import`) and the desktop as an audio original with a note
  that embeds it. An original must decode completely within 256 MiB, four
  hours and eight channels; its extent is the decoded duration. The original
  is committed before any transcription, and a note takes the first free
  numbered variant of its title.
- **Recording.** The desktop records the default input into a WAV file that
  is written as it is made, asking for mono at 16 kHz. **Stop** commits it as
  a captured original with a note titled with the local date and time. A
  recording left behind when the program stopped is offered for recovery,
  which commits its whole frames, or discard.
- **Recognizer.** An optional `recognizer.json` names whisper.cpp, a ggml
  model, a Silero VAD model, the language, a vocabulary prompt, threads and
  the unit length. Without it, capture works and transcription
  waits. The recognizer definition records the model, runtime, adapter,
  preprocessing and configuration with file digests; the job's identity is a
  digest of the definition. `packages.voice-recognizer` builds a pinned
  configuration.
- **Plan.** A capture's units end in pauses: about every unit length, in
  the nearest pause up to half a unit away, so no word is heard by two
  units.
- **Worker.** `mneme audio whisper` answers one unit: it decodes exactly
  the unit, finds its speech with whisper.cpp's Silero VAD tool, transcribes
  each speech region with word timestamps in one `whisper-cli` call, places
  each word by its region's offset, and groups words into passages located
  on the original.
- **Transcription.** `mneme audio transcribe` and the desktop run the
  original's recognition job in the background, retry units that ended
  retryably, show progress and stop or continue it; `mneme audio status`
  reports it, and `mneme audio transcript` prints the selected passages.
  Both front ends run a capture's job as one actor. Results are recognized
  text: searched, played, corrected and compared through recognized text
  review.

## Capabilities

### New Capabilities

- `voice-notes`: record and import audio as notes, transcribe it with a
  configured local recognizer, and keep capture, jobs and corrections
  truthful.

### Modified Capabilities

None.

## Impact

- **Desktop:**
  - `model::audio`: decoding bounds, format detection, recording and
    recovery; `model::media::intake`: importing audio with a free title;
  - `notes::workers::recognizer`: the configuration, the recognizer
    definition, jobs and status;
  - the Media tab's **New voice note** section and each audio original's
    transcription status.
  - Recording links rodio's `recording` feature on non-Android targets.
- **CLI:** `mneme audio import | transcribe | status | whisper`. The CLI now
  depends on the desktop library for intake and the recognizer.
- **Evaluation:** the `ui/voice-notes` acceptance suite with six cases, run
  against a stand-in whisper-cli through the real worker.
- **Packaging:** `packages.voice-recognizer`, outside the default package.
- **Engine pin:** consumes mneme-core `98d533c`, which adds audio units
  planned at given ends and quotes a failed worker's last diagnostic line.
- **Not in this change:** live dictation, speaker separation, per-word
  highlighting, input-device choice and accelerated backends.

## Dependencies

- [add-recognized-text-review](../2026-11-17-add-recognized-text-review/proposal.md)
  supplies the media references, search passages, playback and corrections
  that transcripts use.
- [add-memory-consolidation](../2026-11-11-add-memory-consolidation/proposal.md)
  supplies the consolidation engine whose durable recognition jobs run the
  worker.
- [add-evidence-memory](../2026-11-10-add-evidence-memory/proposal.md)
  supplies the captured and imported sources that hold the originals.
- [add-retention-and-retraction](../2026-11-10-add-retention-and-retraction/proposal.md)
  supplies forgetting, which suppresses an original's units.
- [add-notes-vault](../2026-11-11-add-notes-vault/proposal.md) supplies the
  notes that embed the originals.
- [add-workspace-ui](../2026-11-11-add-workspace-ui/proposal.md) supplies the
  desktop's context tabs and background tasks.

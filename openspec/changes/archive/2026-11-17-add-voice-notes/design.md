# Design: add-voice-notes

## Context

The engine owns recognition: a recognition job plans a capture as units, runs
a worker process per unit through the bounded inference supervisor (cleared
environment, working directory `/`, the process group killed on cancellation
or timeout), publishes each answer as a recognition run covering its unit,
and reports the job as queued, complete, partial, failed or cancelled. An
empty answer publishes no run. Recognized text review already reads the
selected text of each part of a capture and searches, plays and corrects it.
What is missing is getting audio in, a worker, a recognizer configuration and
a surface that drives jobs.

## Goals and non-goals

- Import and record audio as retained originals before any recognition, with
  declared bounds and clear refusals.
- Transcribe with a local, pinned whisper.cpp through the engine's jobs, so
  publication, retries, cancellation, forgetting and scope follow the core
  rules.
- Keep every result machine text that recognized text review shows,
  searches and corrects; never act on speech.
- Non-goals: live dictation, speaker separation, per-word highlighting,
  device selection, accelerated backends.

## Decisions

### The worker is a CLI subcommand that drives whisper-cli

The engine runs workers as executables with a header line and the capture on
stdin and a bounded answer on stdout. `mneme audio whisper` is that worker:
it decodes the capture with the same decoder as intake, mixes the unit to
16-bit mono at the original's rate, and writes each speech region as a WAV
file for `whisper-cli`, which resamples to 16 kHz. Rust keeps the protocol, the
time mapping and the grouping; whisper.cpp stays an external pinned
executable rather than a linked library, so a crash, a hang or a model that
exhausts memory ends one unit's process.

### Units end in pauses, and each is transcribed by speech region

An earlier design cut fixed-length units and gave each worker a margin of
audio on either side, keeping the words whose middles fell in the unit. With
real whisper that loses and repeats words: whisper times the same word
differently in two overlapping slices, and finishes a phrase past the end of
its audio. So the plan, not the worker, decides where units meet, and no
audio is heard by two units.

- **Pauses.** The planner decodes the original once into 10 ms loudness
  frames. About every unit length it places the end in the nearest 150 ms
  pause up to half a unit away: a stretch at most 6 dB above the recording's
  noise floor and 17 dB below its speech. Without a pause the end goes to the
  quietest 150 ms within a second. The engine's `UnitPlan::AudioSpans`
  (mneme-core `98d533c`) takes the ends, so the plan is part of the job.
- **Regions.** The worker decodes exactly its unit and finds its speech with
  whisper.cpp's `whisper-vad-speech-segments` (Silero). Speech closer than a
  second joins one region while the joined region stays within 28 s, which
  whisper decodes at once, and a single longer stretch is a region of its
  own; whisper's own `--vad` is not used, since its remapping placed
  words after a pause in the silence before it. All regions go to one
  `whisper-cli` call, and each word is placed by its region's offset.
- **Silence and invention.** A unit without speech never reaches whisper. A
  passage of several words reported in under 50 ms each, which whisper
  produces for words it could not place on the audio, is not published.

Passages end at a sentence end, a region's end or after 15 s.

### The job identity is the whole recognizer definition and plan

The definition names the model, `whisper-cli`, `whisper-vad-speech-segments`
and the `mneme` worker by SHA-256 of their files, the adapter by the
worker's version and rules, the preprocessing (decoding, the VAD model's
digest and settings, resampling) and the configuration (language, prompt,
threads, unit length, timestamp mode). The job id digests it with the plan's
unit ends, so any change transcribes again as a new job whose text sits
beside the earlier one, and the selection rules decide what is shown: a
correction stays selected. Jobs run as one actor, `mneme-voice-notes`, so
the CLI and the desktop name the same job for a capture and continue each
other's. The desktop reads the identities afresh for every run, so a model
replaced at the same path is published under its own digest.

### Capture is independent of recognition

Intake decodes the whole original to admit it (complete decode, 256 MiB,
four hours, eight channels) and commits it with its decoded extent before
anything is recognized. The original commits at whatever revision is
current and its note retries on a stale base, so an import succeeds while a
transcription commits. The note's title is chosen first, as the first free
numbered variant, so a refused title never leaves an original without its
note; recordings are titled to the minute, so two in a minute are two notes.
With no `recognizer.json` the original simply waits; with an unusable one the
reason is shown.

### Recording is written as it is made

The recorder asks the input for mono at 16 kHz, then 48 or 44.1 kHz, keeping
the input's own configuration when it supports none: speech needs one
channel, 16 kHz is the recognizer's rate, and 16-bit mono at 16 kHz keeps an
hour to 115 MB, inside the import bound. Samples are written to a WAV file
under the state directory a chunk at a time, with sizes zero in the header
until **Stop** finishes it. A file found there at startup is offered for
recovery: its header is rewritten to count its whole frames and it is
committed, with a notice that the last moments may be missing. An input that
cannot open reports the audio stack's whole cause chain. The input thread
only drains the input into a queue of about a minute, which a writer thread
empties, so a slow disk never stops it and any samples the queue could not
take are reported. Stop waits for the recording off the interface's thread,
for at most 3 s; an input that stopped answering is finished from what was
written, as a recovery is. A recording that was not committed is offered for
recovery at once, and discarding one is confirmed.

### The desktop drives jobs in the background

Each audio original in the Media tab shows its job's state, read for each
original separately. **Transcribe**, **Retry** and **Continue** first prepare
the job in the background (identities and plan), then run it on a background
task with an invocation control that **Stop** cancels; while it runs, the tab
reads that job's progress every half second. Plans are kept per original, so
reading where transcriptions stand decodes each original once. A finished run re-reads the note's media
and the note list, so the transcript is searched. An imported or recorded
note is opened before the list is re-read, as a created note is.

### Packaging keeps models out of the default package

`packages.voice-recognizer` is a `recognizer.json` naming whisper.cpp from
the flake's nixpkgs and models fetched by hash, to copy into the
configuration directory. The default package stays free of 149 MB of models
and works without them.

## Risks and trade-offs

- Whisper's word timestamps are experimental in whisper.cpp; passage times
  are as good as they are (about a tenth of a second in qualification).
- A unit that must end inside speech, with no pause within half a unit, can
  still repeat or lose words at that cut.
- A stretch whisper could not place is dropped, which can lose a few real
  words where it invented the rest.
- Identifiers are misheard; the prompt helps without making them reliable,
  and corrections remain the remedy.
- The model is loaded once per unit, which costs about half a second per
  unit with `base.en`; long units amortize it.
- An unpaced input device can overrun the recorder's buffer and lose samples;
  real devices are paced.

## Verification

- Unit tests of the planner, the worker's regions, word placement and
  grouping, the configuration bounds, the job's identity, recovery and
  format detection, and the engine's span plans and worker diagnostics.
- The `ui/voice-notes` acceptance suite drives the real worker against
  stand-ins for whisper.cpp's tools that hear tone bursts as words, so a
  unit that lost or repeated audio would lose or repeat words: retention
  before transcription, later transcription, a word across a unit's length
  with a retry, silence, failure and malformed input, corrections across
  reprocessing and a new session, and cancellation, forgetting and scope.
- Real-model qualification and native desktop runs are recorded in
  [voice notes](../../../../docs/voice-notes.md#qualification).

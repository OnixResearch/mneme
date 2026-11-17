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
it decodes the capture with the same decoder as intake, writes the unit's
slice as a 16-bit WAV at the original's rate and channels, and pipes it to
`whisper-cli`, which resamples to 16 kHz mono. Rust keeps the protocol, the
time mapping and the grouping; whisper.cpp stays an external pinned
executable rather than a linked library, so a crash, a hang or a model that
exhausts memory ends one unit's process.

### Margins and word timestamps place every word once

A unit is cut with 1 s margins so words at its edges are heard whole. Whisper
runs with word timestamps (`--max-len 1 --split-on-word`); a word belongs to
the unit its middle falls in, so a margin word is published by exactly one
unit. Word times are shifted by the slice's start, giving locations on the
original whatever the chunking. Passages end at a sentence end, a pause over
1 s or 15 s, so a search hit plays a phrase rather than a whole unit.
Bracketed non-speech markers are dropped; a unit with no words publishes no
run, which the engine records as published with no text.

VAD runs on the slice. Combining whisper's offset option with VAD produced
hallucinated text in qualification, so slicing is done before whisper rather
than with its offset.

### The job identity is the whole recognizer definition

The definition names the model and runtime by SHA-256 of their files, the
adapter by the worker's version and its word and passage rules, the
preprocessing (slicing, resampling, the VAD model's digest) and the
configuration (language, prompt, threads, unit length, timestamp mode). The
job id is a digest of it, so any change transcribes again as a new job whose
text sits beside the earlier one, and the selection rules decide what is
shown: a correction stays selected. The desktop computes the file digests in
the background once per vault.

### Capture is independent of recognition

Intake decodes the whole original to admit it (complete decode, 256 MiB,
four hours, eight channels) and commits it with its decoded extent before
anything is recognized. The note's title is chosen first, as the first free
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
cannot open reports the audio stack's whole cause chain.

### The desktop drives jobs in the background

Each audio original in the Media tab shows its job's state. **Transcribe**,
**Retry** and **Continue** run the job on a background task with an
invocation control that **Stop** cancels; while it runs, the tab reads the
job's progress every half second. A finished run re-reads the note's media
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
- Identifiers are misheard; the prompt helps without making them reliable,
  and corrections remain the remedy.
- The model is loaded once per unit: in qualification three 5 s units took
  1,929 ms of worker time against 739 ms for one 30 s unit with `base.en`,
  about 0.6 s per added unit. Long units amortize it.
- An unpaced input device can overrun the recorder's buffer and lose samples;
  real devices are paced.

## Verification

- Unit tests of the worker's slicing, timing, word assignment and grouping,
  the configuration bounds, the unit plan, recovery and format detection.
- The `ui/voice-notes` acceptance suite drives the real worker against a
  stand-in whisper-cli: retention before transcription, later
  transcription, chunked passages with a retry, silence, failure and
  malformed input, corrections across reprocessing and a new session, and
  cancellation, forgetting and scope.
- Real-model qualification and native desktop runs are recorded in
  [voice notes](../../../../docs/voice-notes.md#qualification).

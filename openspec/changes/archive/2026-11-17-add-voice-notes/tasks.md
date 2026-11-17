# Tasks: add-voice-notes

## 1. Intake and recording

- [x] 1.1 Detect WAV, FLAC, MP3 and Ogg Vorbis by their leading bytes and admit an original only when it decodes completely within 256 MiB, four hours and eight channels, with its decoded extent. Verify with the format test and the `ui/voice-notes` cases for retention and malformed input.
- [x] 1.2 Import audio from the CLI and the desktop as an original with a note that embeds it, committed before any transcription, under the first free numbered variant of its title. Verify with the suite's retention case, which imports two memos with one title.
- [x] 1.3 Record the default input into a WAV file written as it is made, asking for mono at 16 kHz, and commit it on Stop as a captured original with a dated note. Verify on the running desktop through a private PipeWire source: a 14 s recording held 14.08 s of 16 kHz mono and was committed as a note.
- [x] 1.4 Offer a recording left behind for recovery or discard, commit its whole frames, and report an input that cannot open with its causes. Verify with the recovery tests and on the running desktop, where a recording interrupted by SIGKILL was recovered and transcribed.

## 2. Recognizer and worker

- [x] 2.1 Read `recognizer.json` with bounded settings and absolute paths, and build the recognizer definition with the files' SHA-256 digests. Verify with the configuration test and the suite's later-transcription case.
- [x] 2.2 Answer one unit in `mneme audio whisper`: decode exactly the unit, find its speech regions with `whisper-vad-speech-segments`, transcribe them in one `whisper-cli` call, place each word by its region's offset, group passages, and drop non-speech markers and words whisper could not place. Verify with the worker's unit tests and the suite's chunking case.
- [x] 2.3 Plan the original as units that end in pauses, through mneme-core `98d533c`'s span plans, and run, retry, stop and continue its job as one actor from either front end. Verify with the planner's tests and the suite's chunking, silence and cancellation cases.
- [x] 2.4 Qualify a pinned real model: base.en with Silero VAD on whisper.cpp 1.8.4's CPU backend, on natural speech at 16 and 48 kHz, stereo, at several unit lengths over 11 s and 66 s of speech, on noise and on technical vocabulary with and without a prompt. Record the results in `docs/voice-notes.md`.

## 3. Desktop surface

- [x] 3.1 Add **New voice note** to the Media tab with recording, import, recovery and discard, reachable with no note open, and open a new note before the note list is re-read. Verify on the running desktop.
- [x] 3.2 Show each audio original's transcription state with Transcribe, Stop, Retry and Continue, read progress while a job runs, and re-read the note's media and list when it finishes. Verify on the running desktop, where a recorded memo was transcribed, labelled with its model and found by search.

## 4. Acceptance, packaging and records

- [x] 4.1 Register the `ui/voice-notes` suite (six cases) for `voice-notes`, driving the real worker against stand-ins for whisper.cpp's tools that hear tone bursts (`mneme eval stand-in`), and move the recorded evaluation baselines to the new fixture manifest. Verify that strict acceptance passes, and that the chunking case fails when a unit hears the wrong audio or units end at fixed lengths.
- [x] 4.2 Add `packages.voice-recognizer`, a pinned `recognizer.json` with whisper.cpp from the flake's nixpkgs and models fetched by hash. Verify by building it and transcribing with it.
- [x] 4.3 Document formats, limits, the recognizer, identities, measured results, licenses and known limitations; add the change to the plan, update the documents and archive it with its baseline.

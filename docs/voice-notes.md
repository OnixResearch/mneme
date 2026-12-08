# Voice notes

A voice note is a note that embeds an audio original. The original is kept
exactly as recorded or imported, before and regardless of any transcription.
Its transcript is recognized text in the sense of
[recognized text review](../openspec/specs/recognized-text-review/spec.md):
machine output that is searched as text, located on the original by time,
played a passage at a time and corrected in place. It is never accepted as a
claim and never acted on as a command.

The [design](../openspec/changes/archive/2026-11-17-add-voice-notes/design.md)
and [baseline](../openspec/specs/voice-notes/spec.md) give the rules; this page
gives the formats, the limits, the recognizer and what was measured.

## Making a voice note

The desktop's **Media** tab (Alt+7) starts with **New voice note**, shown
whether or not a note is open:

- **Record voice note** records the default audio input. The button shows the
  elapsed time; **Stop recording** commits the recording as a captured
  original and opens a new note titled with the local date and time, such as
  `Voice note 2026-11-17 05:13`. A second note in the same minute is titled
  `… 2`.
- **Import audio** takes the path of a WAV, FLAC, MP3 or Ogg Vorbis file and
  commits it as an imported original with a note titled after the file.
- A recording is written to a file as it is made, 4,096 samples (a quarter
  second at 16 kHz) at a time, under `$XDG_STATE_HOME/mneme/recordings/<vault>/` (or
  `~/.local/state/…`). If the program stops while recording, the next start
  lists the recording with **Recover**, which commits what was written and
  says that the last moments may be missing, and **Discard**.

The CLI imports, transcribes and prints transcripts the same way:

```bash
mneme audio import <workspace> memo.flac --scope user:default --title "Standup"
mneme audio transcribe <workspace> mneme-audio:SOURCE/REVISION --scope user:default
mneme audio status <workspace> mneme-audio:SOURCE/REVISION --scope user:default
mneme audio transcript <workspace> mneme-audio:SOURCE/REVISION --scope user:default
```

`transcript` prints each selected passage with its interval in seconds and
whether a person corrected it. The CLI and the desktop run a capture's
transcription as the same job: either can continue what the other started.

## Formats and limits

| Bound | Value |
| --- | --- |
| Formats | WAV (PCM), FLAC, MP3, Ogg Vorbis, told apart by their leading bytes |
| Original size | 256 MiB, checked on the file's length before it is read; an admitted original is played and planned whole in memory |
| Duration | 4 hours, measured by decoding the whole original |
| Channels | at most 8 |
| Recording format | 16-bit PCM WAV; the input is asked for mono at 16 kHz, then 48 or 44.1 kHz, and its own configuration is kept when it supports none (16 kHz mono is 115 MB an hour) |
| Recording stop | Stop never waits on the interface; an input that stops answering is finished from what was written after 3 s |
| Saving during a transcription | An original and its note keep trying for up to two minutes while a transcription commits; a recording still not saved then is offered for recovery |

An original that does not decode completely, or exceeds a bound, is refused
before anything is committed, with the reason. Every original's extent is its
decoded duration in milliseconds.

## The recognizer

Transcription needs a recognizer configuration, `recognizer.json` in Mneme's
configuration directory (`$XDG_CONFIG_HOME/mneme/`, else `~/.config/mneme/`),
and whisper.cpp's `whisper-vad-speech-segments` beside its `whisper-cli`
(whisper.cpp 1.8 installs both).
Without it, recording and importing work and each original says "Not
transcribed. Configure a recognizer in recognizer.json to transcribe it.";
it is transcribed whenever one is configured.

The flake builds a pinned configuration: whisper.cpp from the flake's nixpkgs
and the models fetched by hash.

```bash
nix build .#voice-recognizer
mkdir -p ~/.config/mneme && cp result/recognizer.json ~/.config/mneme/
```

| Key | Meaning | Default and bounds |
| --- | --- | --- |
| `whisper-cli` | absolute path of whisper.cpp's `whisper-cli` | required |
| `model` | absolute path of a ggml Whisper model | required |
| `vad-model` | absolute path of a Silero VAD model (ggml), which finds speech | required |
| `language` | the spoken language | `en` |
| `prompt` | words to expect, passed as whisper's initial prompt | none |
| `threads` | whisper's threads | 4, at most 64 |
| `chunk-seconds` | seconds of audio per unit | 30, from 5 to 600 |
| `worker` | the `mneme` executable that runs the worker | the one beside the running program |

The file is read once when the desktop opens a vault, and is at most 64 KiB;
unknown keys are refused.

## How a transcription runs

A transcription is a durable recognition job in the engine
([mneme-core #4](https://github.com/OnixResearch/mneme-core/issues/4)). The
original is planned into units, each unit runs once in a `mneme audio
whisper` worker process with a cleared environment, and each answer is
published as a recognition run covering its unit. A run that stops, fails or
times out leaves its unit to the next run; units are retried up to three
times, each worker may run 15 minutes and answer 4 MiB, and a failed unit
says why with its recognizer's last diagnostic line.

- **Units end in pauses.** About every `chunk-seconds`, the unit ends in
  the pause nearest that point, up to half a unit away: a 150 ms stretch at
  least 17 dB quieter than the recording's speech. Without a pause the end
  is placed at the quietest 150 ms within a second. A unit cut inside a
  phrase makes whisper finish the phrase on both sides of the cut, so units
  run from about half to one and a half times `chunk-seconds`, never
  shorter than a second.
- **Speech, not silence.** The worker decodes exactly its unit, mixed to
  16-bit mono at the original's rate, and finds its speech with Silero VAD.
  Speech separated by less than a second joins one region, widened by
  200 ms, while the joined region stays within 28 s, which whisper decodes
  at once; a single longer stretch of speech is a region of its own.
  A unit without speech never reaches the recognizer and publishes no text,
  so silence and noise cannot become a transcript.
  The unit's audio and whisper's output stay in a private directory of the
  temporary directory, `mneme-whisper-unit-…`, removed with the unit; one a
  worker killed mid-unit left behind is removed by the same user's next
  worker after an hour, and nothing else is swept.
- **Words where they were said.** All of a unit's regions go to one
  `whisper-cli` call, which resamples each to 16 kHz and reports word
  timestamps (`--max-len 1 --split-on-word`). Each word is placed on the
  original by its region's offset and kept within its region; several words
  reported in less than 50 ms each were not placed on the audio and are not
  published.
- **Passages.** Words are grouped into passages that end at a sentence end,
  a region's end or after 15 s, each located from its first word's start to
  its last word's end. Bracketed markers such as `[BLANK_AUDIO]` and
  one-word parentheses such as `(music)` are dropped; longer parentheses are
  speech. Locations name channel 0, the mix of every channel.

The desktop shows each original's state: not transcribed, transcribing (with
**Stop**), transcribed, no speech recognized, stopped (with **Continue**),
failed (with the reason and **Retry**), or transcribed with an earlier
recognizer (with **Transcribe again**) once the recognizer changed. A stopped job continues where it
stopped; a job that ran no unit stays queued. Plans are kept per original,
so the tab decodes each original once.

### Identity

A job's identity is a digest of its whole recognizer definition, so changing
any part of it transcribes again as a new job whose result sits beside the
earlier one. The definition records:

- **model:** `whisper.cpp ggml model <file> sha256:<digest of the file>`;
- **runtime:** the digests and paths of `whisper-cli` and
  `whisper-vad-speech-segments`;
- **adapter:** the worker's version, its rules and the `mneme` worker's
  digest;
- **preprocessing:** the decoding, the speech regions with the VAD model's
  digest and settings, and the resampling;
- **configuration:** language, prompt, threads, unit length and the
  timestamp mode;
- **plan:** where each unit ends.

Jobs run as one actor, `mneme-voice-notes`, whichever front end starts
them. The identities are read afresh for every run, so a model replaced at
the same path is published under its own digest.

The Media tab labels a transcript with its model and the first twelve digits
of the model's digest.

## Corrections, reprocessing and removal

Transcripts are corrected and compared like any recognized text. A correction
stays selected through reprocessing, a later result and a restart; a new
result is listed as an alternative and chosen only on request. Stopping a
transcription leaves its job truthful: stopped before a unit ran, it is
queued with nothing published; stopped during a unit, it is stopped and
continues later. A forgotten original is not transcribed, and an original in
another scope is refused.

## Speaker diarization and meeting-memory proposals

Once an audio original has timed recognized passages, the Media tab offers an
opt-in local speaker diarization stage (**Diarize speakers**) with zero external
dependencies:

- **Deterministic local acoustic clustering.** Each timed segment's exact PCM
  interval is analyzed in 20 ms Hann windows (10 ms hop) to compute a bounded
  12-dimensional voiceprint (weighted log fundamental frequency `F0`, pitch
  spread, zero-crossing rate, spectral centroid, 85% spectral rolloff, voicing
  strength, and 6 relative formant-band log energies). Segments are clustered by
  cosine similarity with deterministic prototype seeding and bounded centroid
  refinement, then canonically labeled in chronological order of first
  appearance (`Speaker 1`, `Speaker 2`, …).
- **Durable derived metadata.** Diarization clusters and turns are stored as a
  derived source revision (`Acquisition::Derived`, `derived-from` pinned to the
  exact audio capture revision) with every turn pinned to its exact
  `(audio_source_revision, start_tick, end_tick, time_base, channel)` interval.
  Raw audio bytes and the immutable machine transcript/diarization are never
  overwritten.
- **Speaker-to-Entity binding and in-place correction.** Each speaker cluster
  can be bound to an in-scope Mneme `Entity` by canonical label, entity alias,
  note alias, or record id. Individual turns can be jumped to for exact-span
  playback (**▶ Play**), reassigned to another speaker in place, or corrected
  in place (creating a new `Acquisition::Corrected` transcript revision while
  retaining the machine original).
- **Meeting-memory proposal extraction.** **Extract proposals** scans completed
  diarized turns for structured action items (`meeting-action-item`), decisions
  (`meeting-decision`), and speaker-attributed claims (`meeting-claim`), and
  commits them into the workspace Inbox strictly as `Lifecycle::Proposed`
  assertions (never auto-promoted). Every proposed record cites an `Evidence`
  record pinned to the exact `(audio_source_revision, start_tick, end_tick)`
  audio span and linked to the speaker `Entity` (when bound), obeys scope
  isolation, and propagates forgetting barriers when either the voice note or
  the audio original is forgotten.

## Qualification

Measured on 2026-11-17 on an AMD Zen 4 workstation (32 hardware threads) with
whisper.cpp 1.8.4 from the flake's nixpkgs, CPU backend `libggml-cpu-zen4`
(AVX-512, OpenMP; no GPU backend in that build), 4 threads, model
`ggml-base.en.bin` (sha256 `a03779c8…6c6d002`) and Silero VAD
`ggml-silero-v5.1.2.bin` (sha256 `29940d98…`). Worker time is the job's
measured time; it includes loading the model once per unit. Each transcript
was compared word for word with the reference, ignoring case and
punctuation.

| Input | Unit length | Units | Worker time | Result |
| --- | --- | --- | --- | --- |
| JFK inaugural excerpt, 11.0 s, 16 kHz mono | 5 s | 0–5.00, 5.00–11.00 | 1,295 ms | exact |
| the same | 7 s | 0–7.63, 7.63–11.00 | 1,243 ms | exact |
| the same | 9 s | 0–8.12, 8.12–11.00 | 1,289 ms | exact |
| the same at 48 kHz stereo | 5 s | 0–5.00, 5.00–11.00 | 1,414 ms | exact |
| the excerpt six times, 66 s of continuous speech | 25 s | 0–25.00, 25.00–49.34, 49.34–66.00 | 3,876 ms | 131 of 132 words: "not" missed at 58.6 s, inside a unit |
| the same | 30 s | 0–30.00, 30.00–60.00, 60.00–66.00 | 4,298 ms | exact |
| the same | 35 s | 0–35.18, 35.18–66.00 | 3,646 ms | exact |
| white noise, 6 s | 30 s | one | 119 ms | no transcript |
| synthesized technical sentence, 10.6 s, 22.05 kHz | 30 s | one | 842 ms | "queries with Datalog" as "queering with A to log", "Octet lints guard" as "octet lint start"; "SQLite" and "whisper.cpp" right |
| the same with the prompt `Mneme, SQLite, Datalog, whisper.cpp, Octet, Rust.` | 30 s | one | 848 ms | "queries with Datalog" right; "lints guard" still as "Link, start" |
| a desktop recording of the excerpt through a private PipeWire source | 30 s | one | 0.9 s | the reference sentence at 0:02–0:12 of the recording |

Every unit end above lies in a pause, so no word was heard by two units or
by none. Before units were planned in pauses (cut at fixed lengths and
overlapped by a margin), the same 66 s lost or repeated words at every
boundary tried. The noise and technical rows were measured before that
change, with the same model, runtime and VAD.

whisper-cli alone on the 11 s excerpt took 0.68 s wall time with a peak
resident size of 282 MiB. Run alone on the technical sentence, it heard
"Mneme" as "The name" without the prompt and as "Mneem" with it.

## Licenses

whisper.cpp is MIT licensed. The Whisper model weights are released by OpenAI
under the MIT license; `ggml-base.en.bin` is their ggml conversion published
with whisper.cpp. Silero VAD is MIT licensed; `ggml-silero-v5.1.2.bin` is its
ggml conversion. The flake fetches the models from Hugging Face and checks
them against the pinned hashes.

## Known limitations

- **Identifiers.** Names, code identifiers and jargon are often misheard. A
  `prompt` listing them helps, as above, but does not make them reliable;
  correcting the passage is the remedy.
- **Language.** `ggml-base.en` recognizes English only. A multilingual model
  with another `language` is configured the same way; it was not qualified
  here.
- **Timing.** Passage times come from whisper's word timestamps within
  each speech region, which whisper.cpp documents as experimental; they are
  accurate to about a tenth of a second here.
- **Long speech without pauses.** A unit that must end inside speech, with
  no pause within half a unit, can repeat or lose words at that cut. Longer
  units make that rarer.
- **Words whisper could not place.** whisper occasionally reports a stretch
  of words at one instant, often a phrase it completed beyond what it heard.
  Such a stretch is not published, so a few real words may be missing where
  it happened; transcribing again with another unit length usually recovers
  them.
- **Not covered.** Live dictation while recording, overlapping cross-talk
  source separation, per-word highlighting during playback, and acceleration
  other than the CPU backend measured above.
- **Recording.** The default input is the system's; there is no device
  choice. A recording is held to the import bounds when it is committed.
- **Android.** Recording, import, transcription and playback are desktop
  and CLI features; the Android companion shows a voice note's audio
  reference as a label, without its transcript.

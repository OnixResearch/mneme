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

The CLI imports and transcribes the same way:

```bash
mneme audio import <workspace> memo.flac --scope user:default --title "Standup"
mneme audio transcribe <workspace> mneme-audio:SOURCE/REVISION --scope user:default
mneme audio status <workspace> mneme-audio:SOURCE/REVISION --scope user:default
```

## Formats and limits

| Bound | Value |
| --- | --- |
| Formats | WAV (PCM), FLAC, MP3, Ogg Vorbis, told apart by their leading bytes |
| Original size | 256 MiB, checked on the file's length before it is read |
| Duration | 4 hours, measured by decoding the whole original |
| Channels | at most 8 |
| Recording format | 16-bit PCM WAV; the input is asked for mono at 16 kHz, then 48 or 44.1 kHz, and its own configuration is kept when it supports none (16 kHz mono is 115 MB an hour) |

An original that does not decode completely, or exceeds a bound, is refused
before anything is committed, with the reason. Every original's extent is its
decoded duration in milliseconds.

## The recognizer

Transcription needs a recognizer configuration, `recognizer.json` in Mneme's
configuration directory (`$XDG_CONFIG_HOME/mneme/`, else `~/.config/mneme/`).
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
| `vad-model` | absolute path of a Silero VAD model (ggml) | none: every unit is transcribed whole |
| `language` | the spoken language | `en` |
| `prompt` | words to expect, passed as whisper's initial prompt | none |
| `threads` | whisper's threads | 4, at most 64 |
| `chunk-seconds` | seconds of audio per unit | 30, from 5 to 600 |
| `worker` | the `mneme` executable that runs the worker | the one beside the running program |

The file is read once when the desktop opens a vault, and is at most 64 KiB;
unknown keys are refused.

## How a transcription runs

A transcription is a durable recognition job in the engine
([mneme-core #4](https://github.com/OnixResearch/mneme-core/issues/4)): the
original is planned as units of `chunk-seconds`, each unit runs once in a
`mneme audio whisper` worker process with a cleared environment, and each
answer is published as a recognition run covering its unit. A run that
stops, fails or times out leaves its unit to the next run; units are retried
up to three times, each worker may run 15 minutes and answer 4 MiB.

- **Slicing.** The worker decodes the original and cuts each unit with
  1 s margins on both sides, as 16-bit WAV at the original's own rate and
  channels, which whisper-cli resamples to 16 kHz mono. The original is never
  modified.
- **Voice activity.** With a VAD model, whisper.cpp drops non-speech before
  decoding.
- **Words and units.** Whisper reports word timestamps (`--max-len 1
  --split-on-word`). A word belongs to the unit its middle falls in, so a word
  in a margin is said by exactly one unit.
- **Passages.** A unit's words are grouped into passages that end at a
  sentence end, a pause over 1 s or 15 s of speech. Each passage is located
  on the original by the times of its first and last words. Bracketed
  non-speech markers (`[BLANK_AUDIO]`, `(music)`) are dropped; a unit with no
  words publishes no text.

The desktop shows each original's state: not transcribed, transcribing (with
**Stop**), transcribed, no speech recognized, stopped (with **Continue**) or
failed (with the reason and **Retry**). A stopped job continues where it
stopped; a job that ran no unit stays queued.

### Identity

A job's identity is a digest of its whole recognizer definition, so changing
any part of it transcribes again as a new job whose result sits beside the
earlier one. The definition records:

- **model:** `whisper.cpp ggml model <file> sha256:<digest of the file>`;
- **runtime:** `whisper-cli sha256:<digest of the executable> at <path>`;
- **adapter:** the worker's version and its word and passage rules;
- **preprocessing:** the slicing, the resampling and the VAD model's digest;
- **configuration:** language, prompt, threads, unit length and the
  timestamp mode.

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

## Qualification

Measured on 2026-11-17 on an AMD Zen 4 workstation (32 hardware threads) with
whisper.cpp 1.8.4 from the flake's nixpkgs, CPU backend `libggml-cpu-zen4`
(AVX-512, OpenMP; no GPU backend in that build), 4 threads, model
`ggml-base.en.bin` (sha256 `a03779c8…6c6d002`) and Silero VAD
`ggml-silero-v5.1.2.bin` (sha256 `29940d98…`). Worker time is the job's
measured time; it includes loading the model once per unit.

| Input | Units | Worker time | Result |
| --- | --- | --- | --- |
| JFK inaugural excerpt, 11.0 s, 16 kHz mono | 1 × 30 s | 739 ms | the reference sentence word for word, one passage at 0.33–10.49 s |
| the same | 3 × 5 s | 1,929 ms | the same words with none repeated or lost across the two unit boundaries |
| the same at 48 kHz stereo | 1 × 30 s | 850 ms | the same sentence at 0.33–10.55 s |
| the same at 48 kHz stereo | 3 × 5 s | 2,078 ms | passages located on the original, such as "Ask what you can do for your" at 8.39–9.93 s |
| white noise, 6 s | 1 × 30 s | 119 ms | no transcript |
| synthesized technical sentence, 10.6 s, 22.05 kHz | 1 × 30 s | 842 ms | "queries with Datalog" as "queering with A to log", "Octet lints guard" as "octet lint start"; "SQLite" and "whisper.cpp" right |
| the same with the prompt `Mneme, SQLite, Datalog, whisper.cpp, Octet, Rust.` | 1 × 30 s | 848 ms | "queries with Datalog" right; "lints guard" still as "Link, start" |
| a desktop recording of the JFK excerpt through a private PipeWire source | 1 × 30 s | 0.9 s | the reference sentence at 0:02–0:12 of the recording |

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
- **Timing.** Passage times come from whisper's word timestamps, which
  whisper.cpp documents as experimental; they are accurate to about a tenth
  of a second here, and a word straddling a unit boundary is placed by its
  middle.
- **Not covered.** Live dictation while recording, speaker separation,
  per-word highlighting during playback, and acceleration other than the CPU
  backend measured above.
- **Recording.** The default input is the system's; there is no device
  choice. A recording is held to the import bounds when it is committed.
- **Android.** Recording, import, transcription and playback are desktop
  and CLI features; the Android companion shows a voice note's audio
  reference as a label, without its transcript.

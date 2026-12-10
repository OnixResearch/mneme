# Live dictation: source candidate and parent qualification

Issue [#55](https://github.com/OnixResearch/mneme/issues/55), active
[proposal](../openspec/changes/add-live-dictation/proposal.md) and
[requirements](../openspec/changes/add-live-dictation/specs/live-dictation/spec.md).
The [paced-file pilot](#paced-file-pilot) ran the production streaming protocol
without a physical microphone. It did not meet the frozen latency gate; no
default or native-device qualification is claimed.

## Native and CLI behavior

Open an editable note, place the caret/selection in its source, and open
**Media** (Alt+7) → **Live dictation**. Retain original audio is explicit and
enabled initially. **Dictate into this note** opens only the configured online
backend and one microphone. A provisional line stays outside the editor.
Endpoint finals become individual undoable, persisted draft edits; selected
words are preserved and insertion is after the selection. Save remains the
ordinary note Save action.

Manual editing, cursor/selection movement, note/draft switching, a dispatched
workspace command, scope changes or a forget barrier stop automatic insertion.
Closing the last note tab also stops insertion. Reopen the note to recover
its unsaved draft, including finals already delivered.
Stop discards the remaining partial. Cancel also removes temporary capture,
but does not remove finalized words a person may already have corrected.
If Cancel happens while the microphone is opening, a late open cannot insert
text. Another voice note or dictation in the same process must wait until the
recorder releases the input.
**Find dictation sessions** refreshes the list. **View utterances** opens a
session's saved endpoint text without replaying edits or publishing recognition.
Choose **Recover finals / publication** only to retry unfinished work. Recovery
never automatically reconnects a microphone or re-recognizes a recording.
If Cancel was recorded before an interrupted cleanup, recovery discards the
leftover audio even when retention was selected. Confirming **Delete forever**
also cancels capture for the open target. If the forget barrier commits but
managed cleanup is incomplete, the desktop includes the retention operation ID
for `mneme memory retention-status VAULT OPERATION`.
If the configured backend connects but the microphone refuses to open, the
session records **Failed** with the input error and no original. That is not an
uncertain interruption; the application has not touched the draft.

Retained finals have conservative source intervals, not word timestamps: from
the server's original segment start through actual audio sent when that final
arrived. Silence stays on that clock. The retained original and its recognition
publication are independently recoverable. **Play** seeks one retained interval
even without a recognizer. Its control becomes **Stop** and shows the position
on the original's clock, then returns to **Play** when the interval ends.
A long pause makes the server end its segment with an empty final. That only
clears the provisional line; it is not an utterance, and the next utterance keeps
the server's segment number. The endpoint can fire after the next word has begun
but before any token for it, so that utterance's retained interval starts at the
last silent segment rather than the server's later segment start; playback may
begin with up to one endpoint window of silence instead of clipping the first
word. The server's segment start still identifies the utterance and is the
origin of its stable-text latency.
Non-retained/cancelled originals remain explicitly unavailable. An input with
lost/uncertain samples never gains a made-up original-time mapping.

Without `dictation.json`, use **New voice note** or `mneme audio import` and
the existing `recognizer.json` transcription path. It is not relabelled as
streaming. Live attribution currently supports Linux; other platforms retain
the ordinary voice-note path and receive an explicit live-input refusal.

```sh
mneme dictation listen VAULT DOCUMENT --scope project:dictation \
  --offset UTF8_BYTE_OFFSET --config /absolute/path/dictation.json --seconds 60
mneme dictation status VAULT DOCUMENT --scope project:dictation
mneme dictation recover VAULT DOCUMENT SESSION --scope project:dictation
# Explicit non-retained input; Ctrl-C stops, it does not accept the last partial.
mneme dictation listen VAULT DOCUMENT --scope project:dictation \
  --offset UTF8_BYTE_OFFSET --config /absolute/path/dictation.json --seconds 60 --non-retained
```

The CLI writes recoverable draft source, not an implicit canonical note save.
If independent drafts exist, choose the original draft in native recovery before
recovering session finals; recovery refuses a different draft instead of merging.

## Streaming profile

`dictation.json` is read from the native configuration directory, or the CLI's
explicit `--config` path. At most 64 KiB; unknown members refuse. All artifact
paths are absolute and every SHA-256 names actual bytes. Required roles are
runtime, encoder, decoder, joiner and tokens, exactly once each. Additional
pinned runtime artifacts may be listed. The PID must own the configured socket
and its actual executable and argv must match; PID alone is not identity.

```json
{
  "endpoint": "127.0.0.1:6006",
  "sample-rate": 16000,
  "upstream-revision": "5ce3d6d93a5f4fe11657bf11a6bf3a022eeef22f",
  "server-pid": 12345,
  "artifacts": [
    {"role":"runtime","path":"/absolute/sherpa-onnx-online-websocket-server","sha256":"ACTUAL_64_HEX_SHA256"},
    {"role":"encoder","path":"/absolute/encoder.onnx","sha256":"ACTUAL_64_HEX_SHA256"},
    {"role":"decoder","path":"/absolute/decoder.onnx","sha256":"ACTUAL_64_HEX_SHA256"},
    {"role":"joiner","path":"/absolute/joiner.onnx","sha256":"ACTUAL_64_HEX_SHA256"},
    {"role":"tokens","path":"/absolute/tokens.txt","sha256":"ACTUAL_64_HEX_SHA256"}
  ],
  "server-arguments": [
    "--port=6006", "--sample-rate=16000", "--enable-endpoint=true", "--num-io-threads=1",
    "--encoder=/absolute/encoder.onnx", "--decoder=/absolute/decoder.onnx",
    "--joiner=/absolute/joiner.onnx", "--tokens=/absolute/tokens.txt"
  ],
  "max-session-seconds": 300
}
```

The example contains visibly nonfunctional placeholder hashes/PID; it is not a
qualified or installed profile. Parent supplies real pins and exact invocation
flags under its runtime/resource custody. The native upstream server listens on
IPv4 wildcard, so loopback client configuration does not itself firewall the
server: operator containment must prevent unintended network access. The
application never launches, downloads, installs or reconfigures that service.

Model, runtime and model-license qualification remain external prerequisites.
Sherpa-onnx is referenced through its Apache-2.0 source boundary; no upstream
implementation is copied here. A selected model has its own license. The Rust
WebSocket client is pinned to tungstenite 0.28.0 (MIT); the parent must regenerate
Cargo.lock in the pinned environment before building this candidate.

## Separate actual-backend measurement

Prepare canonical PCM16 mono 16 kHz WAV and an independently authored UTF-8
reference, freeze their SHA-256 values and thresholds before running. Use a
natural multi-utterance recording with pauses, names and numbers; use separate
silence/noise controls with their true empty references. Truth is loaded only
after inference ends. Reuse neither report path nor result-selected thresholds.

```sh
mneme dictation qualify --config /absolute/path/dictation.json \
  --audio /absolute/natural-multiple-utterances.wav --audio-sha256 FROZEN_AUDIO_SHA256 \
  --reference /absolute/independent-reference.txt --reference-sha256 FROZEN_REFERENCE_SHA256 \
  --max-wer 0.15 --max-first-provisional-ms 2000 --max-stable-utterance-ms 15000 \
  --minimum-final-utterances 2 --report /absolute/new-streaming-attempt.json
```

Thresholds above are example owner choices, not observed results or an imposed
quality standard. Format `mneme.streaming-dictation-qualification`, version 2,
lane `actual-streaming-backend`, includes:

- Every observed event's `sequence`, `text`, `start-frame`, `end-frame`,
  `elapsed-ms` and `is-final`; finalized transcript and WER.
- `first-provisional-ms`; `stable-utterances` with original intervals and
  `stable-from-segment-start-ms`, not a claim of acoustic-end detection delay.
  Per-final wall time also remains in `events`.
- Frozen thresholds, expected minimum finals, backend/settings/artifact identity,
  disposition/error and qualification decision. A failed/unavailable attempt
  still gets its report; report paths use create-new semantics.
- Server/client CPU ticks and snapshot RSS, process-lifetime peak RSS, raw CPU
  tick delta, null unknown clock-tick frequency and GPU metrics. Snapshot RSS is
  not run-isolated peak memory. Microphone hardware/permission/device latency is
  not measured by paced-file injection; parent must record it independently.

To measure a final relative to an independently labeled speech end, add
`--speech-ends /absolute/speech-ends.json --speech-ends-sha256 FROZEN_SHA256`.
The JSON has `version: 1`, the exact `audio-sha256`, and `speech-end-frames`:
strictly increasing, positive frame boundaries in the original 16 kHz WAV,
one per expected utterance and an empty list for silence. Freeze these labels
independently of model output. Like the reference text, the file is opened
only after the connection closes. A changed digest, wrong original, or invalid
labels prevent qualification.

`endpoint-timing` records a signed `final-minus-paced-speech-end-ms`: observed
final time minus the pacing origin and the labeled frame's time. This is
relative to the *scheduled* original clock, not measured microphone latency.
A block is sent at its start, so the offset can be negative. The scorer ignores
empty and repeated final events and reports no offsets when counts differ or
when an observed interval cannot locate exactly one matching speech end.
Requested but incomplete timing cannot qualify. Annotated silence is
`not-applicable`, not a measured zero. Without labels the timing field is null.
These offsets do not replace or relax the segment-start latency gate.

This lane streams each successive PCM block once over one online connection.
It never repeats file transcription. It includes server compute, endpointing,
network delivery and client observation. A model's chunk duration is not used
as measured latency. Deterministic fixtures cannot satisfy actual speech or
native-device acceptance.

## Parent-owned verification commands (not executed here)

Integrate source, engine pin, shared root hunks and regenerate Cargo.lock first.
Run in the pinned Nix environment without formatting the external Rats checkout.

```sh
nix develop -c cargo test --locked -p mneme-desktop --lib model::dictation::streaming::tests
nix develop -c cargo test --locked -p mneme-desktop --lib shell::desktop::editing::dictating::tests
nix develop -c cargo test --locked -p mneme-cli --bin mneme dictationcmd::qualify::tests
nix develop -c cargo run --locked -p mneme-cli --bin mneme -- eval run \
  --fixtures fixtures/evaluation --required acceptance/required-capabilities.json \
  --report /tmp/mneme-live-dictation-acceptance.json
nix develop -c node scripts/openspec.mjs validate add-live-dictation --strict --no-interactive
nix develop -c cargo run --locked -p mneme-desktop --bin mneme-desktop -- \
  --workspace /tmp/mneme-live-dictation-vault --scope project:dictation
```

Native proof must include multiple real utterances, revised partials, earlier
manual correction, cursor/selection movement, another note, closing the draft,
Stop/Cancel, a failed device, process interruption, explicit recovery, scope and
forget fences, retained seeking after silence and non-retained unavailability.
The seven acceptance cases use synthetic endpoint events and a synthetic WAV
through production journals/drafts/retention/jobs; they are not real inference.

## Paced-file pilot

`mneme dictation qualify` ran on Linux x86_64 from app `c49cb3c`, engine
`753edaab21e30923a9eb69488075ac51a55a2b91`, binary SHA-256
`0c73b6c486be620647e56ab43c29e43df542c052125d96c825135ccbd9fdf18c`.
The CPU worker was the official [sherpa-onnx v1.12.20 Linux x64 no-TTS release](https://github.com/k2-fsa/sherpa-onnx/releases/tag/v1.12.20)
at `5ce3d6d93a5f4fe11657bf11a6bf3a022eeef22f`, archive SHA-256
`7200c1ee5b587d1bcb9a6974f88d4cc3a7d43020eb338b6801d6b9f5d2c565e4`, using
`sherpa-onnx-streaming-zipformer-en-2023-06-26` int8 encoder/decoder/joiner.
The server and client ran in a loopback-only network namespace under a 2 GiB
memory cap, no swap, and a three-core CPU quota. The natural pilot uses the
model release's `0.wav` and `1.wav`, concatenated with 1.8 s pauses and kept
apart from their upstream `trans.txt` references. It is a public demo sample,
not an unseen or representative test set.

| Input | Wall | WER | First provisional | Nonempty finals | Gate |
| --- | ---: | ---: | ---: | ---: | --- |
| Two natural clips | 26.996 s | 0 | 1.124 s | 2 (8.121 s, 18.719 s from segment start) | No: second final past 15 s |
| Two seconds of silence | 2.047 s | 0 | None | 0 | Pass control |
| Two seconds of synthetic noise | 2.054 s | 0 | None | 0 | Pass control |

The predeclared natural limits were WER ≤ 0.15, first provisional ≤ 2.5 s,
at least two finals and every final ≤ 15 s from its segment start. The second
input clip is itself 16.715 s long (container duration from `ffprobe`); the
18.719 s observation includes the audio duration. It is not 18.719 s of
post-speech waiting. The frozen test remains a failure. A separately frozen
run should report both segment-start-to-final and end-of-speech-to-final
latency, with independent speech-end annotations for the latter. The raw
natural report contains 86 events and its 265,555,968-byte server peak is a
process-lifetime RSS observation, not run-isolated memory or device latency.
The first three input attempts were refused before inference because ffmpeg's
WAV included ancillary chunks; the second attempt used the required 44-byte
PCM header without changing samples or limits. Local replay inputs, execution
script, digests and both runs' reports are retained outside Git under the local
media runtime cache (`streaming/mneme-qualification.Q3MVHb`). A real microphone,
varied speakers, manual editing, and device loss remain unverified.

### Paced speech-end diagnostic

The version 2 report was exercised against the same pinned sherpa-onnx CPU
runtime and the exposed demonstration audio, in a new loopback-only unit with
a 2 GiB/no-swap limit and three-core quota. Before inference, an independent
amplitude rule selected the starts of the two longest quiet intervals
(−40 dBFS or quieter for at least 350 ms), at original frames 97,938 and
400,436. These are approximate amplitude-derived boundaries, not calibrated
human acoustic annotations or new held-out material. The label digests and the
unchanged thresholds were frozen before the run.

| Final | From provider segment start | From paced amplitude label |
| --- | ---: | ---: |
| First | 8,123 ms | +2,002 ms |
| Second | 18,727 ms | +1,700 ms |

The natural attempt had zero word errors and a 1,126 ms first provisional.
It still exited 1: the second final exceeded the unchanged 15,000 ms
segment-start limit. Annotated silence exited 0 with zero words, no
provisional and endpoint timing `not-applicable`. Neither run measures
physical input or qualifies a default.

The private `streaming/mneme-timing-v2.AvpZpu` receipt retains the actual
executable, source/lock digests, arguments, frozen labels and all results.
Report SHA-256: natural
`df903c89ffbbbc2300e1bdf0cd6618a5ccd0a92a53b735a69bc252ed22472977`, silence
`9b4ddab30ecbe64fdff511be97a045cda0988c6ff61ee894b8dceebc2ec7d6f2`.

### Fresh read-speech pilot: frozen rule

This is a two-reader pilot for issue #55, not a deployment decision or a claim
about the model's training data. The four [LibriSpeech](https://www.openslr.org/12)
`test-clean` clips (CC BY 4.0) are new to this Mneme evaluation. The paired
reference text is upstream; [independent MFA phone timings](https://huggingface.co/datasets/anyspeech/librispeech_MFA_alignments/tree/a16beefe986cef99db71ec577c70a360a56f4053)
give the last non-silence phone end in each exact source clip. These are forced
alignment estimates, not calibrated human boundary annotations. Each stream
uses two clips from one reader with 1.8 seconds of added silence after each.
The corpus adds two-second silence and deterministic low-amplitude noise as
separate synthetic controls. None of the audio or truth is checked in.

| Stream | LibriSpeech utterance IDs in order | Exact term checks |
| --- | --- | --- |
| `reader-6930` | `6930-75918-0015`, `6930-75918-0020` | 2 names, 2 written numbers |
| `reader-1320` | `1320-122617-0012`, `1320-122617-0021` | 1 name, 3 written numbers |

Keep the same pinned sherpa-onnx CPU profile and binary from the paced
diagnostic at `f8ca57cf`, executable SHA-256
`2a37b07fc0f89a6ccde68cbd82e79fd1264cd54790ac6e24ebc9ff934a58e092`.
Run each stream once, in table order, then silence and noise. A natural stream
passes only if WER ≤ 0.15, the first provisional arrives before audio ends and
within 2,500 ms, at least two finals arrive, every segment-start-to-final is
≤ 15,000 ms and timing labels can be paired. The silence/noise controls require
no nonempty finals. Retain refusals and failures; do not substitute samples or
retune. Report signed timing offsets and exact name/number token misses
separately; they do not replace the qualification rule. At least both natural
streams and both controls need to pass for a positive result on this pilot
alone. No smartphone, microphone or editor behavior is measured.

The frozen input inventory SHA-256 is
`f2677a686109e98a2f2200ab7a784e31a8ddcf312bc71a8ad390b8e6264e764d`.

### Fresh read-speech pilot: outcome

All four streams settled under the frozen rule at `4b015ace`. The natural
pilot did **not** qualify: `reader-6930` exceeded the 15,000 ms segment-start
limit. The independent endpoint offsets include the configured endpoint pause;
they are not the same clock or a substitute for the failed gate.

| Stream | WER | First provisional | Segment start → final | MFA speech end → final | Gate |
| --- | ---: | ---: | --- | --- | --- |
| `reader-6930` | 5.45% | 1,126 ms | 7,833 / 16,148 ms | +1,663 / +1,728 ms | Fail |
| `reader-1320` | 2.13% | 1,138 ms | 8,748 / 7,514 ms | +1,628 / +1,824 ms | Pass |
| Silence | — | None | None | Not applicable | Pass |
| Noise | — | None | None | Not applicable | Pass |

The exact token checks recovered all five written numbers and two of three
names; `BRAGELONNE` was missed. Neither control emitted a nonempty final.
The loopback CPU unit used the same 2 GiB/no-swap and three-core quota as the
demo. The shared server's largest lifetime RSS was 266,051,584 bytes; it is not
per-stream peak memory. No microphone, speaker diversity beyond these two
readers, spontaneous speech or device behavior was qualified. No defaults
or limits changed.

The private `streaming/mneme-fresh-speech.xiZmvz.tar.gz` receipt retains the
public input clips/alignments, prepared streams, model and CLI digests, exact
arguments, exit codes and all four raw reports. Archive SHA-256:
`3c9b121f085958565522bb837df29c18c55dd70e57c1e09b38f60daf8c3c16f1`.
The reducer reproduced the gate decisions and signed offsets without rerunning
inference; its `summary.json` SHA-256 is
`996244939bac80c86eed6055f5a3993d502c19a6b62b4dc8308a546b222c22d6`.

## Microphone opening refusal

The packaged Linux build at `98e7ab3` displayed a microphone-opening error,
but `mneme dictation status` still showed the session as `starting`, without
the error. A private Linux fixture reproduced that mismatch in `listen` and
`status` against the pinned live backend and a deliberately absent ALSA/Pulse
socket. The repaired CLI returned the same error and exit 2; `status` then
reported `failed` with that error. The note was byte-identical and neither arm
left a draft, a final or temporary PCM. The desktop and CLI both use the same
journal transition. No physical microphone or permission change was involved.

## Native virtual-input verification

The packaged desktop at `98e7ab3` ran under Xvfb with an isolated ALSA/Pulse
monitor as its default input. `paplay` fed the same frozen `reader-1320` WAV
through the live recorder, not the paced-file CLI. The pinned sherpa process
ran in a loopback-only namespace; the fixture used a private vault, 2 GiB of
memory with no swap, and a three-core CPU quota. The desktop used a compatible
ALSA plugin and a fixture-only `PULSE_LATENCY_MSEC=25` setting.

| Attempt | Observed result |
| --- | --- |
| `a8` — type after the first final | The separate provisional line appeared while the draft bytes were unchanged. After final 0, typing detached input. The remaining speech played into the monitor, but only final 0 and the exact manual edit were present in the saved note. |
| `a9` — stop after both finals | The editor saved both finals once, in order, after the unchanged note text. Stop reported `Complete` and left no provisional text. |

Both sessions were non-retained. Their journals and screenshots report the
original unavailable, and both temporary recordings were removed. The earlier
attempts remain in the receipt: an incompatible ALSA plugin refused to open,
a compatible plugin with the default Pulse buffering timed out during capture,
one run did not get as far as starting the desktop, and a first edit driver
missed its leading keystroke. The capture timeout left no final and ended with
the visible `Interrupted` state. These are virtual-device results, not
physical microphone latency, device-removal, retained seeking or restart proof.

The private `streaming/mneme-native-input.tar.gz` contains the nine attempts,
raw status/journal and draft artifacts, input and launcher digests, screenshots
and the exact programs used. Archive SHA-256:
`f274f457dad57057886890d20a335045256c205d5193205f189f9f63b6979369`.

### Native editor target changes

The packaged Linux desktop received the same two-utterance WAV through a
private ALSA/Pulse microphone in Xvfb. The driver acted after the first final
was durably acknowledged, while the second utterance was playing and the
desktop still owned the input. The fixture finished feeding the recording
after each action.

| Native action | Observed result |
| --- | --- |
| Move the caret (`a54`) or extend the selection (`a55`) | Dictation detached. Save preserved the source and the first final byte for byte, with no second final. |
| Open another note (`a56`) | The new note and workspace records were unchanged. Reopening the original recovered its first-final draft. |
| Close the only tab, before the fix (`a53`) | The tab disappeared but the editor stayed open. The second final was acknowledged and written to the draft. |
| Close the only tab, after the fix (`a59`) | The window showed **No note is open**. The input closed and the temporary WAV disappeared. Reopening showed **TargetClosed** and the exact unsaved draft with only the first final. No workspace records changed before Save. |
| Keep the editor target unchanged (`a60`) | Both finals were saved once and in order, after the initially selected text and before the unchanged suffix. |

The private `streaming/mneme-dictation-editor-fences.tar.gz` retains package
hashes, source patches, scripts, speech identity, journals, drafts and
screenshots. It includes the failed pre-fix close, an initial comparison that
incorrectly trimmed the terminal newline, and two concurrent fixture starts
that interfered on the same X display. The successful repaired runs were
serial. Archive SHA-256:
`a802b3cf07c9628c8c737af8aad9bd4d356398f59ba885869127b96e1aaacd2c`.
These are native editor-input checks with virtual audio, not physical
microphone or speech-quality qualification.

## Retained recovery after process death

In attempt `a11`, the packaged CLI on `98e7ab3` took the same virtual input
with retention enabled. The driver killed the listener with SIGKILL after it
acknowledged the first final, then verified that the server was no longer
listening and removed access to the fixture microphone before calling the
explicit `dictation recover` command twice. Neither recovery reconnected input
or rewrote the existing draft or the canonical note.

Recovery reported `interrupted`, repaired the interrupted WAV header and
retained all 147,456 complete recorded frames byte-for-byte. The two recoveries
returned the same capture and publication; the second left the workspace
revision unchanged. `mneme audio transcript` returned one passage at 0–9.216 s
on the retained original, matching the durable final's frame interval. This is
a recovered interval, not a measured acoustic boundary or playback test.

The private `streaming/mneme-retained-recovery.tar.gz` includes the failed
first attempt (`a10`, virtual ALSA stalled before the process-kill step), the
successful attempt, before/after draft digests, WAV bytes, and the transcripts.
Archive SHA-256:
`fa7be9d6062bd9896c953eca7a7abf064c0d5ae4fc5823991aeb400b32c07777`.

## Playback of a recovered passage

The original desktop player queued the decoder and then waited on the audio
callback to seek. With the virtual microphone's low-latency setting enabled
in the private ALSA/Pulse fixture, output callbacks stalled. With that
setting removed, a standalone probe of the old Rodio sequence still refused
to seek the in-memory original: the decoder had not been given its byte
length.

The repair (`db10c04`) supplies the retained byte length, seeks before
queueing audio, and limits playback to the passage duration. The position
shown in Media remains on the original's clock. The device-free WAV test
checks that a passage with a nonzero start emits neither its preceding nor
its following samples.

With no recognizer listening, attempt `a23` opened a copy of the recovered
vault in the packaged desktop under Xvfb. Ctrl+S saved the recovered draft;
search found the machine-recognized passage, and opening it focused the
retained original. **Play passage** showed a moving position and returned to
idle. The monitor matched four blocks of the 0–9.216 s original at cosine
similarity ≥ 0.997; the pre- and post-play control windows were silent.
The old package's matched run `a22` produced silence. A separate `aplay`
control demonstrated that the monitor could carry the same PCM.

The package's decoder source and dependency locks match the repair; its build
preceded the Octet baseline refresh. The private
`streaming/mneme-retained-playback.tar.gz` retains the successful and failed
attempts, package identity, commands, monitor captures and screenshots.
Archive SHA-256:
`7ceb2bc6f9327cc30fea47c163935efd1af05e8fc6984ab6d498475402978108`.
This verifies the packaged Linux search/playback path on a virtual device,
not native recovery controls, a physical microphone or playback of a later
utterance after a pause.

## Native recovery and seeking after a pause

The packaged build containing `db10c04` recorded the exposed two-utterance
LibriSpeech input through the virtual microphone and pinned sherpa-onnx
server. After both finals were acknowledged, the fixture recorded a distinct
tail tone and killed the listener. The desktop opened a copy of that vault
under Xvfb, with no recognizer configured or listening. Opening Media did not
change the journal or capture. The ordinary editor saved the recovered draft
before the test clicked **Recover finals / publication**.

Explicit recovery reported **Interrupted · original: retained**. It preserved
the saved note, retained all 274,432 recorded frames byte-for-byte, removed the
temporary WAV, and published both acknowledged finals without opening a
microphone stream. The recovery list still showed the previously read
**Listening** label in that window; reopening read **Interrupted**.
The transcript's source intervals matched the journal: 0–8.960 s and
8.640–16.384 s. These are retained endpoint intervals, not word boundaries.

In a fresh desktop window, vault search opened the second machine-recognized
passage and Alt+L played it. Media showed position on the original clock, then
returned to **Play passage**. Four waveform blocks matched the retained
interval with cosine similarity of at least 0.996 and alignment offsets
within 22 frames of one another at 16 kHz. The checked pre-play, leading-pause
and post-passage windows were silent; the earlier speech and trailing tone
did not play. An independent `aplay` control matched the same interval. The
scorer rejected controls that played from zero, skipped the leading pause, or
included the tail. The first scoring setup refused a witness window containing
endpoint silence; the audible witness windows were frozen before playback.

The private `streaming/mneme-dictation-later-passage.tar.gz` retains the
recording, frozen rule, both scoring setups, packaged executable identities,
commands, screenshots, and monitor captures. Archive SHA-256:
`aa63ff2331a3b8b8ceaaffc85596aa2b087df87d91b58f6cb970e92fcf1ab42e`.
These playback runs used virtual audio devices and Media search. They do not
qualify the individual dictation **Play** buttons.

## Native Cancel and active-session forgetting

The packaged Linux desktop used Xvfb, a private ALSA/Pulse input, the pinned
sherpa-onnx server and the same two-utterance LibriSpeech fixture. For each
case, retention was enabled and final 0 had reached the durable draft. At
the action, the desktop still owned the microphone stream and a nonempty
temporary WAV. The fixture then finished feeding the remaining speech.

- **Cancel dictation** (`a34`): the panel reported **Cancelled**, cleared the
  provisional text and disabled playback. The microphone stream and temporary
  WAV disappeared. Save left the exact first-final draft in the note; no
  original or transcript was admitted.
- **Delete forever** (`a36`): the forget barrier advanced eligibility from 1
  to 2. The registered cleanup receipt was complete and verified removal of
  the journal, temporary WAV and ownership lock. After the remaining speech,
  no captured input, draft or session files reappeared. Lookup refused the
  forgotten note; the other note's source and records were unchanged. Empty
  inventory directories do not contain session payloads. The desktop opened
  **Separate note**, showed the deletion result and removed the forgotten note
  from the sidebar.

The preceding Forget run (`a35`) passed storage cleanup but left an
**Unavailable** editor and a stale sidebar entry: metadata revalidation of
the forgotten controller superseded the successor's background load. The
repair clears that controller before loading the successor. The shell
regression failed with metadata delivery interleaved before the successor
loaded and passed after the repair. The settled `a36` screenshot SHA-256 is
`abaf1a0a969bd887a3743dcdaca46e0f31b22bf49173ef6088498da442effad1`.

A separate regression used valid PCM left after a durable Cancel fence, as
if the process had exited before cleanup. Before the repair, desktop recovery
admitted that recording as a retained original. Recovery now removes the WAV
without opening a microphone, resolving a publication worker or changing the
finalized draft. Another regression checks that the desktop reports incomplete
cleanup without deleting an externally edited working file.

The private `streaming/mneme-dictation-cleanup.tar.gz` contains the raw runs
and scoped checks, including two fixture assertion failures. One expected
ordinary autosave not to advance the note; the other expected empty directories
to disappear as well as payloads. Archive SHA-256:
`7d5e3f0060e5fe7a43de49c07945111e322b005bf8296c40c40a746168cf83e9`.

The separate `streaming/mneme-dictation-forget-refresh.tar.gz` retains the
failed regression, repaired source binding, package hashes, scoped checks,
screenshots and native cleanup receipt. Archive SHA-256:
`da0a1e7a4733ae86b8d136eeeae796ec3675e9006b920545966db358b1c33fd4`.
These runs used virtual input, not a physical microphone. The
[cancellation during opening](#cancellation-during-microphone-opening) case
was tested separately.

## Cancellation during microphone opening

The packaged Linux desktop ran in Xvfb with the pinned sherpa-onnx server and
a private ALSA/Pulse input. The fixture held ALSA's connected socket before
forwarding its PulseAudio handshake. The journal showed **Starting**, with
no WAV and no active capture stream. The fixture clicked **Cancel dictation**
and then **Record voice note** before releasing the handshake.

- Before the repair (`a49`), the pending open blocked the first voice-note
  attempt. After release, the late open was fenced from the editor, but a
  voice-note attempt while dictation was still draining opened a second
  capture stream in the same desktop process.
- In the repaired package (`a51`), the same clicks opened no competing
  ALSA connection. The panel reported that the microphone was still in use.
  The session remained **Cancelled**, with no finals or retained original.
  The temporary WAV disappeared, and the working note, draft inventory and
  workspace snapshot were unchanged. A retry after the device closed opened
  a voice note, and the control became **Stop recording**.

The private `streaming/mneme-dictation-opening.tar.gz` retains the failed and
repaired runs, scripts, package and source bindings, journal and PulseAudio
traces, and screenshots. Archive SHA-256:
`de1f76fbcd0663f0661e340ec8d3319f7018e5f73b7c258a64f999640491a90a`.
This exercises a real pending open in the production Linux recorder with a
virtual input. It does not show physical microphone removal, cross-process
exclusion or speech quality.

Cooperative open-cancellation and disconnect fencing (2026-12-10, engine
`921ec40`): a shared cancellation flag now propagates from `Panel::starting`
into `open_streaming`, `Store::start_recording_cancellable`, and
`Recording::start_streaming_cancellable`. Cancelling, stopping, changing
target, or confirming **Delete forever** while an open is in flight signals
the opener immediately so a late-opened microphone is dropped without creating
a WAV file or pulling samples, records `Cancelled` rather than `Failed`, and
holds `InputLease` until device teardown completes. Voice-note recording is
also blocked while dictation is `finishing` (`dictating::is_busy`), stale
recovery delivery drops `Active` without altering or deleting a recoverable
session's retained WAV, mid-frame device disconnection clips to whole frames
and sets `Stream::is_interrupted()`, and `Runner` checks both cancellation and
`is_interrupted()` before forwarding PCM or server replies. Verified by
`cargo test --locked -p mneme-desktop --lib -- model::dictation model::audio
shell::desktop::editing::dictating` (42/42 passed) and `dictationcmd::` (4/4
passed). On `aspen3` (2026-12-10), `sherpa-onnx-online-websocket-server`
v1.12.20 is absent from PATH, `/nix/store`, and `~/.cache/mneme-media-runtimes/`,
no unseen multi-speaker/spontaneous speech corpus with independently authored
truth/speech-end labels is cached locally, and physical microphone
capture/unplug qualification remains open.

## Input interruption and timed-original refusal

The packaged Linux desktop in Xvfb used a private ALSA/Pulse microphone and
the pinned sherpa-onnx server. After the first final reached the durable
draft, the fixture shut down only the private audio server, leaving the
recognizer running. ALSA reported an input error in both runs.

- Before the fix (`a37`), the editor preserved the first final and the panel
  showed **Interrupted**, but Mneme still retained the WAV and published its
  transcript with source times. Closing the WAV did not establish continuity
  of the capture clock.
- After the fix (`a38`), the panel showed **Interrupted** and **original time
  cannot be established**, with Play disabled. Save preserved the exact
  first-final draft. No original or transcript was admitted; the questionable
  WAV remained a session-owned temporary, not a playable original.

On a copy of the repaired run's vault, packaged `mneme dictation recover`
returned exit 2 with the recognizer offline. The refusal survived reopening:
the WAV, working notes, workspace records and acknowledged finals were
unchanged. The `a_failed_input_cannot_publish_its_capture_after_reopen`
regression separately tests both an input error and a nonzero lost-sample
count with a valid WAV.

The private `streaming/mneme-dictation-input-loss.tar.gz` retains both runs,
the recovery refusal and the scoped checks. Archive SHA-256:
`923b4205150f6afac3aa8c0fd08ae663de52a6886ab9195250d836492e99b145`.
The settled Xvfb screenshot has SHA-256
`27693d15dcf03580327210ad7b7930cc63da34eb3e4812512b69a39a16bdb024`.
This verifies a reported virtual-device failure, not disconnection of a
physical microphone or detection of every possible driver-level sample loss.

## Offline playback from saved utterances

The packaged Linux desktop ran in Xvfb with a private PulseAudio output and
no recognizer or microphone stream. In the baseline (`a41`), **Play 2** played
the right samples but gave no playing state; reaching it first required a
recovery attempt. In the repaired build, **View utterances** opened the saved
session without changing the working note, session status or workspace records.

- **Play to completion (`a44`):** **Play 2** changed to **Stop 2 · playing at
  10.1 s**, then returned to **Play 2**. The output matched four windows of the
  retained 8.640–16.384 s interval (cosines 0.9960–0.9995, spread 22 frames
  at 16 kHz), with silence where the preceding speech and following tone
  would otherwise be heard.
- **Stop early (`a45`):** clicking **Stop 2** about 1.8 s after Play restored
  **Play 2**. The monitor captured speech before the click and exact silence
  from 0.5 s after it, through the original interval's scheduled end.

Both runs used the same saved copy and left the note, original, session status
and workspace records unchanged. The monitor was the only audio source stream.
These are playback checks, not new streaming or physical-microphone evidence.

The private `streaming/mneme-dictation-transport.tar.gz` retains the source
patch, package hashes, test logs, replay drivers, screenshots and monitor data.
Archive SHA-256: `af9ba3d419eb2a9d2c9bcc72c881e29cf1a5440b440e253d37fb2d9bfc066ecc`.

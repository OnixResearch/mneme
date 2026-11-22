# Tasks: add-live-dictation

Source is implemented as an active candidate. All verification and model/device
evidence belongs to the parent integration run; no task is marked complete on
source inspection alone.

## 1. Session and draft custody

- [x] 1.1 Implement bounded stable session/utterance identities, replaceable partials and immutable ordered finals. Receipt: `cargo test --locked --offline -p mneme-desktop --lib dictat` passed nine tests at `c49cb3c`; all seven `ui/live-dictation` cases passed in the 510-case strict acceptance run on engine `753edaa`.
- [ ] 1.2 Deliver finals through the native undoable durable draft path with note, caret, selection, edit/load/command and eligibility fences. Verify native `editing::dictating::tests` and physically edit/move/switch/close while speech arrives.
  Partial: [native Xvfb runs](../../../docs/live-dictation.md#native-virtual-input-verification) used the live Linux recorder and pinned backend. Both finals were saved in order in the stop case; in the manual edit case only the first final and the exact edit survived continued speech. Other physical input transitions remain open.
- [ ] 1.3 Fence Stop/Cancel/device interruption and serialize cancelled microphone openings. Verify native stop/cancel fixtures plus actual microphone disconnection and cancellation before opening completes.
  Partial: [native Cancel during listening](../../../docs/live-dictation.md#native-cancel-and-active-session-forgetting), [native virtual-input interruption](../../../docs/live-dictation.md#input-interruption-and-timed-original-refusal) and deterministic late-open acknowledgement passed. The [opening refusal](../../../docs/live-dictation.md#microphone-opening-refusal) persists a known input error as failed. Physical device interruption and native Cancel during opening remain unverified.

## 2. Durable media and recovery

- [x] 2.1 Persist exclusive, generation-fenced versioned journals and handle flushed temporaries without overwrite. Both the strict `ui/live-dictation` uncertain-delivery fixture and the [packaged process-kill recovery](../../../docs/live-dictation.md#retained-recovery-after-process-death) passed. The process-kill run verified a durable acknowledged final; the fixture separately checks uncertain acknowledgement and preservation of a flushed temporary.
- [x] 2.2 Retain exact WAV under a stable pin and publish frozen endpoint finals via ordinary durable media jobs, retrying idempotently without reinference. The `ui/live-dictation` retained-audio fixture passed. [Explicit CLI recovery](../../../docs/live-dictation.md#retained-recovery-after-process-death) replayed publication without new recognition or a new revision on the second recovery. The [packaged desktop](../../../docs/live-dictation.md#playback-of-a-recovered-passage) saved the recovered draft, opened the located search result, and played its retained original into a monitored virtual output.
- [x] 2.3 Remove cancelled/non-retained capture and expose original unavailability; preserve source times across silence and refuse lost-sample mappings. Non-retained and forget fixtures passed. [Non-retained Stop](../../../docs/live-dictation.md#native-virtual-input-verification) and [retained Cancel](../../../docs/live-dictation.md#native-cancel-and-active-session-forgetting) removed temporary capture. [Native seeking after a pause](../../../docs/live-dictation.md#native-recovery-and-seeking-after-a-pause) matched the original clock. The [input-loss checks](../../../docs/live-dictation.md#input-interruption-and-timed-original-refusal) refused publication after restart for reported input failure and simulated lost samples.
- [x] 2.4 Apply scope and forget barriers before delayed writes and purge every owned artifact. The packaged `ui/live-dictation` scope/forget fixture refused discovery from another scope and fenced stale writes. The [native active-session Forget run](../../../docs/live-dictation.md#native-cancel-and-active-session-forgetting) verified registered cleanup and no recreation after the remaining speech.

## 3. Incremental adapter and product surfaces

- [x] 3.1 Bind actual sherpa online executable/model/argv/socket identity and stream continuous PCM without repeated file transcription. Receipt: the official v1.12.20 runtime passed identity admission; both [fresh read-speech streams](../../../docs/live-dictation.md#fresh-read-speech-pilot-outcome) delivered two ordered nonempty finals over one connection each. This verifies the adapter, not that both streams met the latency gate.
- [x] 3.2 Complete native Media controls and CLI listen/status/recover/publication worker, keeping ordinary voice notes available without streaming. The packaged CLI exercised listen, status, recover and durable publication with live virtual input. Native runs exercised start, provisional display, Stop, Cancel, edit detachment and [explicit offline recovery](../../../docs/live-dictation.md#native-recovery-and-seeking-after-a-pause). The [packaged offline replay](../../../docs/live-dictation.md#offline-playback-from-saved-utterances) exercised read-only View utterances, original-time Play 2, and early Stop; the separate voice-note recording control remains available without streaming. Physical-device checks remain in 1.2, 1.3 and 4.1.

## 4. Measurement and integration

- [ ] 4.1 Run the actual qualification lane with independently pinned natural speech/reference, names/numbers and silence/noise controls; report first provisional, stable finals, WER and observed/unknown resources separately from deterministic fixtures.
  Partial: four fresh LibriSpeech utterances from two readers, with independently estimated speech ends, names/numbers, silence and synthetic noise were measured through the production adapter. One natural stream missed the frozen segment-start limit and a name was missed; no default was qualified. Physical microphone and broader speech coverage remain open.
- [ ] 4.2 Regenerate the dependency lock with the pinned WebSocket dependency, integrate shared root hunks/engine pin, run required gates and update source-bound fixture/Octet receipts.
- [ ] 4.3 Only after the evidence exists, let the parent register final plan/global documentation, resolve issue acceptance and archive this change with its baseline. No premature archive or quality claim.

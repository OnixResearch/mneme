# Tasks: add-live-dictation

Source is implemented as an active candidate. All verification and model/device
evidence belongs to the parent integration run; no task is marked complete on
source inspection alone.

## 1. Session and draft custody

- [x] 1.1 Implement bounded stable session/utterance identities, replaceable partials and immutable ordered finals. Receipt: `cargo test --locked --offline -p mneme-desktop --lib dictat` passed nine tests at `c49cb3c`; all seven `ui/live-dictation` cases passed in the 510-case strict acceptance run on engine `753edaa`.
- [ ] 1.2 Deliver finals through the native undoable durable draft path with note, caret, selection, edit/load/command and eligibility fences. Verify native `editing::dictating::tests` and physically edit/move/switch/close while speech arrives.
- [ ] 1.3 Fence Stop/Cancel/device interruption and serialize cancelled microphone openings. Verify native stop/cancel fixtures plus actual microphone disconnection and cancellation before opening completes.

## 2. Durable media and recovery

- [ ] 2.1 Persist exclusive, generation-fenced versioned journals and handle flushed temporaries without overwrite. Verify `ui/live-dictation` uncertain-delivery restart fixture and process-kill recovery.
- [ ] 2.2 Retain exact WAV under a stable pin and publish frozen endpoint finals via ordinary durable media jobs, retrying idempotently without reinference. Verify the retained-audio fixture and actual search/playback after saving the draft.
- [ ] 2.3 Remove cancelled/non-retained capture and expose original unavailability; preserve source times across silence and refuse lost-sample mappings. Verify non-retained/forget fixtures and actual seek after a pause.
- [ ] 2.4 Apply scope and forget barriers before delayed writes and purge every owned artifact. Verify the scope/forget fixture and a real active-session forget/cleanup receipt.

## 3. Incremental adapter and product surfaces

- [x] 3.1 Bind actual sherpa online executable/model/argv/socket identity and stream continuous PCM without repeated file transcription. Receipt: the official v1.12.20 runtime passed identity admission; both [fresh read-speech streams](../../../docs/live-dictation.md#fresh-read-speech-pilot-outcome) delivered two ordered nonempty finals over one connection each. This verifies the adapter, not that both streams met the latency gate.
- [ ] 3.2 Complete native Media controls and CLI listen/status/recover/publication worker, keeping ordinary voice notes available without streaming. Parent runs the commands in `docs/live-dictation.md` and obtains native UI/input evidence.

## 4. Measurement and integration

- [ ] 4.1 Run the actual qualification lane with independently pinned natural speech/reference, names/numbers and silence/noise controls; report first provisional, stable finals, WER and observed/unknown resources separately from deterministic fixtures.
  Partial: four fresh LibriSpeech utterances from two readers, with independently estimated speech ends, names/numbers, silence and synthetic noise were measured through the production adapter. One natural stream missed the frozen segment-start limit and a name was missed; no default was qualified. Native microphone/editor evidence and broader speech coverage remain open.
- [ ] 4.2 Regenerate the dependency lock with the pinned WebSocket dependency, integrate shared root hunks/engine pin, run required gates and update source-bound fixture/Octet receipts.
- [ ] 4.3 Only after the evidence exists, let the parent register final plan/global documentation, resolve issue acceptance and archive this change with its baseline. No premature archive or quality claim.

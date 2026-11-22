# Design: add-live-dictation

## Authority and reuse

The existing WorkspaceController owns recoverable note drafts; the core owns
source admission, eligibility, publication and durable recognition jobs. The
session journal owns only capture/endpoint identities and delivery receipts.
It never substitutes a journal for canonical source or reimplements the
engine's recognition selection, authorization or cleanup decisions.

`model::audio::Recording::start_streaming` exposes the recorder's same PCM
blocks through a bounded queue. Blocks share their allocation with the WAV
writer and carry their original start frame. Queue overflow, gaps, unsupported
input rate and device termination end incremental input visibly. A streaming
recording stops at the first unwritten disk block, so even interrupted recovery
cannot concatenate later samples across a hole. Recording Drop requests stop
when a preparation/draft error or window close abandons its owner.
Voice notes and dictation share one input reservation per process. The recorder
reserves it before opening the device and releases it only after the native
stream closes, even if the caller stops waiting for the worker.

## One incremental connection, not file transcription

The adapter speaks the reviewed sherpa-onnx native online WebSocket protocol:
float32 PCM binary blocks, continuously preserved decoder state, segment
numbers, replaceable partials and endpoint finals. Done/Done! and final EOF
are used by paced qualification. Live Stop/Cancel fence immediately and discard
the pending hypothesis rather than waiting for a tail result to mutate a draft.

The operator supplies `dictation.json`. It binds the reviewed upstream revision,
native server executable, encoder/decoder/joiner/token artifacts by SHA-256,
exact argv, process PID, loopback socket and session duration. Linux process
inspection checks that the pinned executable/argv owns the listener. Model and
runtime artifacts are verified before capture starts. No process is launched,
model downloaded or remote provider silently selected. Unsupported runtime
attribution or non-16-kHz device input is an explicit refusal; ordinary voice
notes remain available.

Pinned upstream protocol sources are references, not copied application code:

- [server](https://github.com/k2-fsa/sherpa-onnx/blob/5ce3d6d93a5f4fe11657bf11a6bf3a022eeef22f/sherpa-onnx/csrc/online-websocket-server-impl.cc)
- [client](https://github.com/k2-fsa/sherpa-onnx/blob/5ce3d6d93a5f4fe11657bf11a6bf3a022eeef22f/python-api-examples/online-websocket-client-decode-file.py)

## Session and editor state

Session IDs are random 128-bit lowercase hex; utterance IDs are SESSION:SEQUENCE
with consecutive sequences from zero. A partial replaces only the next
sequence's provisional display. A final fixes its text and first observed
original interval forever. A replay with the same sequence, text and segment
start is acknowledged without another edit; changing a finalized result or
skipping a sequence refuses the stream. Arrival-dependent interval ends never
rewrite an earlier endpoint.

The native target captures note ID, eligibility, load/command/edit generations,
caret and selection. A hidden source anchor belongs to that session and lies
after the original selection; selection content is preserved. Each final
replaces only the unique anchor with text, a stable hidden delivery receipt,
and the next anchor, as one ordinary undoable persisted draft edit. The journal
is flushed before delivery and the acknowledgment after delivery. It never
commits the note outside the usual Save action.

The post-message guard detaches before another tick after an edit, cursor move,
undo, note/draft close or dispatched command. Closing the last tab releases
its controller and supersedes pending loads without discarding the durable
draft. The guard then sees that no editable target is open. Current eligibility
is checked before every poll and final write. Automatic autosave waits while
dictation owns the target. The live panel does not put provisional text into
the text widget, find results or undo history. Starting and cancelling a pending
input keep the editor fenced until opening acknowledges cancellation. That
acknowledgement does not release the recorder's device reservation.
Confirming deletion of the live target fences capture as cancelled before
desktop finalization and the background forget task can race. Finalization
cannot admit that recording as an original.

## Durable recovery

Journals and PCM live in the registered document/session participant
`.mneme-ui/dictation/DOCUMENT/SESSION/`. Artifacts use the engine's existing
20-digit version `.json`/`.tmp` conventions, including the ownership lock.
Writes acquire the existing generation guard, flush a fresh temporary,
publish it without replacing a final, and only then remove the owner's prior
version. A flushed interrupted temporary is preserved; the next write chooses
a higher version instead of colliding with it. Inventory and journal sizes
are bounded. No arbitrary path in journal JSON is opened.

Reopen requires explicit selection and the exclusive ownership lock. An
abandoned active session becomes Interrupted; no microphone/decoder reconnects
automatically. Recovery delivers only already durable, unacknowledged finals
against the exact previous draft. An existing receipt acknowledges an uncertain
delivery without replacing the person's correction. A durable acknowledgment
also prevents resurrection when a later edit removes a receipt. Stopped,
cancelled or target-closed sessions never gain new automatic insertion.
Recovering an already cancelled session discards any leftover temporary WAV;
the initial preference to retain audio cannot override cancellation.

## Originals, jobs and time

The stable retained source pin derives from the session ID, not its filename.
Stopped capture admission uses the same engine command identity on retry. The
exact finished WAV is retained before optional publication tooling is required.
A frozen journal pins durable endpoint content for one bounded ordinary
recognition job. Its worker validates the job header, original content digest,
clock and full unit selector and returns those endpoints; it never runs another
recognizer. Retrying publication does not recognize or insert another copy.

An endpoint's interval starts at the server's original segment time and ends at
the last real PCM frame sent when its response arrived. This is a conservative
utterance interval, not a word timestamp or acoustic boundary. Silence remains
on the original clock. Server-added EOF padding cannot create an interval on
the original. Lost/uncertain audio is marked unavailable for original-time
publication rather than manufacturing alignment. In particular, a microphone
stream error can leave a structurally valid WAV. Desktop and CLI persist that
clock refusal in the session before attempting publication. Explicit recovery
may replay durable finals but cannot publish that WAV. Non-retained and cancelled
capture bytes are removed; finalized note text is preserved, with an explicit
original-unavailable reason. Current scope and forget barriers fence delayed
writes and the registered participant supplies owned cleanup.

## Bounds and measurements

At most 4096 finals, 16 KiB per hypothesis, 4 MiB total finalized text, 8 MiB
encoded journal, 64 sessions per note inventory, 16 PCM blocks and 64 queued
results. A configured stream lasts 1–3600 s and its real PCM must not fall more
than four seconds behind wall time. Existing audio byte/duration limits still
apply. No unbounded provisional history is kept in a live journal.

`mneme dictation qualify` feeds a frozen canonical WAV once at real-time speed
to that continuous backend. The independently hashed reference is not opened
until the inference connection is dropped. One create-new report records every
attempt, events and partial failure, first provisional and per-final wall time,
stable time from segment start, WER, final count and resources. Pre-run WER and
latency limits stay in the report. Speech qualification requires provisional
output before audio ends and the requested number of nonempty endpoint finals.
CPU ticks are raw measurements; snapshot RSS and lifetime high-water RSS are
labelled as such. Unmeasured GPU/device latency stays null, not zero.

Deterministic fixtures are not a speech benchmark. An actual target microphone
run, natural multi-utterance speech, names/numbers, silence/noise, pause/restart,
native screenshots and resource custody remain parent qualification work.

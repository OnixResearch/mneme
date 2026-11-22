# Design: Android media

## Boundaries

Rust owns capture identity, scope, admission, original pins, recognized-text
selection, corrections, jobs and signed exchange. Java owns only Android
permissions/intents, foreground AudioRecord, PdfRenderer and PCM output.
The selected engine remains the authority for access, forgetting, signatures,
chunk identity, publication, retries and recognition selection. Speech and OCR
output are machine text, never commands or accepted assertions.

## Capture custody

`files/workspaces/phone-media/<32 lowercase hex>/capture.json` binds an intake
to its folder, private workspace, scope, title and recorded Unix time. Native
effects contain that capture id and its owned `original` path. Picker request
codes and microphone permission requests are unique within the install and
persisted before dispatch; a delayed platform result must match its original
request. No callback supplies an arbitrary path to Rust.

States are Waiting, Recording, Uncertain, Finalized, Interrupted, Denied,
Cancelled, Failed, Saved and Discarded. A permission request is not a recording,
and native dispatch acceptance is not a successful capture. JNI uncertainty
blocks save/discard/new acquisition until a terminal native receipt or explicit
dead-process recovery. Suspend waits for Java's writer-close receipt; it must
not make a live file recoverable. A fresh process may recover whole WAV frames
left by its dead predecessor. Denied/cancelled states are terminal and cannot
become retryable by attempting Save.

AudioRecord writes mono PCM16 at 16 kHz in bounded nonblocking chunks, syncing
each chunk. It observes foreground and stop fences, reports Android input
silencing, errors, no-frame timeout and size limit. Leaving the activity stops
input and marks partial/interrupted output even if the activity resumes before
the input thread finishes. The header is finalized from whole frames before
the durable result. There is deliberately no microphone foreground service.

The system picker copies its granted content URI to `original.part` under the
256 MiB bound, then renames it to `original`. The external camera gets a grant
for exactly one owned capture URI; the private provider does not expose a
general filesystem. Camera permission belongs to that system app; Mneme does
not declare/request CAMERA itself. Cancellation, access denial, missing camera
or picker, read errors and malformed media are visible. Grants are revoked on
terminal results/abandonment. PNG/JPEG validation is the shared image admission,
not the provider's MIME claim. PdfRenderer counts the exact staged PDF, 1–32
pages; its SHA-256 binds that native extent fact to the bytes Rust admits.
Recovery without that PDF receipt refuses rather than guessing a page count.

Native terminal receipts are also written beside the journal and synced, so
surface loss does not lose a finalized capture. Rust consumes them only for
the same id. Owned audio/pages source and command identities are stable for
the capture key and bytes; retries find the previously created note, including
one renamed after admission. Core access/forgetting is checked again before
reusing an original. Capture metadata is committed through the ordinary note
draft/save path. An unresolved draft/stale save reports the retained original
and leaves recovery, never overwrites the note. Saved staging is released only
after the durable saved receipt; discard is confirmed and fenced before payload
cleanup. No capture payload is placed in a synchronization folder as staging.

## Originals, review and delayed results

The Media route uses `Vault::media_review` and the shared source/correction
operations. A note-file reference alone is not availability: Arriving and
Unavailable remain distinct from Retained. Images decode to bounded RGBA and
an exact focused page region is outlined as an overlay, not a changed original.
PDF originals stay PDFs; Java renders one requested page at a time, longest
side 2048, and labels that PNG as a noncanonical page preview. Region coordinate
equivalence with the shared MediaBox-based renderer must be qualified on the
actual Android runtime, including rotated/cropped pages; it is not established
by a model's text or by source-only tests.

Playback reads one authorized original, writes a private view copy, and sends
the exact source's interval in microseconds. Start rounds inward/up and end
inward/down; native PCM slicing excludes frames beyond the requested end.
Canonical PCM WAV has a direct frame seek, other admitted audio uses
MediaExtractor/MediaCodec. Up to eight channels are admitted; playback keeps
mono/stereo or explicitly downmixes multichannel PCM to mono without modifying
the retained original. Output failure/stall is reported; stop/suspend closes
output and releases the cache. A seek on one original cannot move another.

Focus carries capture pin, selected text pin, segment and location. A fresh
review that no longer has that exact selection invalidates its outline/seek
instead of sliding to new words. Preview request ids and page indices are
checked again after the eligibility read, so a delayed native result cannot
paint another page/note. Opening a different note, scope or folder clears
media, playback and view copies; a failed note open also clears the old
controller. Corrections keep their shown pin/span and stale typed text remains
available to copy; alternative selection carries the exact selection shown.
Structured block classification, order, provenance and provider telemetry
come from the shared review, never invented phone confidence.

Recognition is explicit and independent of saving. Optional app-private local
worker settings build the same shared audio/pages job definitions. Background
preparation, invocation control, bounded progress reads, durable status reads,
retry/continue and failure/empty/partial counts are exposed. Closing the view
cancels its worker control; the engine's durable job remains inspectable.
No installed adapter is fabricated. An explicitly trusted desktop worker can
instead receive the signed original, process it, and return its signed text
and locations through the same folder exchange. No remote service is required
to retain or view a capture, and no network endpoint is silently configured.

## Transport cutover

`notes::exchange::{identity,trust,export,import}` receives an explicit private
configuration directory. The former CLI implementation is moved, not copied;
CLI argument parsing remains the thin caller. Android invokes this library
from its background exchange task. The existing engine-signed manifest,
immutable asset chunks, scope-bound peer trust, digest checks, all-barriers-first
ordering, interrupted transfer custody and corrupt-chunk retry remain shared.
Export/import results include waiting/refused originals, rejected chunks and
held/total chunk progress. Note-file synchronization never synchronizes SQLite.

Phone device secret, trust and per-vault chosen folder live under app-private
configuration. Canonical path checks refuse folders inside/above private
storage, workspace or device configuration, including aliases. Trust requires
the user-entered out-of-band peer key and explicit scope; bundles never grant
trust. Background exchange completion is bound to the originating workspace
and scope, so switching vaults cannot show/reload another vault's result.
The shared folder is signed, not encrypted; the user controls its transport.

## Integration and qualification

NativeActivity remains the pinned Rats/Iced/winit/tiny-skia surface. javac/d8
packages only the small platform bridge with `hasCode=true`. Suspend drops the
invalid Android Surface; resume rebuilds it while preserving the Rust model.
In an explicit ink writing mode raw Touch reaches the shared canvas before
Gesture can convert it into scrolling. This route reports only Finger facts;
InkSurface owns real stylus/pressure/tilt ingestion and geometry. Live dictation
does not acquire this microphone implicitly.

This change is active. No source fixture substitutes for physical permission,
audio, camera, PDF render, native drawing or two-device transport evidence.
The parent owns build/test/lint/format, installed-device/model qualification,
selected engine integration and any final archive. See `docs/android-media.md`.
